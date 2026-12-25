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

//! The entries of a collection are compiled with the type the author gave them.

use am::compiler::flatc::compile_json_to_binary;
use am::config::sdk::discover_sdk;
use am::presentation::JsonOutput;
use flatbuffers::{ForwardsUOffset, Table, Vector};
use flatbuffers_reflection::reflection::{Schema, root_as_schema};

fn collection_schema() -> Vec<u8> {
    let sdk = discover_sdk().expect("AM_SDK_PATH must point at an SDK with schemas/*.bfbs");
    std::fs::read(sdk.schemas_dir().join("collection_definition.bfbs")).unwrap()
}

fn slot(schema: &Schema<'_>, table: &str, field: &str) -> u16 {
    let object = schema
        .objects()
        .iter()
        .find(|o| o.name().ends_with(table))
        .unwrap_or_else(|| panic!("no table {table}"));
    let field = object
        .fields()
        .iter()
        .find(|f| f.name() == field)
        .unwrap_or_else(|| panic!("no field {field}"));
    field.offset()
}

fn compile(schema: &[u8], entries: &str) -> anyhow::Result<Vec<u8>> {
    let json = format!(r#"{{"id": 1, "name": "steps", "bus": 1, {entries}}}"#);
    compile_json_to_binary(schema, &json, &JsonOutput::new())
}

/// The compiled weights, `None` for an entry left at the default.
fn weights(schema: &[u8], compiled: &[u8]) -> Vec<Option<f32>> {
    let schema = root_as_schema(schema).unwrap();
    let sounds = slot(&schema, "CollectionDefinition", "sounds");
    let weight = slot(&schema, "RandomSchedulerCollectionEntry", "weight");
    unsafe {
        let root = flatbuffers::root_unchecked::<Table>(compiled);
        root.get::<ForwardsUOffset<Vector<ForwardsUOffset<Table>>>>(sounds, None)
            .expect("the collection must have sounds")
            .iter()
            .map(|entry| entry.get::<f32>(weight, None))
            .collect()
    }
}

#[test]
fn test_random_entries_keep_their_weight() {
    let schema = collection_schema();
    let compiled = compile(
        &schema,
        r#""sounds_type": ["Random", "Random"],
           "sounds": [{"sound": 1, "weight": 7.5}, {"sound": 2, "weight": 0.25}]"#,
    )
    .unwrap();
    assert_eq!(weights(&schema, &compiled), [Some(7.5), Some(0.25)]);
}

#[test]
fn test_each_entry_has_its_own_type() {
    let schema = collection_schema();
    let compiled = compile(
        &schema,
        r#""sounds_type": ["Default", "Random"],
           "sounds": [{"sound": 1}, {"sound": 2, "weight": 3.0}]"#,
    )
    .unwrap();
    assert_eq!(weights(&schema, &compiled), [None, Some(3.0)]);
}

/// The verifier of the engine wants both vectors or none.
#[test]
fn test_no_entry_needs_no_type() {
    let schema = collection_schema();
    let compiled = compile(&schema, r#""sounds": []"#).unwrap();
    let schema = root_as_schema(&schema).unwrap();
    let root = unsafe { flatbuffers::root_unchecked::<Table>(&compiled) };
    for field in ["sounds", "sounds_type"] {
        let slot = slot(&schema, "CollectionDefinition", field);
        assert_eq!(root.vtable().get(slot), 0, "{field}");
    }
}

#[test]
fn test_entries_without_a_valid_type_are_refused() {
    let schema = collection_schema();
    let sounds = r#""sounds": [{"sound": 1}, {"sound": 2}]"#;
    for (types, reason) in [
        ("", "sounds_type"),
        (r#""sounds_type": ["Random"], "#, "1 type"),
        (r#""sounds_type": ["Random", "Unknown"], "#, "Unknown"),
        (r#""sounds_type": ["Random", "NONE"], "#, "NONE"),
    ] {
        let error = compile(&schema, &format!("{types}{sounds}")).expect_err(types);
        assert!(format!("{error:#}").contains(reason), "{types}: {error:#}");
    }
}
