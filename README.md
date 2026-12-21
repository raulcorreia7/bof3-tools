# bof3-tools

[![Release](https://github.com/raulcorreia7/bof3-tools/actions/workflows/release.yml/badge.svg)](https://github.com/raulcorreia7/bof3-tools/actions/workflows/release.yml)
[![License: MITNC-1.0](https://img.shields.io/badge/license-MITNC--1.0-blue.svg)](LICENSE)

**BOF3 projects:** [Workspace](https://github.com/raulcorreia7/bof3) · [Decompilation](https://github.com/raulcorreia7/bof3-decomp) · [Classic](https://github.com/raulcorreia7/bof3-classic) · [Enhanced](https://github.com/raulcorreia7/bof3-enhanced) · [Downloads](https://github.com/raulcorreia7/bof3-downloads)
[Tools](https://github.com/raulcorreia7/bof3-tools) · [Player](https://github.com/raulcorreia7/bof3-player) · [Studio](https://github.com/raulcorreia7/bof3-studio) · [Mod packs](https://github.com/raulcorreia7/bof3-modpacks) · [Mod releases](https://github.com/raulcorreia7/bof3-mods) · [OpenBOF](https://github.com/raulcorreia7/openbof3) · [Wiki](https://github.com/raulcorreia7/bof3-wiki) · [Status](https://github.com/raulcorreia7/bof3-status) · [Remaster toolkit](https://github.com/raulcorreia7/bof3/tree/main/remaster-assets)

Disc and asset tools for the US PlayStation release of *Breath of Fire III* (`SLUS-00422`): a
command-line tool (`bof3`), a desktop asset editor (`bof3-edit`), and a C11 ABI library
(`bof3-ffi`). Use them to pull the game's art, music, maps and text out into open formats, edit
them, pack them back, or link the decoders into C/C++ and scripting consumers.

**No game data is included.** Dump your own US disc (a Redump-verified CUE sheet and its two BIN
tracks). This is a fan project, not affiliated with or endorsed by Capcom. *Breath of Fire* is
Capcom's trademark.

## Modders

1. Download the Linux archive (x86-64 or AArch64) from
   [Releases](https://github.com/raulcorreia7/bof3-tools/releases) and verify it with
   `sha256sum --check --ignore-missing SHA256SUMS.txt` or the adjacent `.sha256` file, or
   [build from source](docs/build.md).
2. Extract your disc and export every asset (use `bin/bof3` and `bin/bof3-edit` when building from
   source with `make build`):

   ```sh
   ./bof3 disc extract -i "Breath of Fire III (USA).cue" -o build/disc
   ./bof3 assets extract-all -i "Breath of Fire III (USA).cue" -o build/extract
   ```
3. Open the extracted disc in the editor. Edits go to the `my-mod` project folder; your dump stays
   untouched:

   ```sh
   ./bof3-edit build/disc my-mod
   ```

What you get out:

| Input | Output |
| --- | --- |
| CUE and BIN disc image, ISO 9660 | Extracted files, checksums, a rebuilt ISO |
| EMI archive | Entries by type; a packed archive from files or a folder |
| Textures, palettes | PNG, TIM, JSON |
| Sound banks, sequences, XA, CD-DA | SoundFont 2, WAV, FLAC or Ogg, MIDI |
| Area maps | OBJ, glTF |
| Text, game tables, encounters | JSON and plain text |

Run `./bof3 assets types` for every asset type, and `./bof3 --help` for every command. Next:
[command line](docs/cli.md), [asset output](docs/assets.md), [editor](docs/editor.md).

## Developers

```sh
git clone https://github.com/raulcorreia7/bof3-tools.git
cd bof3-tools
make build   # links bof3 and bof3-edit into bin/
make check   # format, Clippy, cargo deny, layer check, tests
```

Tests need no disc; retail cases skip without one (retail tests and `make check-retail` are in
[CONTRIBUTING.md § Test data](CONTRIBUTING.md#test-data)). C and C++ consumers can link `bof3-ffi`
(`cdylib`/`staticlib`) against [`crates/bof3-ffi/include/bof3_tools.h`](crates/bof3-ffi/include/bof3_tools.h)
(64 `BOF3_API` symbols). Next: [build and test](docs/build.md), [crates](docs/crates.md),
[CONTRIBUTING.md](CONTRIBUTING.md).

## Requirements

Rust 1.100 or later, GNU make, a C compiler and `pkg-config`. `bof3-edit` also needs the Linux
display libraries and a Vulkan driver. [Build and test](docs/build.md#requirements) lists the
packages per distribution; `make doctor` shows what is missing.

## Docs

- [Command line](docs/cli.md): `bof3 disc`, `emi`, `observe`, `assets`, `text` and `save` commands, with examples.
- [Asset output](docs/assets.md): the extracted asset tree and what round-trips byte for byte.
- [Asset editor](docs/editor.md): what `bof3-edit` can view, edit and save for each format.
- [Cooked assets](docs/cook.md): the offline cookers that turn decoded sources into editor files.
- [Build and test](docs/build.md): requirements, build options, checks and retail tests.
- [CI runners](docs/ci.md): self-hosted runners, fork fallback and release targets.
- [Crates](docs/crates.md): the workspace libraries and what each owns, including the 64-symbol
  [C11 ABI (`bof3-ffi`)](docs/crates.md#bof3-ffi) and
  [`include/bof3_tools.h`](crates/bof3-ffi/include/bof3_tools.h).
- [Design decisions](docs/adr/): why one workspace with gpui, self-contained formats, and area 3D
  rendering.
- [CONTRIBUTING.md](CONTRIBUTING.md) and [SECURITY.md](SECURITY.md): how to send a change and report a
  vulnerability.

Related projects: [bof3-player](https://github.com/raulcorreia7/bof3-player) plays the game's
audio, [bof3-wiki](https://raulcorreia7.github.io/bof3-wiki/) documents the file formats,
[bof3-decomp](https://github.com/raulcorreia7/bof3-decomp) uses `bof3` to rebuild a matching disc,
[bof3-classic](https://github.com/raulcorreia7/bof3-classic) is the classic PC port, and
[bof3-enhanced](https://github.com/raulcorreia7/bof3-enhanced) is the enhanced PC port.

## License

MITNC-1.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE).
