# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [1.6.0] - 2027-01-02

### Added

- **Studio**
  - Extracted `bof3-studio-core` (Axum HTTP and `B3FR` WebSocket server), `bof3-studio-schema`
    (`ts-rs`), and `bof3-studio-wasm` (7 pure-Rust modpack cook handlers).
  - Added `--data-dir` and `BOF3_DATA_DIR` parity and exposed Studio palette shortcuts including
    Shift redo.

### Changed

- **Workspace & Architecture**
  - Deduplicated shared `bof3-player` crates (`psx-*`, `emi`, and `bof3player`, removing ~31k LOC),
    flattened crate directory layouts, and removed path stutters.
  - Dropped GPUI/vendor and the inline JS Studio server, pruned stale GUI references and the `/api`
    mount, and preferred `.zip` packs.
  - Unified typed errors on `thiserror`, restored `MITNC-1.0` licensing, and aligned SPDX
    `LicenseRef-MITNC-1.0` headers across all 241 first-party `.rs` files.
- **Performance**
  - Optimized LZ77, ADPCM, SPU voice mixing, SIMD CRC32 (269x), ZIP encoding (62.4x), and PBR
    generation (1.86x).
  - Added Linux fast linker (`wild`, `mold`, or `lld`) detection with split DWARF dev builds,
    reused the Cargo target directory for `bof3-ffi`, and parallelized C11 ABI smoke checks.
- **Documentation & Hygiene**
  - Added `dprint` markdown checks, listed all release platforms in `README.md`, and simplified
    `AGENTS.md` and docs prose.

### Fixed

- **Editor FFI**
  - Aligned `engine_editor` FFI, pinned `DynamicEditorLibrary` to its owner thread, and synced
    `step_frame` state.

## [1.5.2] - 2026-12-23

### Changed

- **Scaling Simulator**
  - Synced all 9 curve profiles (`Classic` through `ChaosTrial`) in
    `gui/bof3-studio/src/studio/scaling_sim.rs` with `bof3-enhanced` 0.8.0.
- **Releases**
  - Expanded `.github/workflows/release.yml` to build and package `bof3` and `bof3-edit` release
    archives for Linux x86_64, Windows x86_64, and macOS arm64 (`macos-latest`) with SHA-256
    manifests.

## [1.5.1] - 2026-12-23

### Fixed

- **Scaling Simulator**
  - Added signed 16-bit safe `ENEMY_HP_CAP` and `ENEMY_AP_CAP` constants (`32767`) in
    `gui/bof3-studio/src/studio/scaling_sim.rs` and clamped simulated enemy HP in
    `evaluate_point` to `ENEMY_HP_CAP` to prevent `s16` overflow during extreme scaling previews.

## [1.5.0] - 2026-12-23

### Added

- **CLI**
  - Added `bof3 update check [--channel stable|beta|dev] [--force] [--json]` with a 24-hour local
    cache, `BOF3_UPDATE_MANIFEST_PATH` offline overrides, and clean offline fallback.
- **Studio**
  - Expanded the Studio web UI into a 13-panel runtime creation workspace with a Play-In-Editor
    viewport (Play, Pause, Stop, Step, `0.25x` to `4x` time scale, keyboard and virtual gamepad
    input, live metrics HUD, and instant Field, Battle, Camp, Shop, Dialogue, and Title warp
    controls).
  - Added a Scene Outliner with Spawn, Duplicate, and Delete actions plus a Transform and Component
    Inspector with Undo and Redo.
  - Added live Party, Dragon Genes, and Inventory editors; a Dialogue, Flags, and Shop editor with
    one-click Test-in-PIE; live Atmosphere, Weather, and Post-FX previews; a Luau Script IDE with
    live execution output; and a full-game Localization Workbench with side-by-side baseline text,
    textbox line-wrap preview, control-code validation, and `.pk4` export.
  - Added `/api/update/status`, `/api/update/check`, and a dismissible update banner in the Studio
    header.
- **Scaling Simulator**
  - Expanded the scaling curve simulator to 9 curves (`Classic`, `Balanced`, `Dynamic`, `Tactical`,
    `Overdrive`, `Glass Cannon`, `Arcane Surge`, `Iron Vanguard`, and `Chaos Trial`) with all 12
    extended `ScaleCurveProfile` levers (`enemy_hp_mult`, `enemy_def_mult`, `turn_speed_cap_pct`,
    `reprisal_bias_pct`, `spell_crit_dmg_pct`, `mechanics_rate_mult`, `ap_cost_mult`,
    `dragon_ap_mult`, `formation_synergy_pct`, `weakness_mult`, `resistance_pen_pct`, and
    `status_resist_shift_pct`).
  - Added mutually exclusive `DifficultyScalingMode` (`Off`, `DragonTrial`, `EnemyLevel`), the
    `DragonTrialDirector` state machine (`Off`, `Gentle`, `Standard`, `Aggressive` with stomp
    escalation, wipe and grueling-win relief, and 2-battle cooldown), 6 curated `ScalingPreset`
    bundles, all 6 retail battle formations, `DynamicDifficultyCoupling`, sane RNG bonuses, and
    unified hit, evasion, status, revive, buff, debuff, elemental resistance, and property helpers.
