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

//! End-to-end flow on a project created by `am project init` (default
//! template), driven through the real command handlers.
//!
//! The bus and engine config files that `init` writes live in the sources
//! dir; every command must find them there.
//!
//! These change the process working directory; run with `--test-threads=1`.

mod common;

use std::path::{Path, PathBuf};

use am::app::{App, Commands};
use am::common::errors::{as_cli_error, codes};
use am::database::{db_create_project, db_get_project_by_name, db_set_project_favorite};
use am::input::{Input, NonInteractiveInput};
use clap::Parser;
use common::fixtures::{CaptureOutput, MigratedDatabaseFixture};
use common::scripted_input::ScriptedInput;
use serde_json::Value;

struct CwdGuard(Option<PathBuf>);

impl CwdGuard {
    fn enter(path: &Path) -> Self {
        let previous = std::env::current_dir().ok();
        std::env::set_current_dir(path).unwrap();
        Self(previous)
    }
}

impl Drop for CwdGuard {
    fn drop(&mut self) {
        if let Some(dir) = self.0.take() {
            let _ = std::env::set_current_dir(dir);
        }
    }
}

struct Flow {
    db: MigratedDatabaseFixture,
    workspace: tempfile::TempDir,
}

impl Flow {
    fn project(&self) -> PathBuf {
        self.workspace.path().join("game")
    }

    fn sources(&self) -> PathBuf {
        self.project().join("sources")
    }

    /// Runs `am <args>` from `dir`, returning the result and what was printed.
    async fn am_in(&self, dir: &Path, args: &[&str]) -> (anyhow::Result<()>, CaptureOutput) {
        self.am_with(dir, args, &NonInteractiveInput).await
    }

    async fn am_with(
        &self,
        dir: &Path,
        args: &[&str],
        input: &dyn Input,
    ) -> (anyhow::Result<()>, CaptureOutput) {
        let output = CaptureOutput::json();
        let result = self.am_to(dir, args, input, &output).await;
        (result, output)
    }

    async fn am_to(
        &self,
        dir: &Path,
        args: &[&str],
        input: &dyn Input,
        output: &CaptureOutput,
    ) -> anyhow::Result<()> {
        let mut argv = vec!["am"];
        argv.extend_from_slice(args);
        let command = App::try_parse_from(argv).expect("should parse").command;
        let _cwd = CwdGuard::enter(dir);
        let db = Some(self.db.database());
        match &command {
            Commands::Asset { command } => {
                am::commands::asset::handler(command, db, input, output).await
            }
            Commands::Project { command } => {
                am::commands::project::handler(command, db, input, output).await
            }
            Commands::Template { command } => {
                am::commands::template::handler(command, db, input, output).await
            }
            _ => panic!("unexpected command"),
        }
    }

    async fn am(&self, args: &[&str]) -> (anyhow::Result<()>, CaptureOutput) {
        self.am_in(&self.project(), args).await
    }

    async fn ok(&self, args: &[&str]) -> CaptureOutput {
        let (result, output) = self.am(args).await;
        if let Err(e) = result {
            panic!("`am {}` failed: {e:#}", args.join(" "));
        }
        output
    }
}

async fn fresh_project() -> Flow {
    let flow = Flow {
        db: MigratedDatabaseFixture::new().await.unwrap(),
        workspace: tempfile::tempdir().unwrap(),
    };
    let (result, _) = flow
        .am_in(
            flow.workspace.path(),
            &[
                "project",
                "init",
                "game",
                "--template",
                "default",
                "--no-register",
            ],
        )
        .await;
    result.expect("project init should succeed");
    flow
}

fn code_of(err: &anyhow::Error) -> i32 {
    as_cli_error(err).expect("a CliError").code
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn names(output: &CaptureOutput, key: &str, field: &str) -> Vec<String> {
    output.last_success().unwrap()[key]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|r| r[field].as_str().map(str::to_string))
        .collect()
}

#[tokio::test]
async fn test_init_places_bus_and_config_in_sources_dir() {
    let flow = fresh_project().await;
    assert!(flow.sources().join("pc.buses.json").exists());
    assert!(flow.sources().join("pc.config.json").exists());
    assert!(!flow.project().join("pc.buses.json").exists());
}

#[tokio::test]
async fn test_bus_list_and_engine_config_list_see_template_files() {
    let flow = fresh_project().await;

    let buses = names(&flow.ok(&["asset", "bus", "list"]).await, "buses", "name");
    for expected in ["master", "voices", "environment"] {
        assert!(buses.contains(&expected.to_string()), "buses: {buses:?}");
    }

    let configs = names(
        &flow.ok(&["asset", "engine-config", "list"]).await,
        "files",
        "file",
    );
    assert_eq!(configs, vec!["pc".to_string()]);
}

