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

//! The prompts for faders: the ones of the SDK, and any other of a plugin.

mod common;

use am::forms::fader::{OTHER_FADER_LABEL, prompt_fader, prompt_fader_change};
use common::scripted_input::ScriptedInput;

#[test]
fn test_the_first_fader_offered_is_the_default_and_plugins_come_last() {
    let input = ScriptedInput::new(&["EaseIn"], &[]);
    assert_eq!(prompt_fader(&input, "Fader", "Linear").unwrap(), "EaseIn");
    let options = input.options_seen.lock().unwrap()[0].clone();
    assert_eq!(options.first().unwrap(), "Linear");
    assert_eq!(options.last().unwrap(), OTHER_FADER_LABEL);
    assert_eq!(options.iter().filter(|o| *o == "Linear").count(), 1);
}

#[test]
fn test_a_plugin_fader_can_be_typed() {
    let input = ScriptedInput::new(&[OTHER_FADER_LABEL], &["Bounce"]);
    assert_eq!(prompt_fader(&input, "Fader", "Linear").unwrap(), "Bounce");
    input.assert_all_consumed();
}

#[test]
fn test_an_update_keeps_a_plugin_fader() {
    let input = ScriptedInput::new(&["Bounce"], &[]);
    let kept = prompt_fader_change(&input, "Fader", Some("Bounce"), "Linear").unwrap();
    assert_eq!(kept, None);
    assert!(input.saw_prompt("Fader (current: Bounce)"));
    assert_eq!(input.options_seen.lock().unwrap()[0][0], "Bounce");
}

#[test]
fn test_an_update_repairs_a_missing_fader() {
    for missing in [None, Some("")] {
        let input = ScriptedInput::new(&["Linear"], &[]);
        let picked = prompt_fader_change(&input, "Fader", missing, "Linear").unwrap();
        assert_eq!(picked.as_deref(), Some("Linear"));
        assert!(input.saw_prompt("unset"));
    }
}