- **Engine**
  - Added optional `dlsym` loading for seven additive `editor_host` C11 symbols (`exec_script`,
    `spawn_entity`, `destroy_entity`, `load_scene`, `get_state_json`, `set_state_json`, and
    `set_time_scale`) with fallback on older shared libraries and parity across Dynamic, External,
    and Mock host implementations covering all 12 runtime state domains.
  - Added REST endpoints for live engine control (`/api/engine/{state,scene,script,entity/spawn,
    entity/destroy,entity/duplicate,time-scale}`), `/api/scaling/simulate`, and
    `/api/l10n/{validate,export-pk4}`.

### Fixed

- **Engine**
  - Return HTTP 400 on missing entity `id` values instead of defaulting to `0`, and check entity
    IDs with `!== null && !== undefined` in the Studio UI so entity ID `0` behaves correctly.

## [1.4.0] - 2026-12-23

### Added

- **For Players**
  - Added PS1 memory card (`.mcr`, `.mcd`, `.srm`) inspection and editing (`save.rs`), disc media
    inspection and WAV export for XA/STR/CD-DA (`media.rs`), PBR map generation parameters, and
    weather and atmosphere presets (`#19`).
- **For Modders**
  - Refactored the desktop asset editor (`bof3-edit`) into a Unity-style layered Studio with a
    cross-platform HTTP/Canvas2D web UI, deduplicated workspace, workflow presets, and `.pk4`
    export.
  - Added disc-free standalone workspaces (`Project::open_standalone` and `Project::open_optional`)
    with lazy archive indexing and cached substitution manifests (`#25`).
  - Added a typed modern replacement registry covering textures and PBR companions, sprites, 2D
    rigs, glTF/GLB meshes, particles, Opus/FLAC/OGG/WAV audio, WebM video, RML/RCSS UI, and strict
    Luau prototypes, plus RML well-formedness and `nav-*` focus validation (`#25`).
  - Added a deterministic `.pk4` schema v2 exporter (`pack.toml`, SHA-256 digest, fixed DOS epoch
    timestamps, and policy enforcement) and live `dev/` overlay sync via `EngineHost::reload_asset`
    (`#25`).
  - Added a Save Schema v2 binary envelope inspector and editor (`0x32533342`, version 2, sorted
    records, SHA-256 verification and re-encoding, and mod-list diff) (`#25`).
  - Added the `bof3 migrate` CLI subcommand to convert legacy schema v1 packs and loose override
    folders into deterministic schema v2 `.pk4` archives or unpacked `dev/` workspaces, with
    `pack.toml` canonicalization, strict `data.luau` and `.sprite.json` stub generation, ZIP CRC32
    and path traversal validation, check mode, diff dry runs, and atomic in-place replacement
    (`#21`).
  - Added modular Studio web UI panels 1 through 11 and REST endpoints covering assets, sprites/PBR,
    3D areas, data tables, localization, lighting/weather, media, save cards, Luau/hex, live engine
    host controls, and standalone replacements, plus GPUI dock tabs, Open Standalone welcome action,
    and `Ctrl+K` command palette actions (`#19`, `#22`, `#25`).
  - Added a procedural missing-texture checkerboard placeholder and flat tangent-space normal
    fallback (`#25`).
- **For Developers**
  - Unified the Rust libraries, CLI tools, audio player, and desktop editor into a single 17-crate
    workspace (`crates/`, `cli/`, `gui/`).
  - Defined the narrow `EngineHost` C11 ABI v1 seam and optional additive live-edit symbol
    resolution (five symbols alongside the 16 required v1 symbols) behind `editor-ffi`
    (`set_component_json`, `reload_asset`, `trigger_feedback_cue`, `list_subsystems_json`, and
    `select_subsystem`) with graceful fallback on older shared libraries (`#22`).
  - Modularized the engine host into `engine_host/{abi,dynamic,external,mock,mod}.rs` with
    `EngineHostFactory::auto_connect()` probing dynamic C11 FFI (`--features editor-ffi`), external
    dev-host processes, and offline mock fallback (`#19`).
  - Added cross-OS `Makefile` and `justfile` parity, agent guide, docs index, `llms.txt`, and
    portable `.cargo/config.toml` enabling incremental builds (`#24`).

### Changed