#[tokio::test]
async fn test_full_flow_on_fresh_project() {
    let flow = fresh_project().await;

    // A new bus is written next to the template's bus file.
    flow.ok(&["asset", "bus", "create", "sfx"]).await;
    let file = read_json(&flow.sources().join("pc.buses.json"));
    assert!(
        file["buses"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["name"] == "sfx")
    );
    assert!(!flow.project().join("pc.buses.json").exists());

    // Assets can use the template's buses and the new one.
    std::fs::write(flow.project().join("data").join("step.wav"), b"").unwrap();
    flow.ok(&[
        "asset", "sound", "create", "footstep", "--file", "step.wav", "--bus", "sfx",
    ])
    .await;
    flow.ok(&[
        "asset", "sound", "create", "x", "--file", "step.wav", "--bus", "master",
    ])
    .await;
    flow.ok(&["asset", "collection", "create", "steps", "--bus", "sfx"])
        .await;
    flow.ok(&[
        "asset",
        "switch",
        "create",
        "surface",
        "--states",
        "wood,stone",
    ])
    .await;
    flow.ok(&[
        "asset",
        "switch-container",
        "create",
        "surface_steps",
        "--bus",
        "sfx",
        "--switch-group",
        "surface",
    ])
    .await;

    // The template config uses its pipeline and bus file.
    // The template's own pipeline is `pc` and builds to `pc.ampipeline`, the
    // file its config names.
    assert!(flow.sources().join("pipelines/pc.json").exists());
    let listed = names(
        &flow.ok(&["asset", "pipeline", "list"]).await,
        "pipelines",
        "name",
    );
    assert_eq!(listed, vec!["pc".to_string()]);
    let (result, _) = flow.am(&["asset", "pipeline", "delete", "pc"]).await;
    assert_eq!(code_of(&result.unwrap_err()), codes::ERR_ASSET_IN_USE);
    let (result, _) = flow.am(&["asset", "bus-file", "delete", "pc"]).await;
    assert!(result.is_err(), "the bus file in use must not be deleted");

    // A second bus file is created in the sources dir.
    flow.ok(&["asset", "bus-file", "create", "extra"]).await;
    assert!(flow.sources().join("extra.buses.json").exists());

    // Everything validates.
    let out = flow.ok(&["project", "validate"]).await;
    let result = out.last_success().unwrap();
    assert_eq!(result["valid"], true, "validate: {result}");
    assert!(result["errors"].as_array().unwrap().is_empty());
    assert_eq!(result["summary"]["buses"], 2);
    assert_eq!(result["summary"]["engine_configs"], 1);
}

#[tokio::test]
async fn test_validate_reports_config_references_to_missing_files() {
    let flow = fresh_project().await;
    let path = flow.sources().join("pc.config.json");
    let mut config = read_json(&path);
    config["buses_file"] = Value::from("gone.buses.ambus");
    config["mixer"]["pipeline"] = Value::from("gone.ampipeline");
    std::fs::write(&path, serde_json::to_string_pretty(&config).unwrap()).unwrap();

    let (result, out) = flow.am(&["project", "validate"]).await;
    assert!(result.is_err(), "dangling buses_file/pipeline must fail");
    let reported = out.last_success().unwrap();
    let errors = reported["errors"].as_array().unwrap();
    let text = serde_json::to_string(errors).unwrap();
    assert!(text.contains("No pipeline named 'gone'"), "errors: {text}");
    assert!(text.contains("No bus file named 'gone'"), "errors: {text}");
}

#[tokio::test]
async fn test_build_compiles_the_files_in_the_sources_dir() {
    let flow = fresh_project().await;
    flow.ok(&["asset", "bus", "create", "sfx"]).await;
    let (result, _) = flow.am(&["project", "build"]).await;
    if let Err(e) = &result
        && matches!(
            as_cli_error(e).map(|c| c.code),
            Some(codes::ERR_SDK_NOT_FOUND)
        )
    {
        eprintln!("skipped build check: SDK is not available");
        return;
    }
    result.expect("am project build should succeed on a fresh project");
    let build = flow.project().join("build");
    assert!(build.join("pc.buses.ambus").exists(), "compiled buses file");
    assert!(build.join("pc.config.amconfig").exists(), "compiled config");
    assert!(
        build.join("pipelines/pc.ampipeline").exists(),
        "the template pipeline builds to the file its config names"
    );
}

const AUDIO: &[u8] = b"not really a sound, but not empty";

/// A fresh project whose `.amproject` names these directories, with one audio file.
async fn project_with_audio(data_dir: &str, build_dir: &str) -> (Flow, PathBuf) {
    let flow = fresh_project().await;
    edit_amproject(&flow.project(), "data_dir", data_dir);
    edit_amproject(&flow.project(), "build_dir", build_dir);
    let audio = flow.project().join(data_dir).join("steps/a.wav");
    std::fs::create_dir_all(audio.parent().unwrap()).unwrap();
    std::fs::write(&audio, AUDIO).unwrap();
    (flow, audio)
}

/// The engine opens every sound in the `data` folder of the build, whatever `data_dir` is.
#[tokio::test]
async fn test_build_puts_the_audio_in_the_data_folder_of_the_build() {
    for (data_dir, build_dir) in [
        ("data", "build"),
        ("audio/raw", "build"),
        ("../audio", "build"),
        // The layout of the sample project of the SDK.
        ("../assets/data", "../am_build"),
    ] {
        let (flow, audio) = project_with_audio(data_dir, build_dir).await;
        let output = flow.ok(&["project", "build"]).await;
        assert_eq!(output.last_success().unwrap()["data_files"], 1);
        let built = flow.project().join(build_dir).join("data/steps/a.wav");
        assert_eq!(std::fs::read(&audio).unwrap(), AUDIO, "{data_dir}: source");
        assert_eq!(std::fs::read(built).unwrap(), AUDIO, "{data_dir}: build");
    }
}

#[tokio::test]
async fn test_build_keeps_audio_that_is_already_in_the_build() {
    let (flow, audio) = project_with_audio("build/data", "build").await;
    let output = flow.ok(&["project", "build"]).await;
    assert_eq!(output.last_success().unwrap()["data_files"], 1);
    assert_eq!(std::fs::read(audio).unwrap(), AUDIO);
}

