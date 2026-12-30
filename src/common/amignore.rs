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

//! The `.amignore` file at the root of a project: the files of its asset
//! directories that are not part of it, in the format of a `.gitignore`.
//!
//! `am project validate` and `am project build` skip them, as Amplitude
//! Studio does. The `am asset` commands still see them.

use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result};
use ignore::gitignore::{Gitignore, GitignoreBuilder};

/// The name of the file, at the root of the project.
pub const AMIGNORE_FILE: &str = ".amignore";

/// The files that are not part of a project.
#[derive(Debug, Clone)]
pub struct AmIgnore {
    project_root: PathBuf,
    rules: Gitignore,
}

impl AmIgnore {
    /// Ignores nothing.
    pub fn none() -> Self {
        Self {
            project_root: PathBuf::new(),
            rules: Gitignore::empty(),
        }
    }

    /// Reads the `.amignore` of a project. Without one, nothing is ignored.
    ///
    /// # Errors
    ///
    /// When the file cannot be read or has an invalid pattern: files that must not be in the game
    /// could end up in it.
    pub fn load(project_root: &Path) -> Result<Self> {
        let file = project_root.join(AMIGNORE_FILE);
        if !file.exists() {
            return Ok(Self::none());
        }
        let mut builder = GitignoreBuilder::new(project_root);
        if let Some(error) = builder.add(&file) {
            return Err(error).with_context(|| format!("Invalid {}", file.display()));
        }
        Ok(Self {
            project_root: project_root.to_path_buf(),
            rules: builder
                .build()
                .with_context(|| format!("Invalid {}", file.display()))?,
        })
    }

    /// Whether the file at `path` is ignored, itself or with one of its folders. A file outside
    /// the project never is.
    pub fn is_ignored(&self, path: &Path) -> bool {
        without_dots(path)
            .strip_prefix(without_dots(&self.project_root))
            .is_ok_and(|relative| {
                self.rules
                    .matched_path_or_any_parents(relative, false)
                    .is_ignore()
            })
    }
}

/// The path with its `.` and `..` worked out, without looking at the disk.
fn without_dots(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir if result.file_name().is_some() => {
                result.pop();
            }
            other => result.push(other),
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ignored(patterns: &str, path: &str) -> bool {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join(AMIGNORE_FILE), patterns).unwrap();
        AmIgnore::load(root.path())
            .unwrap()
            .is_ignored(&root.path().join(path))
    }

    #[test]
    fn test_the_pattern_of_the_sdk_sample_matches_at_every_depth() {
        let patterns = "# Test files\n**/tests.*.json\n";
        assert!(ignored(patterns, "tests.invalid.config.json"));
        assert!(ignored(patterns, "pipelines/tests.invalid.json"));
        assert!(ignored(patterns, "sounds/fx/tests.a.json"));
        assert!(!ignored(patterns, "sounds/tests.json"));
        assert!(!ignored(patterns, "pc.config.json"));
    }

    #[test]
    fn test_a_folder_takes_its_files_and_the_last_pattern_decides() {
        assert!(ignored("drafts/\n", "sounds/drafts/a.json"));
        assert!(!ignored("*.json\n!keep.json\n", "sounds/keep.json"));
        assert!(!ignored("/sounds/a.json\n", "events/sounds/a.json"));
    }

    #[test]
    fn test_nothing_is_ignored_without_the_file_or_outside_the_project() {
        let root = tempfile::tempdir().unwrap();
        let none = AmIgnore::load(root.path()).unwrap();
        assert!(!none.is_ignored(&root.path().join("tests.a.json")));

        std::fs::write(root.path().join(AMIGNORE_FILE), "*.json").unwrap();
        let all = AmIgnore::load(root.path()).unwrap();
        assert!(all.is_ignored(&root.path().join("a.json")));
        assert!(!all.is_ignored(&root.path().parent().unwrap().join("a.json")));
        assert!(!all.is_ignored(&root.path().join("../a.json")));
        assert!(all.is_ignored(&root.path().join("sounds/../a.json")));
    }

    #[test]
    fn test_a_file_that_cannot_be_used_is_an_error() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join(AMIGNORE_FILE);
        std::fs::write(&file, "ok.json\n{a,b\n").unwrap();
        let error = AmIgnore::load(root.path()).unwrap_err();
        assert!(error.to_string().contains(AMIGNORE_FILE), "{error:#}");

        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert!(AmIgnore::load(root.path()).is_err());
    }
}
