// Copyright (c) 2026-present Sparky Studios. All rights reserved.
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Creation of a project, from the default template or from one the user registered.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context;
use colored::*;
use serde_json::json;
use walkdir::{DirEntry, WalkDir};

use super::project::{DEFAULT_TEMPLATE, transform_name};
use crate::app::Resource;
use crate::common::errors::{CliError, codes, project_already_exists};
use crate::common::utils::{
    ASSET_DIR_ATTENUATORS, ASSET_DIR_COLLECTIONS, ASSET_DIR_EFFECTS, ASSET_DIR_EVENTS,
    ASSET_DIR_PIPELINES, ASSET_DIR_RTPC, ASSET_DIR_SOUNDBANKS, ASSET_DIR_SOUNDS,
    ASSET_DIR_SWITCH_CONTAINERS, ASSET_DIR_SWITCHES, validate_project_name,
    validate_template_directory,
};
use crate::database::entities::ProjectConfiguration;
use crate::database::{
    Database, db_get_project_by_name, db_get_template_by_name, db_replace_project,
};
use crate::input::Input;
use crate::presentation::Output;

/// The files of a template that do not belong in a project. `.amproject` is written with the new name.
const TEMPLATE_ONLY_FILES: [&str; 3] = [".amproject", ".git", "template.json"];

pub(super) async fn handle_init_project_command(
    name: &str,
    template: &str,
    no_register: bool,
    database: Option<Arc<Database>>,
    input: &dyn Input,
    output: &dyn Output,
) -> anyhow::Result<()> {
    validate_project_name(name).map_err(|reason| {
        CliError::new(
            codes::ERR_VALIDATION_FIELD,
            format!("Invalid project name '{name}'"),
            reason,
        )
    })?;
    let project_name = transform_name(name);
    let project_path = env::current_dir()?.join(&project_name);

    // What exists is only replaced at the end, once the new project is complete.
    let custom_template = if template == DEFAULT_TEMPLATE {
        None
    } else {
        Some(CustomTemplate::load(
            template,
            &project_path,
            database.clone(),
        )?)
    };

    let registered = if no_register {
        None
    } else {
        db_get_project_by_name(&project_name, database.clone())?
    };
    if let Some(p) = &registered {
        output.warning(&format!(
            "A project with the name {} is already registered at path {}",
            project_name.cyan(),
            p.path.cyan()
        ));
        if !input.confirm(
            "Do you want to forget that project and create this new one?",
            None,
        )? {
            return Err(project_already_exists(&project_name)
                .with_suggestion("Use the --no-register flag to create without registering, or choose a different name")
                .into());
        }
    }

    if project_path.exists() && project_path.read_dir()?.next().is_some() {
        output.warning(&format!(
            "The project path {} already exists and is not empty",
            project_path.to_str().unwrap_or_default().cyan()
        ));
        if !input.confirm(
            "Do you want to overwrite the directory? All existing content will be deleted!",
            None,
        )? {
            return Err(CliError::new(
                codes::ERR_PROJECT_ALREADY_EXISTS,
                "Cannot create project",
                "The project directory already exists and is not empty",
            )
            .with_context(project_path.display().to_string())
            .into());
        }
    }

    output.progress(&format!(
        "Initializing project {} using template {}...",
        project_name.cyan(),
        template.cyan()
    ));

    let new_project = NewProject::beside(&project_path);
    let (project, amproject) = match custom_template {
        Some(custom_template) => custom_template.copy_to(&new_project.path, project_name)?,
        None => write_default_project(&new_project.path, project_name)?,
    };
    fs::write(new_project.path.join(".amproject"), amproject)?;
    let replaced = new_project.replace(&project_path)?;

    if !no_register {
        let project = project.to_project(&project_path.to_string_lossy());
        if let Err(e) = db_replace_project(registered.and_then(|p| p.id), &project, database) {
            replaced.undo()?;
            return Err(e);
        }
    }
    replaced.finish(output);

    output.success(
        json!(format!("Project {} created successfully", name)),
        None,
    );

    Ok(())
}

/// A project being created next to its final directory. Deleted unless it gets there.
struct NewProject {
    path: PathBuf,
}

impl NewProject {
    fn beside(project_path: &Path) -> Self {
        Self {
            path: hidden_sibling(project_path, "new"),
        }
    }

