# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [1.4.0-rc.4] - 2026-12-23

### Added

- Added disc-free standalone workspaces (`Project::open_standalone` and `Project::open_optional`)
  with lazy archive indexing and cached substitution manifests (`#25`).
- Added a typed modern replacement registry covering textures and PBR companions, sprites, 2D rigs,
  glTF/GLB meshes, particles, Opus/FLAC/OGG/WAV audio, WebM video, RML/RCSS UI, and strict Luau
  prototypes, plus RML well-formedness and `nav-*` focus validation (`#25`).
- Added a deterministic `.pk4` schema v2 exporter (`pack.toml`, SHA-256 digest, fixed DOS epoch
  timestamps, and policy enforcement) and live `dev/` overlay sync via `EngineHost::reload_asset`
  (`#25`).
- Added a Save Schema v2 binary envelope inspector and editor (`0x32533342`, version 2, sorted
  records, SHA-256 verification and re-encoding, and mod-list diff) (`#25`).
- Added a procedural missing-texture checkerboard placeholder and flat tangent-space normal
  fallback, plus Studio Panel 11, REST API routes, GPUI dock tab, Open Standalone welcome action,
  and command palette actions (`#25`).
- Added portable `.cargo/config.toml` enabling incremental builds (`#24`).

### Changed

- Switched the GPUI audio playback callback to lock-free atomic transport state and channel-swapped
  clip buffers with off-thread recycling (`#25`).
- Added a bounded byte-budgeted LRU `StudioAssetCache` and dirty-revision frame and hierarchy sync
  skipping in `UnityWorkspaceState` and the HTTP live frame cache (`#25`).
- Tightened `Makefile` fast-linker auto-detection to Linux `x86_64` when `RUSTFLAGS` is unset,
  preferring `mold` with `lld`/`ld.lld` fallback (`#24`).

## [1.4.0-rc.3] - 2026-12-22

### Added

