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

//! Where `am project build` writes, and what it must never touch: the
//! sources and the audio of the project it builds.

use std::path::{Component, Path, PathBuf};

use anyhow::Result;

use crate::assets::AssetType;
use crate::common::errors::{CliError, codes};

/// The folder of a build where the engine and `ampk` look for the audio,
/// whatever the `data_dir` of the project is.
const BUILD_DATA_DIR: &str = "data";

/// The folders of one build.
pub(super) struct BuildFolders<'a> {
    pub(super) project_root: &'a Path,
    pub(super) sources_dir: &'a Path,
    pub(super) data_dir: &'a Path,
    pub(super) build_dir: &'a Path,
}

impl BuildFolders<'_> {
    /// Where the audio is copied to.
    pub(super) fn built_data_dir(&self) -> PathBuf {
        self.build_dir.join(BUILD_DATA_DIR)
    }

    /// Refuses a build that would copy the audio into itself, or whose `--clean`
    /// would delete files of the project.
    pub(super) fn check(&self, clean: bool, asset_types: &[AssetType]) -> Result<(), CliError> {
        // --output can be relative.
        let real = |path: &Path| real_path(&self.project_root.join(path));
        let build = real(self.build_dir);
        let data = real(self.data_dir);
        let built_data = real(&self.built_data_dir());

        if built_data != data && built_data.starts_with(&data) {
            return Err(unsafe_output(
                format!("The build folder {} is inside data_dir", build.display()),
                "The audio would be copied into itself, without end",
            ));
        }
        if !clean {
            return Ok(());
        }

        let assets: Vec<PathBuf> = asset_types
            .iter()
            .map(|t| real(&self.sources_dir.join(t.directory_name())))
            .collect();
        let holds_project = [real(self.project_root), real(self.sources_dir), data]
            .iter()
            .chain(&assets)
            .any(|kept| kept.starts_with(&build));
        if holds_project || assets.iter().any(|dir| build.starts_with(dir)) {
            return Err(unsafe_output(
                format!(
                    "--clean would delete files of the project in {}",
                    build.display()
                ),
                "This folder holds the project, its sources or its audio",
            ));
        }
        Ok(())
    }
}

fn unsafe_output(what: String, why: &str) -> CliError {
    CliError::new(codes::ERR_BUILD_UNSAFE_OUTPUT, what, why)
        .with_suggestion("Use another folder, with --output or the build_dir of .amproject")
}

/// `path` with its links followed as far as it exists, and without `.` and `..`.
fn real_path(path: &Path) -> PathBuf {
    let mut real = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                real.pop();
            }
            Component::Normal(name) => {
                real.push(name);
                real = real.canonicalize().unwrap_or(real);
            }
            Component::Prefix(_) | Component::RootDir => real.push(component),
        }
    }
    real
}
