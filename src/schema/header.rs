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

//! The version of the format an asset is compiled to.
//!
//! The SDK refuses the assets that do not carry it. It belongs to the compiler: it is
//! never written to the JSON sources, nor shown among the fields of an asset.

use anyhow::{Context, Result};
use flatbuffers_reflection::reflection::{BaseType, Field, Schema, root_as_schema};
use serde_json::{Map, Value, json};

use super::loader::leaf_name;

const HEADER_TABLE: &str = "DataHeader";
const VERSION_FIELD: &str = "format_version";
const CURRENT_VERSION: &str = "Current";

/// Whether `field` holds the header the compiler writes.
pub fn is_header(schema: &Schema, field: &Field) -> bool {
    field.type_().base_type() == BaseType::Obj
        && leaf_name(schema.objects().get(field.type_().index() as usize).name()) == HEADER_TABLE
}

/// Where the version of the format is in an asset, and the one this SDK compiles to.
struct FormatVersion {
    header: String,
    /// Offsets in the vtables of the root table and of the header.
    header_offset: usize,
    version_offset: usize,
    current: u32,
}

/// Returns `None` for the SDKs older than the versioned format.
fn format_version(schema: &Schema) -> Result<Option<FormatVersion>> {
    let Some(root) = schema.root_table() else {
        return Ok(None);
    };
    let Some(header) = root.fields().iter().find(|f| is_header(schema, f)) else {
        return Ok(None);
    };

    let table = schema.objects().get(header.type_().index() as usize);
    let version = table
        .fields()
        .iter()
        .find(|f| f.name() == VERSION_FIELD && f.type_().base_type() == BaseType::UInt)
        .with_context(|| format!("{HEADER_TABLE} has no 32-bit {VERSION_FIELD} field"))?;

    let enum_index = usize::try_from(version.type_().index())
        .ok()
        .filter(|i| *i < schema.enums().len())
        .with_context(|| format!("{HEADER_TABLE}.{VERSION_FIELD} is not an enum"))?;
    let current = schema
        .enums()
        .get(enum_index)
        .values()
        .iter()
        .find(|v| v.name() == CURRENT_VERSION)
        .and_then(|v| u32::try_from(v.value()).ok())
        .with_context(|| format!("the SDK schema has no {CURRENT_VERSION} format version"))?;

    Ok(Some(FormatVersion {
        header: header.name().to_string(),
        header_offset: header.offset().into(),
        version_offset: version.offset().into(),
        current,
    }))
}

/// Sets the version of the format on the asset about to be compiled.
pub fn stamp(schema: &Schema, asset: &mut Map<String, Value>) -> Result<()> {
    if let Some(format) = format_version(schema)? {
        asset.insert(format.header, json!({ VERSION_FIELD: format.current }));
    }
    Ok(())
}

/// Whether a compiled asset has the version of the format this SDK compiles to.
///
/// Always true for the SDKs older than the versioned format.
pub fn is_current(schema_bytes: &[u8], compiled: &[u8]) -> bool {
    let Ok(schema) = root_as_schema(schema_bytes) else {
        return false;
    };
    match format_version(&schema) {
        Ok(Some(format)) => read_version(&format, compiled) == Some(format.current),
        Ok(None) => true,
        Err(_) => false,
    }
}

// `SafeBuffer` cannot read the version: it refuses every asset with a vector of unions.
fn read_version(format: &FormatVersion, compiled: &[u8]) -> Option<u32> {
    let root = follow(compiled, 0)?;
    let header = follow(
        compiled,
        field_position(compiled, root, format.header_offset)?,
    )?;
    read_u32(
        compiled,
        field_position(compiled, header, format.version_offset)?,
    )
}

fn read<const N: usize>(buffer: &[u8], position: usize) -> Option<[u8; N]> {
    buffer
        .get(position..position.checked_add(N)?)?
        .try_into()
        .ok()
}

fn read_u16(buffer: &[u8], position: usize) -> Option<usize> {
    read(buffer, position).map(|bytes| u16::from_le_bytes(bytes).into())
}

fn read_u32(buffer: &[u8], position: usize) -> Option<u32> {
    read(buffer, position).map(u32::from_le_bytes)
}

/// Position of the table the offset at `position` points to.
fn follow(buffer: &[u8], position: usize) -> Option<usize> {
    position.checked_add(read_u32(buffer, position)?.try_into().ok()?)
}

/// Position of a field of the table at `table`; `None` when the table does not have it.
fn field_position(buffer: &[u8], table: usize, field_offset: usize) -> Option<usize> {
    let to_vtable = i32::from_le_bytes(read(buffer, table)?);
    let vtable = usize::try_from(i64::try_from(table).ok()? - i64::from(to_vtable)).ok()?;
    if field_offset >= read_u16(buffer, vtable)? {
        return None;
    }
    match read_u16(buffer, vtable.checked_add(field_offset)?)? {
        0 => None,
        offset => table.checked_add(offset),
    }
}