#[cfg(unix)]
#[tokio::test]
async fn test_build_keeps_audio_linked_from_the_build() {
    let (flow, audio) = project_with_audio("data", "build").await;
    let linked = flow.project().join("build/data/steps");
    std::fs::create_dir_all(linked.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(audio.parent().unwrap(), linked).unwrap();
    flow.ok(&["project", "build"]).await;
    assert_eq!(std::fs::read(audio).unwrap(), AUDIO);
}

/// Copying a folder into itself never ends.
#[tokio::test]
async fn test_build_refuses_a_build_inside_the_audio_folder() {
    for data_dir in ["", "."] {
        let (flow, audio) = project_with_audio(data_dir, "build").await;
        let (result, _) = flow.am(&["project", "build"]).await;
        assert_eq!(
            code_of(&result.unwrap_err()),
            codes::ERR_BUILD_UNSAFE_OUTPUT
        );
        assert!(!flow.project().join("build/data").exists());
        assert_eq!(std::fs::read(audio).unwrap(), AUDIO);
    }
}

#[tokio::test]
async fn test_clean_never_deletes_the_project_or_its_files() {
    let (flow, audio) = project_with_audio("data", "build").await;
    std::fs::create_dir_all(flow.sources().join("sounds/steps")).unwrap();
    for output in [
        ".",
        "..",
        "data",
        "sources",
        "sources/sounds",
        "sources/sounds/steps",
        "not_there/../sources",
    ] {
        let args = ["project", "build", "--clean", "--output", output];
        let (result, _) = flow.am(&args).await;
        assert_eq!(
            code_of(&result.expect_err(output)),
            codes::ERR_BUILD_UNSAFE_OUTPUT,
            "{output}"
        );
        assert!(flow.sources().join("pc.config.json").exists(), "{output}");
        assert_eq!(std::fs::read(&audio).unwrap(), AUDIO, "{output}");
    }
}

#[tokio::test]
async fn test_clean_still_empties_the_build_folder() {
    let (flow, audio) = project_with_audio("data", "build").await;
    let old = flow.project().join("build/sounds/old.amsound");
    std::fs::create_dir_all(old.parent().unwrap()).unwrap();
    std::fs::write(&old, "old").unwrap();
    flow.ok(&["project", "build", "--clean"]).await;
    assert!(!old.exists());
    assert_eq!(std::fs::read(audio).unwrap(), AUDIO);
}

/// A fresh project with a broken file of each sort, named `tests.broken`.
async fn project_with_broken_files() -> Flow {
    let flow = fresh_project().await;
    for file in [
        "sounds/tests.broken.json",
        "pipelines/deep/tests.broken.json",
        "tests.broken.buses.json",
        "tests.broken.config.json",
    ] {
        let path = flow.sources().join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, r#"{"id": 0}"#).unwrap();
    }
    flow
}

#[tokio::test]
async fn test_validate_and_build_skip_the_files_of_amignore() {
    let flow = project_with_broken_files().await;
    assert!(flow.am(&["project", "validate"]).await.0.is_err());
    assert!(flow.am(&["project", "build"]).await.0.is_err());

    let ignore = flow.project().join(".amignore");
    std::fs::write(ignore, "# Test files\n**/tests.*.json\n").unwrap();
    let output = flow.ok(&["project", "validate"]).await;
    let summary = &output.last_success().unwrap()["summary"];
    assert_eq!(summary["sounds"], 0);
    assert_eq!(summary["buses"], 1);
    assert_eq!(summary["engine_configs"], 1);

    flow.ok(&["project", "build"]).await;
    let build = flow.project().join("build");
    assert!(build.join("pipelines/pc.ampipeline").exists());
    for skipped in [
        "sounds/tests.broken.amsound",
        "pipelines/deep/tests.broken.ampipeline",
        "tests.broken.buses.ambus",
        "tests.broken.config.amconfig",
    ] {
        assert!(!build.join(skipped).exists(), "{skipped}");
    }
}

/// The build does not have the ignored asset, so the game would not find it.
#[tokio::test]
async fn test_validate_refuses_a_reference_to_an_ignored_file() {
    let flow = fresh_project().await;
    std::fs::write(flow.project().join("data/step.wav"), b"").unwrap();
    for args in [
        "asset sound create step --file step.wav --bus master",
        "asset event create walk --action play:step",
        "project validate",
    ] {
        let args: Vec<&str> = args.split(' ').collect();
        flow.ok(&args).await;
    }

    let ignore = flow.project().join(".amignore");
    std::fs::write(ignore, "sources/sounds/\n").unwrap();
    let (result, output) = flow.am(&["project", "validate"]).await;
    assert!(result.is_err());
    assert_eq!(
        names(&output, "errors", "file"),
        ["sources/events/walk.json"]
    );
    let (result, _) = flow.am(&["project", "build"]).await;
    assert!(result.is_err());
}

/// The plugins of a game register faders that this tool cannot see.
#[tokio::test]
async fn test_a_fader_of_a_plugin_is_a_warning_and_not_an_error() {
    let flow = fresh_project().await;
    std::fs::write(flow.project().join("data/step.wav"), b"step").unwrap();
    for args in [
        "asset sound create step --file step.wav --bus master --fader Bounce",
        "asset sound create calm --file step.wav --bus master --fader exponential",
        "asset collection create steps --bus master --fader Bounce",
        "asset bus create sfx --fader Bounce --duck master:0.5:1:1:Bounce",
        "asset rtpc create speed --min-value 0 --max-value 1 --default-value 0 --fade-settings-enabled true --fade-attack-fader Bounce",
    ] {
        let args: Vec<&str> = args.split(' ').collect();
        flow.ok(&args).await;
    }
    let fader = |file: &str| read_json(&flow.sources().join(file))["fader"].clone();
    assert_eq!(fader("sounds/step.json"), "Bounce");
    assert_eq!(fader("sounds/calm.json"), "Exponential");

    let output = flow.ok(&["project", "validate"]).await;
    let mut warned: Vec<String> = output.last_success().unwrap()["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|w| w.as_str()?.split_once(": 'Bounce' is not a fader"))
        .map(|(file, _)| file.to_string())
        .collect();
    warned.sort();
    assert_eq!(
        warned,
        [
            "sources/collections/steps.json",
            "sources/pc.buses.json",
            "sources/rtpc/speed.json",
            "sources/sounds/step.json",
        ]
    );
    flow.ok(&["project", "build"]).await;
    let built = flow.project().join("build/sounds/step.amsound");
    assert!(built.exists());
}

/// A project of the default template, turned into a template named `studio`.
async fn flow_with_custom_template() -> (Flow, PathBuf) {
    let flow = fresh_project().await;
    let template = flow.workspace.path().join("studio_template");
    std::fs::rename(flow.project(), &template).unwrap();
    // The bus and engine config files can be at the root of a template, or in its sources.
    std::fs::rename(
        template.join("sources/pc.buses.json"),
        template.join("pc.buses.json"),
    )
    .unwrap();
    std::fs::create_dir_all(template.join("data/ui")).unwrap();
    std::fs::write(template.join("data/ui/click.wav"), b"audio").unwrap();
    std::fs::write(template.join("template.json"), r#"{"name": "studio"}"#).unwrap();
    std::fs::create_dir_all(template.join(".git")).unwrap();
    std::fs::write(template.join(".git/HEAD"), b"ref").unwrap();
    std::fs::write(template.join("build/old.amsound"), b"stale").unwrap();
    edit_amproject(&template, "studio_key", "kept");

    let (result, _) = flow.register_template(&template).await;
    result.unwrap();
    (flow, template)
}

fn edit_amproject(project: &Path, key: &str, value: &str) {
    let path = project.join(".amproject");
    let mut config = read_json(&path);
    config[key] = value.into();
    std::fs::write(path, config.to_string()).unwrap();
}

fn set_readonly(path: &Path, readonly: bool) {
    let mut permissions = std::fs::metadata(path).unwrap().permissions();
    permissions.set_readonly(readonly);
    std::fs::set_permissions(path, permissions).unwrap();
}

/// Answers yes to "forget that project" and to "overwrite the directory".
fn accept() -> ScriptedInput {
    ScriptedInput::new(&[], &[]).with_confirms(&[true, true])
}

const INIT_FROM_STUDIO: [&str; 5] = ["project", "init", "My-Game", "--template", "studio"];

impl Flow {
    async fn register_template(&self, path: &Path) -> (anyhow::Result<()>, CaptureOutput) {
        let args = ["template", "register", path.to_str().unwrap()];
        self.am_in(self.workspace.path(), &args).await
    }

    fn is_registered(&self, name: &str) -> bool {
        db_get_project_by_name(name, Some(self.db.database()))
            .unwrap()
            .is_some()
    }

    /// Creates `my_game` from the template, with a file of the user in it.
    async fn my_game_with_work(&self) -> PathBuf {
        self.am_in(self.workspace.path(), &INIT_FROM_STUDIO)
            .await
            .0
            .unwrap();
        let work = self.workspace.path().join("my_game/work.txt");
        std::fs::write(&work, b"work").unwrap();
        work
    }

    /// The temporary directories of `init`, which must never be left behind.
    fn leftovers(&self) -> Vec<String> {
        std::fs::read_dir(self.workspace.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .filter(|name| name.starts_with('.'))
            .collect()
    }
}

#[tokio::test]
async fn test_init_from_a_custom_template_creates_a_working_project() {
    let (flow, template) = flow_with_custom_template().await;
    let pipeline = Path::new("sources/pipelines/pc.json");
    set_readonly(&template.join(pipeline), true);
    let (result, _) = flow.am_in(flow.workspace.path(), &INIT_FROM_STUDIO).await;
    set_readonly(&template.join(pipeline), false);
    result.unwrap();

    let project = flow.workspace.path().join("my_game");
    assert_eq!(
        std::fs::read(project.join("data/ui/click.wav")).unwrap(),
        b"audio"
    );
    let copied = std::fs::metadata(project.join(pipeline)).unwrap();
    assert!(!copied.permissions().readonly());
    for skipped in ["template.json", ".git", "build/old.amsound"] {
        assert!(!project.join(skipped).exists(), "{skipped}");
    }

    let config = read_json(&project.join(".amproject"));
    assert_eq!(config["name"], "my_game");
    assert_eq!(config["studio_key"], "kept");
    assert_eq!(read_json(&template.join(".amproject"))["name"], "game");
    assert!(flow.is_registered("my_game"));
    assert_eq!(flow.leftovers(), Vec::<String>::new());

    for args in [
        &["asset", "bus", "create", "sfx"][..],
        &["project", "validate"],
        &["project", "build"],
    ] {
        let (result, _) = flow.am_in(&project, args).await;
        result.unwrap_or_else(|e| panic!("{args:?}: {e:#}"));
    }
    for compiled in [
        "pc.config.amconfig",
        "pc.buses.ambus",
        "pipelines/pc.ampipeline",
    ] {
        assert!(project.join("build").join(compiled).exists(), "{compiled}");
    }
}

#[tokio::test]
async fn test_build_prefers_the_config_files_of_the_sources() {
    let flow = fresh_project().await;
    let root_file = flow.project().join("pc.buses.json");
    std::fs::write(&root_file, "not json").unwrap();
    compiler_build(&flow).await;
    assert!(flow.project().join("build/pc.buses.ambus").exists());
}

/// Builds without the validation step, which refuses the broken file on its own.
async fn compiler_build(flow: &Flow) {
    let sdk = am::config::sdk::discover_sdk().expect("AM_SDK_PATH must point at an SDK");
    let project = flow.project();
    let (sources, build) = (flow.sources(), project.join("build"));
    let output = CaptureOutput::json();
    am::compiler::compile_project(&project, &sources, &build, &sdk, true, &output).unwrap();
}

#[tokio::test]
async fn test_any_project_can_be_a_template() {
    let flow = fresh_project().await;
    std::fs::write(
        flow.project().join("template.json"),
        r#"{"name": "studio"}"#,
    )
    .unwrap();
    let (result, _) = flow.register_template(&flow.project()).await;
    result.unwrap();
    let (result, _) = flow.am_in(flow.workspace.path(), &INIT_FROM_STUDIO).await;
    result.unwrap();
    assert!(flow.is_registered("my_game"));
}

#[tokio::test]
async fn test_a_template_with_a_bad_amproject_is_refused() {
    let (flow, template) = flow_with_custom_template().await;
    let valid = std::fs::read(template.join(".amproject")).unwrap();
    let absolute = flow.workspace.path().to_string_lossy().to_string();
    for (key, value) in [
        ("data_dir", "../outside"),
        ("sources_dir", absolute.as_str()),
        ("build_dir", ""),
        ("build_dir", "."),
        ("build_dir", "sources"),
        ("sources_dir", "./build/sources"),
        ("data_dir", "build/data"),
    ] {
        edit_amproject(&template, key, value);
        let error = flow.register_template(&template).await.0.unwrap_err();
        let code = code_of(&error);
        assert_eq!(
            code,
            codes::ERR_INVALID_TEMPLATE_STRUCTURE,
            "{key}: {value}"
        );
        std::fs::write(template.join(".amproject"), &valid).unwrap();
    }

    std::fs::write(
        template.join(".amproject"),
        r#"{"name": "t", "version": 1}"#,
    )
    .unwrap();
    let error = flow.register_template(&template).await.0.unwrap_err();
    assert!(
        error.to_string().contains("default_configuration"),
        "{error}"
    );
}

#[tokio::test]
async fn test_init_does_not_register_a_custom_template_project_when_told_not_to() {
    let (flow, _) = flow_with_custom_template().await;
    let mut args = INIT_FROM_STUDIO.to_vec();
    args.push("--no-register");
    flow.am_in(flow.workspace.path(), &args).await.0.unwrap();
    assert!(!flow.is_registered("my_game"));
}

#[tokio::test]
async fn test_init_replaces_an_existing_project_when_accepted() {
    let (flow, _) = flow_with_custom_template().await;
    let work = flow.my_game_with_work().await;
    let input = accept();
    let (result, _) = flow
        .am_with(flow.workspace.path(), &INIT_FROM_STUDIO, &input)
        .await;
    result.unwrap();
    input.assert_all_consumed();
    assert!(!work.exists());
    assert!(flow.is_registered("my_game"));
    assert_eq!(flow.leftovers(), Vec::<String>::new());
}

#[tokio::test]
async fn test_init_refused_at_the_second_question_changes_nothing() {
    let (flow, _) = flow_with_custom_template().await;
    let work = flow.my_game_with_work().await;
    let input = ScriptedInput::new(&[], &[]).with_confirms(&[true, false]);
    let (result, _) = flow
        .am_with(flow.workspace.path(), &INIT_FROM_STUDIO, &input)
        .await;
    assert!(result.is_err());
    assert!(work.exists());
    assert!(flow.is_registered("my_game"));
}

#[tokio::test]
async fn test_init_from_an_unusable_template_keeps_the_existing_project() {
    let (flow, template) = flow_with_custom_template().await;
    let workspace = flow.workspace.path();
    let work = flow.my_game_with_work().await;
    let check = async |step: &str| {
        let (result, _) = flow.am_with(workspace, &INIT_FROM_STUDIO, &accept()).await;
        assert!(result.is_err(), "{step}");
        assert!(work.exists(), "{step}");
        assert!(flow.is_registered("my_game"), "{step}");
        assert_eq!(flow.leftovers(), Vec::<String>::new(), "{step}");
    };

    let unreadable = make_unreadable(&template.join("sources/unreadable.json"));
    check("a file that cannot be copied").await;
    drop(unreadable);

    std::fs::write(template.join(".amproject"), r#"{"name": "studio"}"#).unwrap();
    check("an incomplete .amproject").await;
    std::fs::rename(&template, workspace.join("moved")).unwrap();
    check("a template that is gone").await;
}

#[tokio::test]
async fn test_init_puts_the_project_back_when_it_cannot_register() {
    let (flow, _) = flow_with_custom_template().await;
    let work = flow.my_game_with_work().await;
    let workspace = flow.workspace.path();
    let run_sql = |sql: &str| {
        flow.db
            .database()
            .prepare(sql)
            .unwrap()
            .execute([])
            .unwrap();
    };

    run_sql(
        "CREATE TRIGGER refuse BEFORE INSERT ON projects BEGIN SELECT RAISE(ABORT, 'refused'); END",
    );
    let (result, _) = flow.am_with(workspace, &INIT_FROM_STUDIO, &accept()).await;
    assert!(result.is_err());
    assert!(work.exists());
    assert!(flow.is_registered("my_game"));
    assert_eq!(flow.leftovers(), Vec::<String>::new());

    let other = ["project", "init", "other", "--template", "studio"];
    let (result, _) = flow.am_with(workspace, &other, &accept()).await;
    assert!(result.is_err());
    assert!(!workspace.join("other").exists());

    run_sql("ALTER TABLE projects RENAME TO unavailable");
    let (result, _) = flow.am_with(workspace, &INIT_FROM_STUDIO, &accept()).await;
    assert!(result.is_err());
    assert!(work.exists());
}

#[tokio::test]
async fn test_init_never_uses_what_an_interrupted_run_left() {
    let (flow, _) = flow_with_custom_template().await;
    let work = flow.my_game_with_work().await;
    let workspace = flow.workspace.path();
    for role in ["new", "old"] {
        let left = workspace.join(format!(".my_game.{role}-{}", std::process::id()));
        std::fs::create_dir_all(&left).unwrap();
        std::fs::write(left.join("ghost.json"), "{}").unwrap();
    }
    let (result, _) = flow.am_with(workspace, &INIT_FROM_STUDIO, &accept()).await;
    result.unwrap();
    assert!(!work.exists());
    assert!(!workspace.join("my_game/ghost.json").exists());
    assert_eq!(flow.leftovers().len(), 2);
}

#[tokio::test]
async fn test_init_copies_a_link_to_the_existing_project_once() {
    let (flow, template) = flow_with_custom_template().await;
    flow.my_game_with_work().await;
    let workspace = flow.workspace.path();
    link_directory(&workspace.join("my_game"), &template.join("data/previous"));
    let (result, _) = flow.am_with(workspace, &INIT_FROM_STUDIO, &accept()).await;
    result.unwrap();

    let previous = workspace.join("my_game/data/previous");
    assert_eq!(std::fs::read(previous.join("work.txt")).unwrap(), b"work");
    assert!(!previous.join("data/previous").exists());
}

#[tokio::test]
async fn test_init_refuses_a_project_path_that_links_into_the_template() {
    let (flow, template) = flow_with_custom_template().await;
    let workspace = flow.workspace.path();
    link_directory(&template.join("data"), &workspace.join("my_game"));
    let (result, _) = flow.am_with(workspace, &INIT_FROM_STUDIO, &accept()).await;
    assert_eq!(code_of(&result.unwrap_err()), codes::ERR_VALIDATION_FIELD);
    assert!(template.join("data/ui/click.wav").exists());
}

/// A junction, which needs no special rights.
#[cfg(windows)]
fn link_directory(target: &Path, link: &Path) {
    let status = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        // It takes a '/' for the start of an option.
        .args([link, target].map(|path| path.components().collect::<PathBuf>()))
        .stdout(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());
}

#[cfg(unix)]
fn link_directory(target: &Path, link: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
}

/// A file that another program has locked.
#[cfg(windows)]
fn make_unreadable(path: &Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::File::options()
        .write(true)
        .create(true)
        .truncate(true)
        .share_mode(0)
        .open(path)
        .unwrap()
}

/// A link to a file that does not exist.
#[cfg(unix)]
fn make_unreadable(path: &Path) {
    std::os::unix::fs::symlink("missing", path).unwrap();
}

#[tokio::test]
async fn test_init_refuses_to_mix_the_project_with_its_template() {
    let (flow, template) = flow_with_custom_template().await;
    let workspace = flow.workspace.path();

    let (result, _) = flow.am_with(&template, &INIT_FROM_STUDIO, &accept()).await;
    assert_eq!(code_of(&result.unwrap_err()), codes::ERR_VALIDATION_FIELD);
    assert!(!template.join("my_game").exists());

    let same = ["project", "init", "studio_template", "--template", "studio"];
    let (result, _) = flow.am_with(workspace, &same, &accept()).await;
    assert_eq!(code_of(&result.unwrap_err()), codes::ERR_VALIDATION_FIELD);

    // The template inside the project to replace.
    let nested = workspace.join("my_game/studio_template");
    std::fs::create_dir_all(workspace.join("my_game")).unwrap();
    std::fs::rename(&template, &nested).unwrap();
    let mut args = vec!["template", "register", "--force"];
    args.push(nested.to_str().unwrap());
    flow.am_in(workspace, &args).await.0.unwrap();
    let (result, _) = flow.am_with(workspace, &INIT_FROM_STUDIO, &accept()).await;
    assert_eq!(code_of(&result.unwrap_err()), codes::ERR_VALIDATION_FIELD);
    assert!(nested.join("data/ui/click.wav").exists());
}

#[tokio::test]
async fn test_init_refuses_a_name_that_is_a_path() {
    let flow = fresh_project().await;
    for name in ["..", "a/b"] {
        let args = ["project", "init", name, "--template", "default"];
        let (result, _) = flow.am_with(&flow.sources(), &args, &accept()).await;
        assert_eq!(code_of(&result.unwrap_err()), codes::ERR_VALIDATION_FIELD);
    }
    assert!(flow.project().join(".amproject").exists());
}

impl Flow {
    /// Registers the project as an older `am` did: with the path as it was typed.
    fn register_as_typed(&self, path: &str) {
        let config = am::common::utils::read_amproject_file(&self.project()).unwrap();
        let db = Some(self.db.database());
        db_create_project(&config.to_project(path), db.clone()).unwrap();
        let project = db_get_project_by_name("game", db.clone()).unwrap().unwrap();
        db_set_project_favorite(project.id.unwrap(), true, db).unwrap();
    }

    fn registered_path(&self) -> String {
        let project = db_get_project_by_name("game", Some(self.db.database())).unwrap();
        project.expect("a registered project").path
    }

    /// Checks that `folder` is registered with its full path, without `.` or `..`.
    fn assert_registered_in(&self, folder: &Path, case: &str) {
        let stored = self.registered_path();
        let path = Path::new(&stored);
        assert!(path.is_absolute(), "{case}: {stored}");
        assert!(
            !stored
                .split(['/', '\\'])
                .any(|part| [".", ".."].contains(&part)),
            "{case}: {stored}"
        );
        assert_eq!(
            path.canonicalize().unwrap(),
            folder.canonicalize().unwrap(),
            "{case}"
        );
    }
}

/// Amplitude Studio and the other folders cannot use a path that is relative to this one.
#[tokio::test]
async fn test_register_stores_the_full_path() {
    let flow = fresh_project().await;
    let (project, workspace) = (flow.project(), flow.workspace.path());
    let dotted = workspace.join("game/../game/.");
    for (dir, path) in [
        (project.as_path(), Some(".")),
        (&project, Some("./")),
        (&project, Some("../game")),
        (&project, Some("sources/..")),
        (&project, None),
        (workspace, Some("game")),
        (workspace, Some("./game/")),
        (workspace, dotted.to_str()),
    ] {
        let case = format!("{path:?} from {}", dir.display());
        let args: Vec<&str> = ["project", "register"].into_iter().chain(path).collect();
        flow.am_in(dir, &args).await.0.unwrap();
        flow.assert_registered_in(&project, &case);

        // Found by name from any folder, and by folder.
        let (result, _) = flow.am_in(workspace, &["project", "info", "game"]).await;
        result.unwrap_or_else(|e| panic!("{case}: {e:#}"));
        flow.ok(&["project", "unregister", "game"]).await;
    }

    flow.ok(&["project", "register", "."]).await;
    let info = flow.ok(&["project", "info"]).await;
    assert_eq!(info.last_success().unwrap()["registered"], true);
}

/// For the system, the `..` after a link is the parent of the target of the link.
#[cfg(unix)]
#[tokio::test]
async fn test_register_follows_the_links_before_a_parent_folder() {
    let flow = fresh_project().await;
    let elsewhere = flow.workspace.path().join("elsewhere");
    std::fs::create_dir_all(elsewhere.join("deep")).unwrap();
    std::fs::rename(flow.project(), elsewhere.join("game")).unwrap();
    std::fs::create_dir_all(flow.project()).unwrap();
    let link = flow.workspace.path().join("link");
    link_directory(&elsewhere.join("deep"), &link);

    let args = ["project", "register", "link/../game"];
    flow.am_in(flow.workspace.path(), &args).await.0.unwrap();
    flow.assert_registered_in(&elsewhere.join("game"), "link/../game");
}

#[tokio::test]
async fn test_register_again_repairs_a_relative_path() {
    let flow = fresh_project().await;
    let (project, workspace) = (flow.project(), flow.workspace.path());
    let full = project.to_str().unwrap();
    for stored in [".", "game", "../game", "a/folder/of/another/day"] {
        for (dir, path) in [
            (project.as_path(), None),
            (&project, Some(".")),
            (workspace, Some("game")),
            (workspace, Some(full)),
        ] {
            let case = format!("{stored} with {path:?} from {}", dir.display());
            flow.register_as_typed(stored);

            // The other commands do not guess.
            flow.ok(&["project", "info"]).await;
            assert_eq!(flow.registered_path(), stored, "{case}");

            let args: Vec<&str> = ["project", "register"].into_iter().chain(path).collect();
            let (result, _) = flow.am_in(dir, &args).await;
            result.unwrap_or_else(|e| panic!("{case}: {e:#}"));
            flow.assert_registered_in(&project, &case);

            let list = flow.ok(&["project", "list"]).await;
            let projects = list.last_table().unwrap().1;
            assert_eq!(projects.as_array().unwrap().len(), 1, "{case}");
            assert_eq!(projects[0]["favorite"], true, "{case}");
            flow.ok(&["project", "unregister", "game"]).await;
        }
    }
}

#[tokio::test]
async fn test_info_can_register_a_project_that_has_a_relative_path() {
    let flow = fresh_project().await;
    flow.register_as_typed(".");
    let input = ScriptedInput::new(&[], &[]).with_confirms(&[true]);
    let output = CaptureOutput::interactive();
    flow.am_to(&flow.project(), &["project", "info"], &input, &output)
        .await
        .unwrap();
    input.assert_all_consumed();
    flow.assert_registered_in(&flow.project(), "info");
}

/// The relative path leads to a project from here, and it is not the one to register.
#[tokio::test]
async fn test_register_asks_before_it_forgets_another_project_with_a_relative_path() {
    let flow = fresh_project().await;
    let workspace = flow.workspace.path();
    let other = workspace.join("other");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::copy(flow.project().join(".amproject"), other.join(".amproject")).unwrap();
    flow.register_as_typed("other");

    let args = ["project", "register", "game"];
    let no = ScriptedInput::new(&[], &[]).with_confirms(&[false]);
    let (result, _) = flow.am_with(workspace, &args, &no).await;
    assert_eq!(
        code_of(&result.unwrap_err()),
        codes::ERR_PROJECT_ALREADY_EXISTS
    );
    assert_eq!(flow.registered_path(), "other");

    let yes = ScriptedInput::new(&[], &[]).with_confirms(&[true]);
    flow.am_with(workspace, &args, &yes).await.0.unwrap();
    flow.assert_registered_in(&flow.project(), "accepted");
}

/// It would delete a folder of the current one, whatever it is.
#[tokio::test]
async fn test_unregister_does_not_delete_the_files_of_a_relative_path() {
    let flow = fresh_project().await;
    flow.register_as_typed(".");
    let unrelated = flow.workspace.path().join("unrelated");
    std::fs::create_dir_all(&unrelated).unwrap();
    std::fs::write(unrelated.join("work.txt"), b"work").unwrap();

    let args = ["project", "unregister", "game", "--delete-files"];
    let (result, _) = flow.am_in(&unrelated, &args).await;
    assert_eq!(code_of(&result.unwrap_err()), codes::ERR_VALIDATION_FIELD);
    assert!(unrelated.join("work.txt").exists());
    assert_eq!(flow.registered_path(), ".");

    flow.ok(&["project", "register"]).await;
    flow.am_in(&unrelated, &args).await.0.unwrap();
    assert!(!flow.project().exists());
    assert!(unrelated.join("work.txt").exists());
}

/// The folder of every type of asset.
const TYPE_DIRS: [&str; 10] = [
    "sounds",
    "collections",
    "effects",
    "switches",
    "switch_containers",
    "events",
    "soundbanks",
    "attenuators",
    "rtpc",
    "pipelines",
];

/// The `(file, error)` pairs of a report, sorted.
fn problems(output: &CaptureOutput, key: &str) -> Vec<(String, String)> {
    let mut problems: Vec<_> = names(output, key, "file")
        .into_iter()
        .zip(names(output, key, "error"))
        .collect();
    problems.sort();
    problems
}

impl Flow {
    fn write_source(&self, file: &str, content: &str) {
        let path = self.sources().join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    /// Moves a source file to a folder below the one of its type.
    fn move_source(&self, from: &str, to: &str) {
        let content = std::fs::read_to_string(self.sources().join(from)).unwrap();
        self.write_source(to, &content);
        std::fs::remove_file(self.sources().join(from)).unwrap();
    }

    /// What `validate` and `build` both find wrong. They must agree.
    async fn problems_of_validate_and_build(&self, case: &str) -> Vec<(String, String)> {
        let (validated, output) = self.am(&["project", "validate"]).await;
        let found = problems(&output, "errors");
        let (built, output) = self.am(&["project", "build"]).await;
        assert_eq!(validated.is_ok(), built.is_ok(), "{case}");
        assert_eq!(found, problems(&output, "validation_errors"), "{case}");
        found
    }

    /// A sound `step`, an event `walk` that plays it, and a sound `calm`, each in its own folder.
    async fn with_assets_in_subfolders() -> Self {
        let flow = fresh_project().await;
        std::fs::write(flow.project().join("data/step.wav"), b"step").unwrap();
        for args in [
            "asset sound create step --file step.wav --bus master",
            "asset sound create calm --file step.wav --bus master",
            "asset event create walk --action play:step",
        ] {
            let args: Vec<&str> = args.split(' ').collect();
            flow.ok(&args).await;
        }
        flow.move_source("sounds/step.json", "sounds/feet/grass/step.json");
        flow.move_source("events/walk.json", "events/hero/walk.json");
        flow
    }
}

#[tokio::test]
async fn test_validate_finds_the_same_problems_as_build_in_subfolders() {
    let flow = fresh_project().await;
    for dir in TYPE_DIRS {
        flow.write_source(&format!("{dir}/deep/er/broken.json"), r#"{"id": 0}"#);
        flow.write_source(&format!("{dir}/deep/ignored.json"), "not json");
        flow.write_source(&format!("{dir}/deep/notes.txt"), "not an asset");
    }
    std::fs::write(flow.project().join(".amignore"), "ignored.json\n").unwrap();

    let found = flow.problems_of_validate_and_build("broken files").await;
    for dir in TYPE_DIRS {
        let file = format!("sources/{dir}/deep/er/broken.json");
        assert!(found.iter().any(|(f, _)| *f == file), "{file}: {found:?}");
    }
    assert!(!found.iter().any(|(f, _)| f.contains("ignored")));
}

#[tokio::test]
async fn test_validate_counts_the_assets_in_subfolders() {
    let flow = Flow::with_assets_in_subfolders().await;
    let output = flow.ok(&["project", "validate"]).await;
    let report = output.last_success().unwrap();
    assert_eq!(report["summary"]["sounds"], 2);
    assert_eq!(report["summary"]["events"], 1);
    // With the pipeline, the bus file and the engine config of the template.
    assert_eq!(report["total_validated"], 6);

    let output = flow.ok(&["project", "build"]).await;
    let built = &output.last_success().unwrap()["assets"];
    assert_eq!(built["sounds"], 2);
    assert_eq!(built["events"], 1);
}

#[tokio::test]
async fn test_the_options_of_validate_follow_the_subfolders() {
    let flow = Flow::with_assets_in_subfolders().await;
    flow.write_source("sounds/feet/broken.json", r#"{"id": 0}"#);

    let (result, output) = flow.am(&["project", "validate", "--sounds-only"]).await;
    assert!(result.is_err());
    assert_eq!(
        names(&output, "errors", "file"),
        ["sources/sounds/feet/broken.json"]
    );
    assert_eq!(output.last_success().unwrap()["total_validated"], 3);

    let output = flow.ok(&["project", "validate", "--events-only"]).await;
    assert_eq!(output.last_success().unwrap()["total_validated"], 1);
}

#[tokio::test]
async fn test_validate_and_build_agree_on_references_between_folders() {
    let flow = Flow::with_assets_in_subfolders().await;
    let found = flow.problems_of_validate_and_build("valid").await;
    assert_eq!(found, []);

    // The same id and name in two folders.
    let step = std::fs::read_to_string(flow.sources().join("sounds/feet/grass/step.json"));
    flow.write_source("sounds/feet/stone/step.json", &step.unwrap());
    flow.problems_of_validate_and_build("duplicates").await;

    for file in ["feet/grass/step.json", "feet/stone/step.json"] {
        std::fs::remove_file(flow.sources().join("sounds").join(file)).unwrap();
    }
    let found = flow.problems_of_validate_and_build("dangling").await;
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "sources/events/hero/walk.json");
}

/// Amplitude Studio finds the file of an error with this path.
#[tokio::test]
async fn test_validate_names_the_files_from_the_root_of_the_project() {
    for (sources_dir, prefix) in [
        ("sources", "sources/"),
        ("", ""),
        (".", ""),
        ("audio/src", "audio/src/"),
        ("./audio/../src/", "src/"),
        ("sources/audio", "sources/audio/"),
        ("../shared", "../shared/"),
    ] {
        let flow = fresh_project().await;
        edit_amproject(&flow.project(), "sources_dir", sources_dir);
        std::fs::create_dir_all(flow.project().join("audio")).unwrap();
        let sources = flow.project().join(sources_dir);
        for (file, content) in [
            ("sounds/broken.json", "{}"),
            ("sounds/feet/broken.json", "{}"),
            ("pc.buses.json", "{}"),
            ("rtpc/plugin.json", r#"{"fader": "Bounce"}"#),
        ] {
            let path = sources.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        }

        let (result, output) = flow.am(&["project", "validate"]).await;
        assert!(result.is_err(), "{sources_dir}");
        let mut files = names(&output, "errors", "file");
        files.sort();
        files.dedup();
        let expected = [
            "pc.buses.json",
            "rtpc/plugin.json",
            "sounds/broken.json",
            "sounds/feet/broken.json",
        ]
        .map(|file| format!("{prefix}{file}"));
        assert_eq!(files, expected, "{sources_dir}");

        let report = output.last_success().unwrap();
        let warning = report["warnings"][0].as_str().unwrap();
        let start = format!("{prefix}rtpc/plugin.json: ");
        assert!(warning.starts_with(&start), "{sources_dir}: {warning}");

        // The build says it with the same names.
        let (_, output) = flow.am(&["project", "build"]).await;
        let mut files = names(&output, "validation_errors", "file");
        files.sort();
        files.dedup();
        assert_eq!(files, expected[1..], "{sources_dir}");
    }
}
