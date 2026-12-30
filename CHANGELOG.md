# Changelog

All notable changes to the Amplitude Audio CLI are recorded here, newest version first.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Every change is listed under the
version that ships it. Each version uses the sections it needs among `Added`, `Changed`, `Deprecated`, `Removed`,
`Fixed` and `Security`, followed by `Requirements` and `Known issues`.

## 0.2.0

### Added

- `am project build` writes the version of the asset format in every compiled asset. The SDK refuses the assets without
  it since 1.0.0. The version is the one of the installed SDK. A `header` in a JSON source is ignored.
- `--tags` sets the tags of sounds, collections and switch containers. `--tags none` removes them.
  In a terminal, `am` also asks for them.
- `--streaming-buffer-ms`, `--streaming-prefill-ms` and `--streaming-synchronous` configure the streaming of sounds in
  the engine configs.
- `position=MS` sets the position of the `seek` actions of events, for example `--action seek:music,position=1500`.
  In a terminal, `am` also asks for it. The SDK refuses a seek without a position.
- `.amignore`, at the root of a project, lists the files of its asset folders that are not part of it, in the format of a
  `.gitignore`. `am project validate` and `am project build` skip them, as Amplitude Studio does.
- The faders of plugins: `am` accepts any fader name, and warns when the SDK does not have one with that name. Before, it
  refused them. In a terminal, choose "Other (plugin fader)" to type a name.
- The `Exponential` fader of the SDK is in the choices.

### Changed

- `am project build` compiles again the assets of another version of the format, even when their sources did not change.
- The duration of the `wait` actions of events is in their `parameters`, not in their `targets`, as the SDK expects since
  1.0.0. `--action wait:500` still works. In the JSON sources, replace `"targets": [500]` with `"parameters": [500]`:
  `am` refuses the events which still have the old form.
- `am project build` refuses a collection when `sounds_type` does not have one valid type for each entry of `sounds`.
- `am project build` always copies the audio to the `data` folder of the build, where the SDK looks for it, and no longer
  to a folder with the name of `data_dir`.
- `am project build` refuses a build folder inside `data_dir`, and `--clean` refuses to empty a folder that holds the
  project, its sources or its audio.

### Fixed

- `am project build` could empty the audio files of a project. It happened when `data_dir` was outside the project, as in
  the sample project of the SDK: the build copied each audio file onto itself.
- `am project build --clean` deleted the project when the build folder was the folder of the project.
- `am project validate` refused an attenuation without coefficients for its air absorption, even with the air absorption
  disabled.
- The weights of the sounds of a random collection were lost when compiling, so all its sounds had the same chance to
  play. Compile your collections again with `am project build --clean`.
- An interrupted `am project build` could leave an incomplete asset, which the next build took for an up-to-date one.
- `am project init` failed with the templates you registered.
- `am project init` deleted the existing project before creating the new one. It now replaces it only once the new one is
  complete, so a failure or a "no" to a question changes nothing.
- `am project build` ignored the bus and engine config files at the root of a project, where templates can have them. It
  now compiles every `*.buses.json` and `*.config.json` file it finds there, as `am project validate` already checked.
- `am template register` refused templates with these files in their sources directory, and accepted templates whose
  `.amproject` file is incomplete or has directories outside the template.
- `am project register .` stored the path as it was typed, so the project could only be found from the same folder, and
  not at all by Amplitude Studio. `am` now stores the full path. Run `am project register` again in the folder of a
  project to correct a path that is already stored.
- `am project unregister --delete-files` deleted files of the current folder when the project had such a path. It now
  refuses.
- `am project validate` only checked the files at the top of each asset folder, so a valid project could fail to build.
  It now checks and counts the files of all the subfolders, as `am project build` does. The options such as
  `--sounds-only` do too.
- The paths in the output of `am project validate` started with `sources/` even when `sources_dir` is another folder. They
  are now the real paths from the root of the project.

### Requirements

- Building `am` from source needs an SDK whose sounds have tags, whose engine config has a `streaming` section, and
  whose event actions have `parameters`.

## 0.1.0 - 2026-10-19

First release of `am`, the command-line tool for projects built with the Amplitude Audio SDK.

### Added

#### Projects

- `am project init` creates a project from a template, with a bus file, an engine config and a pipeline.
- `am project register`, `unregister`, `list`, `favorite` and `info` manage the known projects.
- `am project validate` checks all the assets, the bus files and the engine configs, or one type of asset. The minimum
  of an RTPC must be lower than its maximum, and its default value must be between them.
- `am project build` compiles the assets that changed, and copies the audio files. Effects are compiled to `.amfx`.
- `am template` registers your own project templates.

#### Assets

- `am asset` creates, lists, updates and deletes sounds, collections, effects, switches, switch containers, events,
  sound banks, attenuations, RTPCs, pipelines, buses, bus files and engine configs.
- Assets refer to each other by name or by ID. A reference to an asset that does not exist is an error.
- `delete` refuses an asset that is still used, and names what uses it. `--force` does not change that.
- `update` keeps the keys it does not know, and the IDs of the switch states.
- Files that the SDK cannot load, such as a bus without a fader, are refused with the way to repair them.

#### Terminal, scripts and CI

- In a terminal, `am` asks for the values you leave out.
- `--non-interactive` never asks, and `--json` prints results and errors for other programs. In both, a missing value is
  an error that names its option.
- `am completions` prints completion scripts for bash, elvish, fish, PowerShell and zsh.
- `am sdk check` tells whether the SDK is found.