- Added the `bof3 migrate` CLI subcommand to convert legacy schema v1 packs and loose override
  folders into deterministic schema v2 `.pk4` archives or unpacked `dev/` workspaces, with
  `pack.toml` canonicalization, strict `data.luau` and `.sprite.json` stub generation, ZIP CRC32 and
  path traversal validation, check mode, diff dry runs, and atomic in-place replacement (#21).
- Added optional additive `editor_host` C11 live-edit symbol resolution (5 symbols alongside the 16
  required v1 symbols) in `crates/bof3-openbof-ffi`, wired behind the `editor-ffi` feature for
  `EngineHost` (`set_component_json`, `reload_asset`, `trigger_feedback_cue`,
  `list_subsystems_json`, and `select_subsystem`) with graceful fallback when older shared libraries
  are loaded (#22).
- Added live-edit REST endpoints (`/api/engine/component`, `/api/engine/reload-asset`,
  `/api/engine/feedback-cue`, `/api/engine/subsystems`, `/api/engine/subsystem`) and Studio Panel 10
  controls for Component Patch, Subsystem Switcher, Asset Reload, and Feedback Cue preview (#22).

## [1.4.0-rc.2] - 2026-12-22

### Added

- Modularized `bof3-studio` engine host into `engine_host/{abi,dynamic,external,mock,mod}.rs` with
  `EngineHostFactory::auto_connect()` probing dynamic C11 FFI (`--features editor-ffi`), external
  dev-host processes, and offline mock fallback (#19).
- Added PS1 memory card (`.mcr`, `.mcd`, `.srm`) inspection and editing (`save.rs`), disc media
  inspection and WAV export for XA/STR/CD-DA (`media.rs`), PBR map generation parameters, and
  weather/atmosphere presets in `bof3-studio` (#19).
- Added a 10-panel modular HTTP/Canvas2D web UI under
  `server/{api_assets,api_editors,api_engine,api_media,routes,ui,ui_script}.rs` with interactive
  controls for assets, sprites/PBR, 3D areas, data tables, localization, lighting/weather, media,
  save cards, Luau/hex, and live engine host (#19).
- Split GPUI `app` and `window` into focused submodules, connected
  `EngineHostFactory::auto_connect()`, and wired Studio dock panels for `layers`, `history`,
  `editors`, `pbr`, `scaffold`, `save`, and `media` plus corresponding `Ctrl+K` command palette
  actions.

### Changed

- Split oversized `bof3-studio` view modules (`area`, `texture`, `sprite`, `sound`, `layout`) into
  cohesive submodules and added `CameraPreset` controls in the 3D area view (#18).

## [1.4.0-rc.1] - 2026-12-22

### Added

- Unified the Rust libraries, CLI tools, audio player, and desktop editor into a single 17-crate
  workspace (`crates/`, `cli/`, `gui/`).
- Refactored BOF3 Studio (`bof3-edit`) into a Unity-style layered editor with a narrow `EngineHost`
  C11 ABI v1 seam, cross-platform HTTP/Canvas2D studio, deduplicated workspace, workflow presets,
  and `.pk4` export.
- Added cross-OS `Makefile` and `justfile` parity, agent guide, docs index, and `llms.txt`.

### Changed

- Retired the moving `nightly` tag and scheduled nightly release. Release builds run from version
  tags and ship `SHA256SUMS.txt`.
- Normalized release notes and added tag, version, and changelog validation to the release workflow.
- Tightened release tag triggers to SemVer `v[0-9]*` and switched workflows to GARM-native `runs-on`
  expressions.
- Precomputed reverb taps and added a wrap-free block path in `psx-audio`.
- Migrated first-party crates to the `MITNC-1.0` license.

### Fixed

- Restored the `bof3-observe` dependency and `gpui-test` gate for `--features gpui` builds in
  `bof3-studio`.
- Aligned the `editor_host` C ABI v1 vtable and structs in `bof3-studio`.
- Fixed broken crate README links, dashes, and stale references across workspace docs.

## [1.3.0] - 2026-12-20

### Changed

- Updated the shared player dependencies to `bof3-player` 0.1.6.
- Release builds fall back to GitHub-hosted Linux x86_64 and arm64 runners when self-hosted runner
  variables are unset.

## [1.2.0] - 2026-12-17

### Added

- A new MIT-licensed `bof3-ffi` crate ships a 64-symbol C11 ABI (`include/bof3_tools.h`) over the
  disc, EMI, format, catalog and asset decoders: opaque handles, thread-local errors, caller-freed
  bytes and C11/C++11/ctypes smoke tests.
- Texture joins pair the Fairy Village portraits with `COMMU02B.EMI` and the Fairy Casino cards with
  `COMMU02.EMI`, matching the game's own texture sites (240 joined textures, 972 rows).

## [1.1.0] - 2026-12-15

### Added

- `bof3-edit`, a desktop asset editor, ships beside `bof3`. Edits go to a project folder; your dump
  stays untouched.
- `bof3 save` lists, shows and changes character levels on a 128 KiB memory card image.
- `bof3 assets export` and `import` convert single assets, including textures, palettes, TIM, sound
  banks, sequences, message text and character sprites.
- `bof3 observe` runs the disc on a route and records how the game draws each texture.
- `bof3 text inventory` lists the text tables of an extracted disc.

### Changed

- Audio exports use catalog IDs. The tools no longer embed the player's names file.
- Converting a changed file back can lose data. A SoundFont or WAV round trip does not return the
  original sound bank or sample, and `emi pack` without `-J` drops entry types and load addresses.
  See the round trip table in `docs/assets.md`.

> **Before you use it:** Use your own dump of the US disc (`SLUS-00422`), a Redump-verified CUE
> sheet and its two BIN tracks. Lowering a level with `save set-level` rebuilds the stats, so
> bonuses from earlier masters and stat items are lost. It writes only with `--lossy`.
> `save set-level` copies the card to a `.bak` beside it before editing in place. Keep your own
> backup too.

## [1.0.0] - 2026-12-14

### Added

- One `bof3` binary with `disc`, `emi` and `assets` subcommands. The audio player is `bof3player`.
- `assets extract --audio-format wav|flac|ogg` (default `wav`) renders every playable music, sample,
  XA and CD-DA item in that container; `assets.jsonl` names the chosen extension. Music is rendered
  as audio, with its `.mid` beside it; its `.seq` stays among the stored bytes.

### Changed

- Replaced `rebof3 player ...` with `bof3player ...`.
- Replaced `disc ...` (binary) with `bof3 disc ...`.
- Replaced `emi ...` (binary) with `bof3 emi ...`.
- Replaced `assets ...` (binary) with `bof3 assets ...`.

[1.0.0]: https://github.com/raulcorreia7/bof3-tools/releases/tag/v1.0.0
[1.1.0]: https://github.com/raulcorreia7/bof3-tools/releases/tag/v1.1.0
[1.2.0]: https://github.com/raulcorreia7/bof3-tools/compare/v1.1.0...v1.2.0
[1.3.0]: https://github.com/raulcorreia7/bof3-tools/compare/v1.2.0...v1.3.0
[1.4.0-rc.1]: https://github.com/raulcorreia7/bof3-tools/compare/v1.3.0...v1.4.0-rc.1
[1.4.0-rc.2]: https://github.com/raulcorreia7/bof3-tools/compare/v1.4.0-rc.1...v1.4.0-rc.2
[1.4.0-rc.3]: https://github.com/raulcorreia7/bof3-tools/compare/v1.4.0-rc.2...v1.4.0-rc.3
[1.4.0-rc.4]: https://github.com/raulcorreia7/bof3-tools/compare/v1.4.0-rc.3...v1.4.0-rc.4
[unreleased]: https://github.com/raulcorreia7/bof3-tools/compare/v1.4.0-rc.4...HEAD
