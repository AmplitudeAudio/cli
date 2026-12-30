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

//! The paths that `am` stores and prints.

use std::io;
use std::path::{Component, MAIN_SEPARATOR, Path, PathBuf};

/// The path with its `.` and `..` worked out, without looking at the disk.
pub fn without_dots(path: &Path) -> PathBuf {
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

/// The full path of a folder that exists: absolute and without `.` or `..`, so that it means the
/// same from every folder. Its links stay as they were typed.
pub fn full_path(folder: &Path) -> io::Result<PathBuf> {
    let typed = std::path::absolute(std::env::current_dir()?.join(folder))?;
    let full = without_dots(&typed);
    // For the system, the `..` after a link is the parent of the target of the link.
    if same_file::is_same_file(&full, &typed).unwrap_or(false) {
        Ok(full)
    } else {
        typed.canonicalize()
    }
}

/// The name of a file in messages: its path from the root of the project, with `/` on every system.
///
/// Amplitude Studio finds the file with it.
pub fn path_in_project(project_root: &Path, file: &Path) -> String {
    let path = file.strip_prefix(project_root).unwrap_or(file);
    without_dots(path)
        .to_string_lossy()
        .replace(MAIN_SEPARATOR, "/")
}