    /// Moves the new project to `target`. What was there is kept until [`ReplacedProject::finish`].
    fn replace(self, target: &Path) -> anyhow::Result<ReplacedProject> {
        let failed = |e: std::io::Error| {
            CliError::new(
                codes::ERR_PROJECT_ALREADY_EXISTS,
                format!("Cannot replace {}", target.display()),
                format!("Underlying OS error: {e}"),
            )
            .with_suggestion("Close the programs that use this directory, then try again")
        };
        let mut replaced = ReplacedProject {
            target: target.to_path_buf(),
            previous: None,
        };
        if target.symlink_metadata().is_ok() {
            let previous = hidden_sibling(target, "old");
            fs::rename(target, &previous).map_err(failed)?;
            replaced.previous = Some(previous);
        }
        if let Err(e) = fs::rename(&self.path, target) {
            replaced.restore()?;
            return Err(failed(e).into());
        }
        Ok(replaced)
    }
}

impl Drop for NewProject {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// The new project is in place, and what it replaced still exists.
struct ReplacedProject {
    target: PathBuf,
    previous: Option<PathBuf>,
}

impl ReplacedProject {
    fn finish(self, output: &dyn Output) {
        if let Some(previous) = &self.previous
            && let Err(e) = fs::remove_dir_all(previous)
        {
            output.warning(&format!(
                "The previous project could not be deleted from {}: {e}",
                previous.display()
            ));
        }
    }

    /// Deletes the new project, and puts back what it replaced.
    fn undo(self) -> anyhow::Result<()> {
        fs::remove_dir_all(&self.target)
            .with_context(|| self.where_is_previous())
            .and_then(|()| self.restore())
    }

    fn restore(&self) -> anyhow::Result<()> {
        if let Some(previous) = &self.previous {
            fs::rename(previous, &self.target).with_context(|| self.where_is_previous())?;
        }
        Ok(())
    }

    fn where_is_previous(&self) -> String {
        match &self.previous {
            Some(previous) => format!(
                "The project could not be created, and the previous one is now in {}",
                previous.display()
            ),
            None => format!("{} could not be deleted", self.target.display()),
        }
    }
}

/// An unused name in the directory of `path`, so that a rename is enough to move from one to the other.
fn hidden_sibling(path: &Path, role: &str) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let mut number = std::process::id();
    loop {
        let sibling = path.with_file_name(format!(".{name}.{role}-{number}"));
        if sibling.symlink_metadata().is_err() {
            return sibling;
        }
        number = number.wrapping_add(1);
    }
}

fn write_default_project(
    project_path: &Path,
    project_name: String,
) -> anyhow::Result<(ProjectConfiguration, String)> {
    let sources_dir = project_path.join("sources");

    fs::create_dir_all(sources_dir.join(ASSET_DIR_ATTENUATORS))?;
    fs::create_dir_all(sources_dir.join(ASSET_DIR_COLLECTIONS))?;
    fs::create_dir_all(sources_dir.join(ASSET_DIR_EFFECTS))?;
    fs::create_dir_all(sources_dir.join(ASSET_DIR_EVENTS))?;
    fs::create_dir_all(sources_dir.join(ASSET_DIR_PIPELINES))?;
    fs::create_dir_all(sources_dir.join(ASSET_DIR_RTPC))?;
    fs::create_dir_all(sources_dir.join(ASSET_DIR_SOUNDBANKS))?;
    fs::create_dir_all(sources_dir.join(ASSET_DIR_SOUNDS))?;
    fs::create_dir_all(sources_dir.join(ASSET_DIR_SWITCH_CONTAINERS))?;
    fs::create_dir_all(sources_dir.join(ASSET_DIR_SWITCHES))?;

    if let Some(file) = Resource::get("default.config.json") {
        fs::write(sources_dir.join("pc.config.json"), file.data)?;
    }

    if let Some(file) = Resource::get("default.buses.json") {
        fs::write(sources_dir.join("pc.buses.json"), file.data)?;
    }

    if let Some(file) = Resource::get("default.pipeline.json") {
        fs::write(
            sources_dir.join(ASSET_DIR_PIPELINES).join("pc.json"),
            file.data,
        )?;
    }

    fs::create_dir_all(project_path.join("build"))?;
    fs::create_dir_all(project_path.join("data"))?;
    fs::create_dir_all(project_path.join("plugins"))?;

    let project = ProjectConfiguration {
        name: project_name,
        default_configuration: "pc.config.amconfig".to_string(),
        build_dir: "build".to_string(),
        data_dir: "data".to_string(),
        sources_dir: "sources".to_string(),
        version: 1,
    };
    let amproject = serde_json::to_string(&project)?;
    Ok((project, amproject))
}