- **For Players**
  - Retired the moving `nightly` tag and scheduled nightly release; release builds run from SemVer
    `v[0-9]*` tags, ship `SHA256SUMS.txt`, validate tag/version/`CHANGELOG.md`, and use GARM-native
    `runs-on` expressions.
- **For Developers**
  - Switched the GPUI audio playback callback to lock-free atomic transport state and
    channel-swapped clip buffers with off-thread recycling (`#25`).
  - Added a bounded byte-budgeted LRU `StudioAssetCache` and dirty-revision frame and hierarchy sync
    skipping in `UnityWorkspaceState` and the HTTP live frame cache (`#25`).
  - Split oversized Studio view modules (`area`, `texture`, `sprite`, `sound`, `layout`) and GPUI
    `app`/`window` into cohesive submodules with `CameraPreset` controls in the 3D area view
    (`#18`).
  - Tightened `Makefile` fast-linker auto-detection to Linux `x86_64` when `RUSTFLAGS` is unset,
    preferring `mold` with `lld`/`ld.lld` fallback (`#24`).
  - Precomputed reverb taps and added a wrap-free block path in `psx-audio`, and migrated
    first-party crates to the `MITNC-1.0` license.

### Fixed

- **For Developers**
  - Restored the `bof3-observe` dependency and `gpui-test` gate for `--features gpui` builds,
    aligned the `editor_host` C ABI v1 vtable and structs, and fixed broken crate README links,
    dashes, and stale references across workspace docs.

## [1.3.0] - 2026-12-20

### Changed

- **For Developers**
  - Updated the shared player dependencies to `bof3-player` 0.1.6.
  - Release builds fall back to GitHub-hosted Linux x86_64 and arm64 runners when self-hosted
    runner variables are unset.

## [1.2.0] - 2026-12-17

### Added

- **For Modders**
  - Texture joins pair the Fairy Village portraits with `COMMU02B.EMI` and the Fairy Casino cards
    with `COMMU02.EMI`, matching the game's own texture sites (240 joined textures, 972 rows).
- **For Developers**
  - A new MIT-licensed `bof3-ffi` crate ships a 64-symbol C11 ABI (`include/bof3_tools.h`) over the
    disc, EMI, format, catalog, and asset decoders: opaque handles, thread-local errors,
    caller-freed bytes, and C11/C++11/ctypes smoke tests.

## [1.1.0] - 2026-12-15

### Added

- **For Players**
  - `bof3-edit`, a desktop asset editor, ships beside `bof3`. Edits go to a project folder; your
    dump stays untouched.
  - `bof3 save` lists, shows, and changes character levels on a 128 KiB memory card image.
- **For Modders**
  - `bof3 assets export` and `import` convert single assets, including textures, palettes, TIM,
    sound banks, sequences, message text, and character sprites.
  - `bof3 observe` runs the disc on a route and records how the game draws each texture.
  - `bof3 text inventory` lists the text tables of an extracted disc.

### Changed

- **For Players**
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

- **For Players**
  - One `bof3` binary with `disc`, `emi`, and `assets` subcommands. The audio player is
    `bof3player`.
  - `assets extract --audio-format wav|flac|ogg` (default `wav`) renders every playable music,
    sample, XA, and CD-DA item in that container; `assets.jsonl` names the chosen extension. Music
    is rendered as audio, with its `.mid` beside it; its `.seq` stays among the stored bytes.

### Changed

- **For Players**
  - Replaced `rebof3 player ...` with `bof3player ...`.
  - Replaced `disc ...` (binary) with `bof3 disc ...`.
  - Replaced `emi ...` (binary) with `bof3 emi ...`.
  - Replaced `assets ...` (binary) with `bof3 assets ...`.

[1.0.0]: https://github.com/raulcorreia7/bof3-tools/releases/tag/v1.0.0
[1.1.0]: https://github.com/raulcorreia7/bof3-tools/releases/tag/v1.1.0
[1.2.0]: https://github.com/raulcorreia7/bof3-tools/compare/v1.1.0...v1.2.0
[1.3.0]: https://github.com/raulcorreia7/bof3-tools/compare/v1.2.0...v1.3.0
[1.4.0]: https://github.com/raulcorreia7/bof3-tools/compare/v1.3.0...v1.4.0
[1.5.0]: https://github.com/raulcorreia7/bof3-tools/compare/v1.4.0...v1.5.0
[1.5.1]: https://github.com/raulcorreia7/bof3-tools/compare/v1.5.0...v1.5.1
[1.5.2]: https://github.com/raulcorreia7/bof3-tools/compare/v1.5.1...v1.5.2
[1.6.0]: https://github.com/raulcorreia7/bof3-tools/compare/v1.5.2...v1.6.0
[unreleased]: https://github.com/raulcorreia7/bof3-tools/compare/v1.6.0...HEAD
