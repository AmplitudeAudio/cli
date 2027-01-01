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

//! The names of faders.
//!
//! The SDK finds a fader by its exact name (`Fader::Find`) among the ones it
//! registers and the ones of the plugins of the game. This tool cannot see the
//! plugins, so a name it does not know is worth a warning and never an error.

use std::collections::BTreeSet;

use anyhow::Result;
use inquire::validator::Validation;
use serde_json::Value;

use crate::assets::extensions::FADER_ALGORITHM_NAMES;
use crate::input::Input;

/// The option of the prompts for a fader the SDK does not register.
pub const OTHER_FADER_LABEL: &str = "Other (plugin fader)";
/// The question asked after it.
pub const PLUGIN_FADER_PROMPT: &str = "Plugin fader name";

/// The fader to write for what a user typed: a fader of the SDK in its exact spelling, any other
/// name as it is, and `None` for an empty one.
pub fn resolve_fader(text: &str) -> Option<String> {
    let text = text.trim();
    let known = FADER_ALGORITHM_NAMES
        .iter()
        .find(|name| name.eq_ignore_ascii_case(text));
    (!text.is_empty()).then(|| known.copied().unwrap_or(text).to_string())
}

/// One warning for each fader of an asset that the SDK does not register, wherever it is in the
/// asset.
pub fn fader_warnings(asset: &Value) -> Vec<String> {
    let mut names = BTreeSet::new();
    collect_faders(asset, &mut names);
    names
        .into_iter()
        .filter(|name| !name.is_empty() && !FADER_ALGORITHM_NAMES.contains(name))
        .map(|name| {
            let hint = resolve_fader(name)
                .filter(|known| known != name && FADER_ALGORITHM_NAMES.contains(&known.as_str()))
                .map(|known| format!(" Did you mean '{known}'? The SDK compares fader names exactly."))
                .unwrap_or_default();
            format!(
                "'{name}' is not a fader the SDK registers by default (built-in: {}); the asset only loads if a plugin registers a fader with that exact name.{hint}",
                FADER_ALGORITHM_NAMES.join(", ")
            )
        })
        .collect()
}

fn collect_faders<'a>(value: &'a Value, names: &mut BTreeSet<&'a str>) {
    match value {
        Value::Object(fields) => {
            for (key, value) in fields {
                match value {
                    Value::String(name) if key == "fader" => {
                        names.insert(name);
                    }
                    _ => collect_faders(value, names),
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| collect_faders(item, names)),
        _ => {}
    }
}

fn non_empty(value: &str) -> Result<Validation, inquire::CustomUserError> {
    Ok(if value.trim().is_empty() {
        Validation::Invalid("The fader name cannot be empty".into())
    } else {
        Validation::Valid
    })
}

/// Asks for a fader. `first` is offered first, so that accepting the first option takes it; it can
/// be the fader of a plugin.
pub fn prompt_fader(input: &dyn Input, label: &str, first: &str) -> Result<String> {
    let mut options = vec![first.to_string()];
    options.extend(
        FADER_ALGORITHM_NAMES
            .iter()
            .filter(|name| **name != first)
            .map(|name| name.to_string()),
    );
    options.push(OTHER_FADER_LABEL.to_string());

    let chosen = input.select(label, &options)?;
    if chosen != OTHER_FADER_LABEL {
        return Ok(chosen);
    }
    let name = input.prompt_text(PLUGIN_FADER_PROMPT, Some("MyFader"), None, Some(&non_empty))?;
    Ok(resolve_fader(&name).unwrap_or(name))
}

/// Asks for a fader and shows the current one, which is offered first; `None` when it stays.
///
/// A missing name (a file the SDK cannot load) shows as "unset", so any pick repairs it.
pub fn prompt_fader_change(
    input: &dyn Input,
    label: &str,
    current: Option<&str>,
    default: &str,
) -> Result<Option<String>> {
    let current = current.filter(|name| !name.trim().is_empty());
    let prompt = format!("{label} (current: {})", current.unwrap_or("unset"));
    let chosen = prompt_fader(input, &prompt, current.unwrap_or(default))?;
    Ok((Some(chosen.as_str()) != current).then_some(chosen))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_a_fader_of_the_sdk_gets_its_spelling_and_another_name_stays() {
        assert_eq!(resolve_fader(" easeinout ").as_deref(), Some("EaseInOut"));
        assert_eq!(resolve_fader("exponential").as_deref(), Some("Exponential"));
        assert_eq!(resolve_fader("my_Fader").as_deref(), Some("my_Fader"));
        assert_eq!(resolve_fader("  "), None);
    }

    #[test]
    fn test_each_unknown_fader_of_an_asset_has_one_warning() {
        let asset = json!({
            "name": "Wobble is only a name here",
            "fader": "Linear",
            "gain_curve": { "parts": [{ "fader": "Bounce" }, { "fader": "Bounce" }] },
            "fade_settings": { "fade_attack": { "fader": "linear" }, "fade_release": { "fader": "" } },
        });
        let warnings = fader_warnings(&asset);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(warnings[0].starts_with("'Bounce' is not a fader"));
        assert!(!warnings[0].contains("Did you mean"));
        assert!(warnings[1].contains("Did you mean 'Linear'?"));
    }
}
