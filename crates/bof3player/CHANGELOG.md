# Changelog

All notable changes to `bof3player` are documented here. The crate follows
[Semantic Versioning](https://semver.org/spec/v2.0.0.html) and is distributed as a repository,
not through a package registry.

## [Unreleased]

## [0.1.6] - 2026-12-20

### Changed

- Synchronized release with the workspace; no changes to this crate.

## [0.1.3]

### Added

- Added `bof3player::render` (`render`, `render_item`, `RenderStyle`): render items to files without the `cli` feature.
- Replaced the `bof3-names` crate with the `bundled-names` feature: `names::game_names()`.

## [0.1.2]

### Added

- Added `bof3-names` crate for bundled catalog names (replaced by the `bundled-names` feature in 0.1.3).
- Group tracks with the same content; `--all` and a view-all toggle show every entry.
- Improved spectrum bands, colours and TUI responsiveness.
- Meter the signal before volume and mute.

### Removed

- Removed the C API.

### Fixed

- Patched `taffy`/grid for a security update.
- Report a missing GPU context instead of panicking.

## [0.1.0]

First release of `bof3player`. The [SPU model evidence](../docs/spu-model.md#evidence) records its
hardware sources.

- `bof3player` binary: `doctor`, `list`, `search`, `info`, `play`, `render`,
  `export`, `verify`, `stats`, `music`, with runnable examples in every `--help`.
- `bof3player` library: catalog and archive access over the generic `psx-audio` crate, with SPU,
  XA and CD-DA engines.
- `catalog::Naming` supplies display names. `Library::open` uses `NoNaming`;
  `Library::open_with` accepts a naming adapter.
- MIT `LICENSE` and an SPDX header on every source file.
- C ABI: the `bof3player-capi` crate, `libbof3player.so`/`.a`, header `bof3player.h`, symbols
  `bof3player_*` and `BOF3PLAYER_*`, API revision 1.
