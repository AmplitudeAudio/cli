# Amplitude Audio CLI

`am` is the command-line tool for projects built with the [Amplitude Audio SDK](https://github.com/AmplitudeAudio/sdk).
It creates projects, manages their assets, checks them, and compiles them to the files the engine loads.

- [Install](#install)
- [Get started](#get-started)
- [Commands](#commands)
- [Work with assets](#work-with-assets)
- [Use it in scripts and CI](#use-it-in-scripts-and-ci)
- [Build from source](#build-from-source)
- [Changelog](CHANGELOG.md)

## Install

Download the archive of your platform from the [releases page](https://github.com/AmplitudeAudio/cli/releases):

| Platform | Archive |
|----------|---------|
| Windows x86_64 | `x86_64-pc-windows-msvc` |
| Linux x86_64 | `x86_64-unknown-linux-gnu` |
| Linux aarch64 | `aarch64-unknown-linux-gnu` |
| macOS Intel | `x86_64-apple-darwin` |
| macOS Apple Silicon | `aarch64-apple-darwin` |

Extract it, then add the folder with `am` (`am.exe` on Windows) to your `PATH`. The `completions/` folder has the
completion scripts for bash, zsh, fish and PowerShell; `am completions <shell>` prints them too.

Each archive has a `.sha256` file next to it, and a build provenance attestation that you can check with
`gh attestation verify <archive> --repo AmplitudeAudio/cli`.

### The SDK

`am` reads the asset schemas of the Amplitude Audio SDK, so the SDK must be installed. Set `AM_SDK_PATH` to its folder,
the one with `schemas/` in it, and check the result:

```bash
am sdk check
```

If you cloned the SDK from GitHub, compile its schemas first, as in [Build from source](#build-from-source).

Compile your assets with the SDK version your game uses: the engine refuses the ones of a format it does not support.

## Get started

```bash
am project init my_game --template default
cd my_game

# Put explosion.wav in data/audio/, then:
am asset bus list
am asset sound create explosion --file audio/explosion.wav --bus master
am asset soundbank create main --sound explosion

am project validate
am project build
```

A project has these folders:

| Folder | Content |
|--------|---------|
| `sources/` | The assets, in JSON: sounds, buses, engine configs... |
| `data/` | The audio files |
| `plugins/` | The plugins of the engine |
| `build/` | The compiled assets, ready for the game |

## Commands

| Command | What it does |
|---------|--------------|
| `am project` | Creates, registers, lists, validates and builds projects |
| `am asset` | Creates, lists, updates and deletes assets |
| `am template` | Manages the project templates |
| `am sdk check` | Checks that the SDK is found |
| `am completions` | Prints the completion script of a shell |
| `am sudo database reset` | Resets the database of registered projects and templates |

Every command has a `--help` with its options and examples.

## Work with assets

`am asset <type>` has `create`, `list`, `update` and `delete` for every type of asset, except `bus-file`, which has no
`update`:

| Type | Asset |
|------|-------|
| `sound`, `collection`, `switch`, `switch-container` | What the game plays |
| `event` | Actions to run together or in sequence |
| `effect`, `attenuation`, `rtpc` | How sounds are shaped |
| `soundbank` | The assets to load together |
| `pipeline` | The nodes that process the audio |
| `bus`, `bus-file` | The buses, and the `<name>.buses.json` files that hold them |
| `engine-config` | The `<name>.config.json` files that start the engine |

```bash
am asset sound update explosion --gain 0.5 --tags weapon,loud
am asset rtpc create wind --min-value 0 --max-value 10
am asset attenuation create room --max-distance 50 --shape sphere \
  --inner-radius 5 --outer-radius 10 --curve-part 0,1,1,0,Linear
am asset attenuation delete room
```

- In a terminal, `am` asks for what you leave out.
- Assets refer to each other by name or by ID. The asset must exist, and `delete` refuses one that is still used.
- `update` changes only what you ask for. It keeps the keys it does not know, so you can edit the files by hand.
- `am project validate` checks all the assets, in subfolders too, the bus files and the engine configs. Options such as
  `--sounds-only` narrow the check.
- `am project build` compiles what changed, and copies the audio files to `build/data/`. `--clean` starts from an empty
  `build/` folder.
- A `.amignore` file at the root of the project lists the files that are not part of it, in the format of a
  `.gitignore`. `validate` and `build` skip them.
- A fader can be one of a plugin: `am` accepts any name, and warns when the SDK does not have a fader with that name.

## Use it in scripts and CI

| Option | Effect |
|--------|--------|
| `--non-interactive` | Never asks: a missing value is an error that names its option |
| `--json` | Prints the result, or the error with its code, in JSON |
| `--quiet` | Prints the errors only |
| `--verbose` | Prints debug messages |

```bash
am project validate --json
am project build --clean --fail-fast --non-interactive
```

## Build from source

You need [Rust](https://rustup.rs/) 1.88 or newer, the SDK, [flatc](https://github.com/google/flatbuffers/releases) and
Python 3. The build generates code from the compiled schemas of the SDK (`.bfbs`), so compile them first:

```bash
git clone https://github.com/AmplitudeAudio/cli.git
git clone https://github.com/AmplitudeAudio/sdk.git
cd sdk
python3 scripts/build_schemas.py -p . -b schemas
cd ..
```

Then set `AM_SDK_PATH`, on Linux and macOS:

```bash
export AM_SDK_PATH="$(pwd)/sdk"
```

Or on Windows, in PowerShell:

```powershell
$env:AM_SDK_PATH = "$PWD/sdk"
```

And build:

```bash
cd cli
cargo build
cargo test --no-fail-fast -- --test-threads=1
```

The tests change the working directory, so they must run on a single thread. Before you open a pull request, also run
`cargo fmt` and `cargo clippy`.

## License

Apache License 2.0. See [LICENSE](LICENSE).
