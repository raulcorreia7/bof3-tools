# bof3-tools

[![CI](https://github.com/raulcorreia7/bof3-tools/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/raulcorreia7/bof3-tools/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

`bof3-tools` provides a command-line tool (`bof3`) and a desktop asset editor (`bof3-edit`) for the
US PlayStation release of *Breath of Fire III* (`SLUS-00422`). Use it to extract and verify disc
images, unpack and repack EMI archives, export game assets to open formats, or edit game data in a
desktop app.

**No game data is included.** Dump your own US disc (a Redump-verified CUE sheet and its two BIN
tracks) to use the disc and asset commands. This is a fan project, not affiliated with or endorsed
by Capcom. *Breath of Fire* is Capcom's trademark.

## How it fits in the Breath of Fire III ecosystem

```mermaid
flowchart LR
  disc["Your US PS1 disc (CUE + BIN)"] --> tools["bof3-tools (bof3 CLI & bof3-edit)"]
  tools --> assets["Open assets (PNG, WAV, FLAC, SF2, MIDI, OBJ, glTF, JSON)"]
  tools --> decomp["bof3-decomp (C rebuild and disc repack)"]
  tools --> player["bof3-player (PlayStation audio player)"]
  wiki["bof3-wiki (format specs)"] -.-> tools
```

Modders and fans run `bof3` and `bof3-edit` directly against a disc dump. The matching
decompilation ([bof3-decomp](https://github.com/raulcorreia7/bof3-decomp)) also uses `bof3` to
extract retail files and repack compiled code into a matching PlayStation disc image.

## What you can do

- **Extract and verify discs.** Extract files from a CUE/BIN image, check file digests, and build
  synthetic ISO images.
- **Unpack and pack EMI archives.** List, extract, and rebuild `.EMI` containers using `emi.json`
  manifests.
- **Export and import game assets.** Convert textures and palettes to PNG, TIM, or JSON; sound
  banks, sequences, XA streams, and CD audio to SoundFont 2, WAV, FLAC, Ogg Vorbis, or MIDI; 3D
  field areas to OBJ or glTF; and text, tables, and encounters to JSON and plain text.
- **Edit assets in a desktop app.** Open an extracted disc in `bof3-edit` and save changes to a
  separate mod project folder without modifying your original dump.

## Requirements

| Need | Version | Get it |
| --- | --- | --- |
| Rust (`rustup`, `cargo`) | 1.100 or later | [rustup.rs](https://rustup.rs); `rust-toolchain.toml` selects stable, and `rustup update stable` updates it |
| Git, GNU make, a C compiler, `pkg-config` | any recent | your distribution's packages |
| `cargo-deny` | any | `cargo install cargo-deny --locked` (needed for `make check` only) |
| System libraries | Linux only | listed below |
| The disc | US release, serial SLUS-00422 | your own dump: a Redump-verified CUE sheet and its two BIN tracks in one folder |

Linux system libraries for `bof3-edit` (`make build` builds both tools; `cargo build -p rebof3`
builds the `bof3` CLI with only a C compiler):

| Distribution | Packages |
| --- | --- |
| Debian, Ubuntu | `build-essential pkg-config libasound2-dev libfontconfig1-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libvulkan-dev` |
| Arch | `base-devel alsa-lib fontconfig wayland libxkbcommon libxkbcommon-x11 libxcb vulkan-icd-loader` |

`bof3-edit` renders with [gpui](https://crates.io/crates/gpui) and needs a Vulkan driver at run
time. Prebuilt Linux release archives (x86-64 and AArch64) are on
[Releases](https://github.com/raulcorreia7/bof3-tools/releases); each ships with a `.sha256` file
you can verify with `sha256sum -c`.

Keep your disc dump outside Git.

## Build

```sh
git clone https://github.com/raulcorreia7/bof3-tools.git
cd bof3-tools
make build
```

`make build` compiles the release workspace and links `bof3` and `bof3-edit` into `bin/`. To build
only the command-line tool:

```sh
cargo build --release --locked -p rebof3
```

Run `make doctor` to check which host tools are installed, or `make setup` to fetch locked
dependencies and install `cargo-deny`.

## Quick start

Run these commands from the repository root. Replace `Breath of Fire III (USA).cue` with the path
to your CUE sheet (with its BIN tracks in the same folder):

```sh
bin/bof3 --help
bin/bof3 disc extract -i "Breath of Fire III (USA).cue" -o build/disc
bin/bof3 emi list build/disc/BIN/BGM/BGM000.EMI
bin/bof3 assets extract-all -i "Breath of Fire III (USA).cue" -o build/extract
bin/bof3-edit build/disc my-mod
```

You can also try `emi pack` without a disc by packing any local files into an EMI archive:

```sh
printf hello > a.bin
printf world > b.bin
bin/bof3 emi pack -o test.EMI -i a.bin b.bin
bin/bof3 emi list test.EMI
```

## Asset editor

`bof3-edit` is a desktop editor for the disc's EMI archives on Linux (X11 or Wayland), macOS, and
Windows. It reads an extracted disc and writes your edits to a mod project folder. See
[docs/editor.md](docs/editor.md) for views, keyboard shortcuts, and project layout.

## Supported formats

| Input | Output |
| --- | --- |
| CUE and BIN disc image, ISO 9660 | Extracted files, checksums, a rebuilt ISO |
| EMI archive | Entries by type; a packed archive from files or a folder |
| Textures, palettes | PNG, TIM, JSON |
| Sound banks, sequences, XA, CD-DA | SoundFont 2, WAV, FLAC or Ogg, MIDI |
| Area maps | OBJ, glTF |
| Text, game tables, encounters | JSON and plain text |

Run `bin/bof3 assets types` to list every asset type and how `bof3` converts it. Format details live
in the [bof3-wiki](https://raulcorreia7.github.io/bof3-wiki/).

## Test and check

```sh
make check
```

`make check` runs `cargo fmt --all --check`, `cargo clippy` with warnings denied, `cargo deny check`,
`python3 tools/check-layers.py`, and the workspace test suite. Retail tests skip automatically when
no disc is configured. To run the retail tests and fail on any skip:

```sh
BOF3_DISC_DIR=build/disc BOF3_DISC_IMAGE="Breath of Fire III (USA).cue" make check-retail
```

Run `make help` to list all Makefile targets.

## Documentation and related projects

- [docs/cli.md](docs/cli.md): `bof3 disc`, `emi`, `assets`, and `observe` commands.
- [docs/assets.md](docs/assets.md): extracted asset tree layout and round-trip rules.
- [docs/editor.md](docs/editor.md): `bof3-edit` views, shortcuts, and project format.
- [docs/crates.md](docs/crates.md): workspace crates and responsibilities.
- [docs/c-api.md](docs/c-api.md): C interface in `capi/`.
- [CONTRIBUTING.md](CONTRIBUTING.md) and [SECURITY.md](SECURITY.md): contribution checks, retail
  test setup, and security reporting.
- Related: [bof3-player](https://github.com/raulcorreia7/bof3-player) plays the game's audio,
  [bof3-wiki](https://raulcorreia7.github.io/bof3-wiki/) documents the file formats, and the
  [bof3 workspace](https://github.com/raulcorreia7/bof3) ties all projects together.

## License

MIT. See [LICENSE](LICENSE) and [NOTICE](NOTICE).
