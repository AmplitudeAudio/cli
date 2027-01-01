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

//! The files of a type of asset.
//!
//! The index of the assets, `am project validate` and `am project build` all
//! use this list. An asset that one of them sees is an asset for all of them.

use std::path::{Path, PathBuf};

use walkdir::WalkDir;

use crate::common::amignore::AmIgnore;

/// The files of a type of asset, and what could not be read.
#[derive(Debug, Default)]
pub struct AssetFiles {
    /// Sorted, so that messages keep the same order everywhere.
    pub files: Vec<PathBuf>,
    pub errors: Vec<walkdir::Error>,
}

/// Lists the JSON files of `type_dir` and of all the folders below it, without the ignored ones.
///
/// Links to files are listed, but links to folders are not followed.
pub fn list_asset_files(type_dir: &Path, ignore: &AmIgnore) -> AssetFiles {
    let mut list = AssetFiles::default();
    for entry in WalkDir::new(type_dir).sort_by_file_name() {
        match entry {
            Ok(entry) => {
                let path = entry.into_path();
                if path.extension().is_some_and(|ext| ext == "json")
                    && !path.is_dir()
                    && !ignore.is_ignored(&path)
                {
                    list.files.push(path);
                }
            }
            Err(error) => list.errors.push(error),
        }
    }
    list
}
