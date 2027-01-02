# bof3-tools

[![Release](https://github.com/raulcorreia7/bof3-tools/actions/workflows/release.yml/badge.svg)](https://github.com/raulcorreia7/bof3-tools/actions/workflows/release.yml)
[![License: MITNC-1.0](https://img.shields.io/badge/license-MITNC--1.0-blue.svg)](LICENSE)

**BOF3 projects:** [Decompilation](https://github.com/raulcorreia7/bof3-decomp) · [Classic](https://github.com/raulcorreia7/bof3-classic) · [Enhanced](https://github.com/raulcorreia7/bof3-enhanced) · [Downloads](https://github.com/raulcorreia7/bof3-downloads) · [Tools](https://github.com/raulcorreia7/bof3-tools) · [Player](https://github.com/raulcorreia7/bof3-player) · [Mod packs](https://github.com/raulcorreia7/bof3-modpacks) · [Mod releases](https://github.com/raulcorreia7/bof3-mods) · [Previews](https://raulcorreia7.github.io/bof3-previews/) · [Wiki](https://github.com/raulcorreia7/bof3-wiki) · [Status](https://github.com/raulcorreia7/bof3-status)

Disc and asset tools for the US PlayStation release of *Breath of Fire III* (`SLUS-00422`), organized
as a unified 13-crate Cargo workspace combining `bof3`, headless Axum Studio
(`bof3-edit`, `bof3-studio-core`, `bof3-studio-schema`, `bof3-studio-wasm`), `bof3-ffi`, and
`bof3-openbof-ffi`. Audio and PlayStation format primitives (`psx-formats`, `psx-cd`, `psx-audio`,
`psx-machine`, `emi`, `bof3player`) are consumed directly from
[`bof3-player`](https://github.com/raulcorreia7/bof3-player). It builds the command-line tool (`bof3`),
the headless Axum Studio server and CLI (`bof3-edit` in `cli/bof3-studio`), the WebAssembly browser
modpack cookers (`bof3-studio-wasm`), the C11 ABI library (`bof3-ffi`), and the thin OpenBOF C11 ABI
consumer (`bof3-openbof-ffi`). Use them to pull the game's art, music, maps and text out into open
formats, edit them, pack them back, or link the decoders across the Rust and C11 boundaries.

**No game data is included.** Dump your own US disc (a Redump-verified CUE sheet and its two BIN
tracks). This is a fan project, not affiliated with or endorsed by Capcom. *Breath of Fire* is
Capcom's trademark.

## Modders

1. Download the archive for your platform (Linux x86-64, macOS arm64 or Windows x86-64) from
   [Releases](https://github.com/raulcorreia7/bof3-tools/releases) and verify it with
   `sha256sum --check --ignore-missing SHA256SUMS.txt` or the adjacent `.sha256` file, or
   [build from source](docs/build.md).
2. Extract your disc and export every asset (use `bin/bof3` and `bin/bof3-edit` when building from
   source with `make build`):

   ```sh
   ./bof3 disc extract -i "Breath of Fire III (USA).cue" -o build/disc
   ./bof3 assets extract-all -i "Breath of Fire III (USA).cue" -o build/extract
   ```
3. Launch the local Axum Studio server against a single data folder (`disc/`, `mods/`, `saves/`,
   `vfs/`, `slices/`, `projects/`) or an extracted disc + workspace. Edits stay in your project
   folder; your dump stays untouched:

   ```sh
   ./bof3-edit serve --data-dir ./bof3-data --open
   # Or set BOF3_DATA_DIR=./bof3-data and run:
   ./bof3-edit serve --open
   ```

What you get out:

| Input                             | Output                                                   |
| --------------------------------- | -------------------------------------------------------- |
| CUE and BIN disc image, ISO 9660  | Extracted files, checksums, a rebuilt ISO                |
| EMI archive                       | Entries by type; a packed archive from files or a folder |
| Textures, palettes                | PNG, TIM, JSON                                           |
| Sound banks, sequences, XA, CD-DA | SoundFont 2, WAV, FLAC or Ogg, MIDI                      |
| Area maps                         | OBJ, glTF                                                |
| Text, game tables, encounters     | JSON and plain text                                      |

Run `./bof3 assets types` for every asset type, and `./bof3 --help` for every command. Next:
[command line](docs/cli.md), [asset output](docs/assets.md), [editor](docs/editor.md).

## Previews

- [BOF3 Previews workbench](https://raulcorreia7.github.io/bof3-previews/): live before/after previews for the tools, mod packs, and ports.
- No preview image is committed in this repository.

## Developers

```sh
git clone https://github.com/raulcorreia7/bof3-tools.git
cd bof3-tools
make setup      # rustfmt/clippy, locked fetch, and cargo-deny when missing
make build      # links bof3 and bof3-edit into bin/
make check      # format check, clippy, cargo deny, layer check, tests
```

`make check` runs `cargo fmt --all --check`, `make lint` (clippy with warnings denied,
`cargo deny check` and `python3 tools/check-layers.py`) and `make test`
(`cargo nextest run --workspace --locked` when `cargo-nextest` is installed, else
`cargo test --workspace --locked`). The equivalent `just` recipes live in [`justfile`](justfile);
`just dev` is the fast workspace check.

Tests need no disc; retail cases skip without one (retail tests and `make check-retail` are in
[CONTRIBUTING.md § Test data](CONTRIBUTING.md#test-data)). C and C++ consumers can link `bof3-ffi`
(`cdylib`/`staticlib`) against [`crates/bof3-ffi/include/bof3_tools.h`](crates/bof3-ffi/include/bof3_tools.h)
(64 `BOF3_API` symbols). The default `bof3` build is 100% C++-free; enabling `--features openbof-ffi`
adds `bof3 openbof-verify` backed by a live C++23 `libopenbof_ffi.so`. Run `just ffi-parity <ffi_dir> <golden_dir>`
(`cargo test -p bof3-openbof-ffi --features live-ffi`) or `just cli-ffi-verify <ffi_dir> <golden_dir>`
(`cargo test -p bof3 --features openbof-ffi`); the recipes export them as `OPENBOF_FFI_DIR` and
`BOF3_GOLDEN_DIR`. Next:
[build and test](docs/build.md), [crates](docs/crates.md), [CONTRIBUTING.md](CONTRIBUTING.md).

## Requirements

Rust 1.100 or later, `cargo-deny`, GNU make, a C compiler, `python3` and `pkg-config`. `just`,
`blaze` and `cargo-nextest` are optional: `just` runs the justfile recipes, and the other two
only speed up checks and tests. No GPU, Vulkan driver, or X11/Wayland display library is required.
[Build and test](docs/build.md#requirements) lists the setup steps; `make doctor` shows what is
missing for the Make targets.

## Docs

- [Command line](docs/cli.md): `bof3 disc`, `emi`, `observe`, `assets`, `text` and `save` commands, with examples.
- [Asset output](docs/assets.md): the extracted asset tree and what round-trips byte for byte.
- [Asset editor](docs/editor.md): what `bof3-edit` can view, edit and save for each format.
- [Cooked assets](docs/cook.md): the offline cookers that turn decoded sources into editor files.
- [Build and test](docs/build.md): requirements, build options, checks and retail tests.
- [CI runners](docs/ci.md): self-hosted runners, fork fallback and release targets.
- [Crates](docs/crates.md): all 13 workspace crates and what each owns, including the 64-symbol
  [C11 ABI (`bof3-ffi`)](docs/crates.md#bof3-ffi),
  [`include/bof3_tools.h`](crates/bof3-ffi/include/bof3_tools.h) and
  [`bof3-openbof-ffi`](docs/crates.md#bof3-openbof-ffi).
- [Design decisions](docs/adr/): workspace architecture, self-contained formats, and area 3D
  rendering.
- [CONTRIBUTING.md](CONTRIBUTING.md) and [SECURITY.md](SECURITY.md): how to send a change and report a
  vulnerability.

Related projects: [bof3-player](https://github.com/raulcorreia7/bof3-player) provides the shared
PlayStation format, disc, audio, and machine crates; [bof3-studio](cli/bof3-studio) is integrated
into this workspace; [bof3-wiki](https://raulcorreia7.github.io/bof3-wiki/) documents the file formats,
[bof3-decomp](https://github.com/raulcorreia7/bof3-decomp) uses `bof3` to rebuild a matching disc,
[bof3-classic](https://github.com/raulcorreia7/bof3-classic) is the classic PC port, and
[bof3-enhanced](https://github.com/raulcorreia7/bof3-enhanced) is the enhanced PC port.

## Provenance

This project and the underlying [bof3-decomp](https://github.com/raulcorreia7/bof3-decomp)
decompilation started over from a clean slate and contain no code from `loopyd`. Earlier work by
`loopyd` prior to that restart was limited in scope, consisting mainly of an EMI extractor
(`emi-ex`) alongside early code that required continuous cleanup and removal rather than being
carried forward.

Separately, [loopyd/bof3-decompilation](https://github.com/loopyd/bof3-decompilation) is an
unauthorized external project published from a snapshot of private `rebof3-simple` work (its
earliest 324 commits from April to July 2026 are authored by `raulcorreia7`) without permission. A
pull request to remove that private infrastructure
([loopyd/bof3-decompilation#2](https://github.com/loopyd/bof3-decompilation/pull/2)) was closed
without being merged. That repository is unaffiliated with this project.

## License

MITNC-1.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE).
