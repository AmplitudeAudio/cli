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

//! Every compiled asset carries the version of its format, which only the compiler writes.

use std::fs;
use std::path::Path;

use am::assets::AssetType;
use am::compiler::flatc::compile_json_to_binary;
use am::compiler::{BuildSummary, compile_project, get_conversion_entries};
use am::config::sdk::{SdkLocation, discover_sdk};
use am::presentation::JsonOutput;
use am::schema::header::is_current;
use am::schema::loader::{load_schemas, table_field_names};
use flatbuffers_reflection::SafeBuffer;
use flatbuffers_reflection::reflection::root_as_schema;
use tempfile::TempDir;

/// `Current` is 3 in this schema, unlike in the SDK: the version has to come from the schema.
const VERSIONED: &[u8] = include_bytes!("fixtures/versioned_asset.bfbs");
/// What the schemas of the SDK were before the format had a version.
const UNVERSIONED: &[u8] = include_bytes!("fixtures/unversioned_asset.bfbs");

/// What the engine config requires. The other assets require nothing, and ignore these fields.
const ENGINE_CONFIG: &str = r#"{
    "output": {},
    "mixer": {"pipeline": "pc.ampipeline"},
    "game": {},
    "buses_file": "main.buses.ambus"
}"#;

fn compile(schema: &[u8], json: &str) -> Vec<u8> {
    compile_json_to_binary(schema, json, &JsonOutput::new()).expect("the asset must compile")
}

fn version_of(schema: &[u8], compiled: &[u8]) -> i64 {
    let schema = root_as_schema(schema).unwrap();
    let buffer = SafeBuffer::new(compiled, &schema).unwrap();
    let header = buffer.get_root().get_field_table("header").unwrap();
    header
        .expect("the asset must have a header")
        .get_any_field_integer("format_version")
        .unwrap()
}

/// An SDK whose only schema is the one of the sounds, and a project with one sound.
fn project(schema: &[u8]) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("schemas")).unwrap();
    fs::create_dir_all(dir.path().join("sources/sounds")).unwrap();
    fs::write(dir.path().join("sources/sounds/a.json"), r#"{"id": 1}"#).unwrap();
    install_schema(dir.path(), schema);
    dir
}

fn install_schema(root: &Path, schema: &[u8]) {
    let path = root.join("schemas/sound_definition.bfbs");
    fs::write(&path, schema).unwrap();

    // An installed SDK keeps the dates of its release, older than the assets of the project.
    let release = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    let file = fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(release).unwrap();
}

fn build(root: &Path) -> BuildSummary {
    let sdk = SdkLocation::new_for_test(root.to_path_buf());
    let (sources, output) = (root.join("sources"), root.join("build"));
    compile_project(root, &sources, &output, &sdk, true, &JsonOutput::new()).unwrap()
}

#[test]
fn test_compiled_asset_has_the_current_version_of_the_schema() {
    let compiled = compile(VERSIONED, r#"{"id": 1, "name": "a"}"#);
    assert_eq!(version_of(VERSIONED, &compiled), 3);
    assert!(is_current(VERSIONED, &compiled));
}

#[test]
fn test_header_of_the_source_is_replaced() {
    for header in [
        r#"{"format_version": 1}"#,
        r#"{"format_version": "Unversioned"}"#,
        "{}",
        "null",
    ] {
        let compiled = compile(VERSIONED, &format!(r#"{{"header": {header}, "id": 1}}"#));
        assert_eq!(version_of(VERSIONED, &compiled), 3, "header: {header}");
    }
}

#[test]
fn test_older_sdk_compiles_without_a_version() {
    let compiled = compile(UNVERSIONED, r#"{"id": 1, "name": "a"}"#);
    let schema = root_as_schema(UNVERSIONED).unwrap();
    let buffer = SafeBuffer::new(&compiled, &schema).unwrap();
    let id = buffer.get_root().get_any_field_integer("id").unwrap();
    assert_eq!(id, 1);
    assert!(is_current(UNVERSIONED, &compiled));
}

#[test]
fn test_unversioned_and_broken_assets_are_not_current() {
    let old = compile(UNVERSIONED, r#"{"id": 1, "name": "a"}"#);
    assert!(!is_current(VERSIONED, &old));

    let compiled = compile(VERSIONED, r#"{"id": 1, "name": "a"}"#);
    assert!(!is_current(VERSIONED, &[]));
    assert!(!is_current(VERSIONED, &[0xFF; 64]));
    for end in 0..compiled.len() {
        // Must not read past the end of a file cut short.
        is_current(VERSIONED, &compiled[..end]);
    }
}

#[test]
fn test_build_compiles_again_what_an_older_sdk_compiled() {
    let project = project(UNVERSIONED);
    let root = project.path();
    let source = fs::read_to_string(root.join("sources/sounds/a.json")).unwrap();

    assert_eq!(build(root).compiled, 1);
    assert_eq!(build(root).skipped, 1);

    // Neither the source nor the schema is newer than the compiled asset.
    install_schema(root, VERSIONED);
    assert_eq!(build(root).compiled, 1);
    let compiled = fs::read(root.join("build/sounds/a.amsound")).unwrap();
    assert_eq!(version_of(VERSIONED, &compiled), 3);

    assert_eq!(build(root).skipped, 1);
    let untouched = fs::read_to_string(root.join("sources/sounds/a.json")).unwrap();
    assert_eq!(untouched, source);
}

#[test]
fn test_header_is_not_a_field_to_fill_in() {
    let project = project(VERSIONED);
    let sdk = SdkLocation::new_for_test(project.path().to_path_buf());
    let registry = load_schemas(&sdk, &JsonOutput::new()).unwrap();
    let fields = &registry.get(AssetType::Sound).unwrap().fields;
    let names: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["id", "name"]);

    let names = table_field_names(&sdk, "sound_definition.bfbs", "SoundDefinition").unwrap();
    assert_eq!(names, ["id", "name"]);
}

/// Each asset type has its own schema, and a single one without the header would be refused by the engine.
#[test]
fn test_every_asset_type_of_the_sdk_has_a_version() {
    let sdk = discover_sdk().expect("AM_SDK_PATH must point at an SDK with schemas/*.bfbs");
    let common = fs::read(sdk.schemas_dir().join("common.bfbs")).unwrap();
    let common = root_as_schema(&common).unwrap();
    if !common
        .objects()
        .iter()
        .any(|o| o.name().ends_with(".DataHeader"))
    {
        eprintln!("skipped: the format of this SDK has no version");
        return;
    }

    for entry in get_conversion_entries() {
        let schema = fs::read(sdk.schemas_dir().join(&entry.schema_file)).unwrap();
        let compiled = compile(&schema, ENGINE_CONFIG);
        assert!(is_current(&schema, &compiled), "{}", entry.schema_file);
    }
}