/// A template the user registered, known to be usable.
struct CustomTemplate {
    path: PathBuf,
    /// Its `.amproject`, with the keys this version does not know.
    amproject: serde_json::Map<String, serde_json::Value>,
    /// What to copy, listed before the project exists: a link of the template can lead to it.
    entries: Vec<DirEntry>,
}

impl CustomTemplate {
    /// Finds and checks the template of a project to create in `project_path`.
    fn load(
        name: &str,
        project_path: &Path,
        database: Option<Arc<Database>>,
    ) -> anyhow::Result<Self> {
        let template = db_get_template_by_name(name, database)?.ok_or_else(|| {
            CliError::new(
                codes::ERR_VALIDATION_FIELD,
                "Template not found",
                "The selected template is not registered",
            )
            .with_context(name)
            .with_suggestion("Use 'am template list' to see available templates")
        })?;

        let path = PathBuf::from(template.path);
        let config = validate_template_directory(&path)?.config;
        let path = path.canonicalize()?;
        let mut targets = vec![
            env::current_dir()?
                .canonicalize()?
                .join(project_path.file_name().unwrap_or_default()),
        ];
        targets.extend(project_path.canonicalize());
        if let Some(target) = targets
            .iter()
            .find(|target| target.starts_with(&path) || path.starts_with(target))
        {
            return Err(CliError::new(
                codes::ERR_VALIDATION_FIELD,
                "The project and its template cannot contain each other",
                format!("The template is in {}", path.display()),
            )
            .with_context(target.display().to_string())
            .with_suggestion("Create the project in another directory")
            .into());
        }

        let amproject = serde_json::from_str(&fs::read_to_string(path.join(".amproject"))?)?;
        let build_dir = path.join(&config.build_dir);
        // On some systems, the name in the configuration can have another letter case.
        let real_build_dir = build_dir.canonicalize().unwrap_or_default();
        let entries = WalkDir::new(&path)
            .min_depth(1)
            .follow_links(true)
            .into_iter()
            .filter_entry(|entry| {
                let template_only = entry.depth() == 1
                    && TEMPLATE_ONLY_FILES
                        .iter()
                        .any(|name| entry.file_name() == *name);
                !template_only && entry.path() != build_dir && entry.path() != real_build_dir
            })
            .collect::<Result<_, _>>()
            .map_err(|e| copy_failed(&path, e.into()))?;

        Ok(Self {
            path,
            amproject,
            entries,
        })
    }

    /// Copies the template, and returns the project with the content of its `.amproject`.
    fn copy_to(
        mut self,
        project_path: &Path,
        project_name: String,
    ) -> anyhow::Result<(ProjectConfiguration, String)> {
        fs::create_dir_all(project_path)?;
        for entry in &self.entries {
            let target = project_path.join(entry.path().strip_prefix(&self.path)?);
            if entry.file_type().is_dir() {
                fs::create_dir_all(&target)
            } else {
                fs::copy(entry.path(), &target).and_then(|_| make_writable(&target))
            }
            .map_err(|e| copy_failed(entry.path(), e))?;
        }

        self.amproject
            .insert("name".to_string(), project_name.into());
        let amproject = serde_json::to_string(&self.amproject)?;
        let project: ProjectConfiguration = serde_json::from_str(&amproject)?;
        // The template may come from a tool that does not keep empty directories.
        for dir in [&project.sources_dir, &project.data_dir, &project.build_dir] {
            fs::create_dir_all(project_path.join(dir))?;
        }
        Ok((project, amproject))
    }
}

fn copy_failed(path: &Path, e: std::io::Error) -> CliError {
    CliError::new(
        codes::ERR_TEMPLATE_COPY_FAILED,
        format!("Failed to copy template from {}", path.display()),
        format!("Underlying OS error: {e}"),
    )
}

/// Some version control tools keep their files read-only, and a copy has the permissions of its source.
fn make_writable(path: &Path) -> std::io::Result<()> {
    let mut permissions = fs::metadata(path)?.permissions();
    if !permissions.readonly() {
        return Ok(());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        permissions.set_mode(permissions.mode() | 0o200);
    }
    #[cfg(not(unix))]
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    fs::set_permissions(path, permissions)
}
