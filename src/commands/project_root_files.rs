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

//! Validation of the bus (`*.buses.json`) and engine config (`*.config.json`)
//! files for `am project validate`. (`am project build` does not call this;
//! it compiles these files through the generic converter, which only needs
//! them to be valid for `flatc`.)
//!
//! They are named files, not assets under `sources/`. They live in the
//! sources dir (where `am project init` and the build look for them); the
//! project root is scanned too for legacy layouts.

use std::path::{Path, PathBuf};

use crate::assets::{AssetType, ProjectValidator};
use crate::common::amignore::AmIgnore;
use crate::common::utils::config_write_dir;
use crate::forms::fader::fader_warnings;
use crate::forms::references::RefTarget;
use crate::services::engine_config::reference_problems;

use serde_json::Value;

use crate::assets::{
    ValidationError,
    bus::{scan_bus_files_except, validate_bus_file},
    engine_config::{scan_engine_configs_except, validate_engine_config},
};

/// Which kind of root-level file a finding is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RootFileKind {
    Buses,
    EngineConfig,
}

impl RootFileKind {
    /// The label printed as the finding's type.
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Buses => "buses",
            Self::EngineConfig => "engine-config",
        }
    }
}

/// One problem found in a root-level file.
#[derive(Debug)]
pub(super) struct RootFileFinding {
    pub(super) file: String,
    pub(super) kind: RootFileKind,
    pub(super) error: String,
    pub(super) why: String,
    pub(super) suggestion: String,
    pub(super) field: Option<String>,
}

/// Findings plus the number of files that were checked.
#[derive(Debug, Default)]
pub(super) struct RootFileReport {
    pub(super) findings: Vec<RootFileFinding>,
    pub(super) warnings: Vec<String>,
    pub(super) bus_files: usize,
    pub(super) engine_configs: usize,
}

fn relative(project_root: &Path, path: &Path) -> String {
    path.strip_prefix(project_root)
        .unwrap_or(path)
        .to_string_lossy()
        .to_string()
}

fn finding(
    project_root: &Path,
    path: &Path,
    kind: RootFileKind,
    error: &ValidationError,
) -> RootFileFinding {
    RootFileFinding {
        file: relative(project_root, path),
        kind,
        error: error.what().to_string(),
        why: error.why().to_string(),
        suggestion: error.suggestion().to_string(),
        field: error.field.clone(),
    }
}

fn unreadable(
    project_root: &Path,
    dir: &Path,
    kind: RootFileKind,
    problem: &str,
) -> RootFileFinding {
    RootFileFinding {
        file: relative(project_root, dir),
        kind,
        error: problem.to_string(),
        why: "The file could not be read or is not valid JSON".to_string(),
        suggestion: "Fix the JSON syntax or restore the file".to_string(),
        field: None,
    }
}

/// Validates the bus and/or engine config files of the project (sources dir
/// and project root; a file is checked once).
pub(super) fn validate_root_files(
    project_root: &Path,
    ignore: &AmIgnore,
    validator: Option<&ProjectValidator>,
    buses: bool,
    engine_configs: bool,
) -> RootFileReport {
    let mut report = RootFileReport::default();
    if buses {
        check_files(
            &mut report,
            project_root,
            ignore,
            RootFileKind::Buses,
            validate_bus_file,
        );
    }
    if engine_configs {
        check_files(
            &mut report,
            project_root,
            ignore,
            RootFileKind::EngineConfig,
            validate_engine_config,
        );
        if let Some(validator) = validator {
            check_config_references(&mut report, project_root, ignore, validator);
        }
    }
    report
}

/// The SDK fails to initialise when `mixer.pipeline` or `buses_file` name a
/// file the build does not produce, so each engine config must point at an
/// existing pipeline asset and bus file.
fn check_config_references(
    report: &mut RootFileReport,
    project_root: &Path,
    ignore: &AmIgnore,
    validator: &ProjectValidator,
) {
    let Ok(configs) = scan_engine_configs_except(project_root, ignore) else {
        return;
    };
    let pipelines: Vec<String> = validator
        .list(RefTarget::Asset(AssetType::Pipeline))
        .into_iter()
        .map(|p| p.name)
        .collect();
    let bus_files: Vec<String> = scan_bus_files_except(project_root, ignore)
        .map(|scan| scan.files.into_iter().map(|f| f.name).collect())
        .unwrap_or_default();
    for config in configs.files {
        for e in reference_problems(&config.value, &pipelines, &bus_files) {
            report.findings.push(RootFileFinding {
                file: relative(project_root, &config.path),
                kind: RootFileKind::EngineConfig,
                error: e.what,
                why: e.why,
                suggestion: e.suggestion,
                field: None,
            });
        }
    }
}

fn check_files(
    report: &mut RootFileReport,
    project_root: &Path,
    ignore: &AmIgnore,
    kind: RootFileKind,
    rules: fn(&Value) -> Result<(), ValidationError>,
) {
    let (files, problems): (Vec<(PathBuf, Value)>, Vec<String>) = match kind {
        RootFileKind::Buses => match scan_bus_files_except(project_root, ignore) {
            Ok(scan) => (
                scan.files.into_iter().map(|f| (f.path, f.value)).collect(),
                // Id collisions are advice for `am asset bus`, not file errors.
                scan.problems
                    .into_iter()
                    .filter(|p| p.starts_with("Invalid"))
                    .collect(),
            ),
            Err(e) => (Vec::new(), vec![e.to_string()]),
        },
        RootFileKind::EngineConfig => match scan_engine_configs_except(project_root, ignore) {
            Ok(scan) => (
                scan.files.into_iter().map(|f| (f.path, f.value)).collect(),
                scan.problems,
            ),
            Err(e) => (Vec::new(), vec![e.to_string()]),
        },
    };

    for (path, value) in files {
        match kind {
            RootFileKind::Buses => report.bus_files += 1,
            RootFileKind::EngineConfig => report.engine_configs += 1,
        }
        for warning in fader_warnings(&value) {
            let file = relative(project_root, &path);
            report.warnings.push(format!("{file}: {warning}"));
        }
        if let Err(error) = rules(&value) {
            report
                .findings
                .push(finding(project_root, &path, kind, &error));
        }
    }
    for problem in problems {
        report.findings.push(unreadable(
            project_root,
            &config_write_dir(project_root),
            kind,
            &problem,
        ));
    }
}
