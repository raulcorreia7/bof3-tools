# Changelog

All notable changes to `psx-audio` are documented here. The crate follows
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Added `Spu::render_cd_frame` to mix a stereo CD input with voices before main gain and optional reverb.
- Widened main gain multiplication to avoid overflow when several loud voices and CD audio coincide.

## [0.1.6] - 2026-12-20

### Changed

- Synchronized release with the workspace; no changes to this crate.

## [0.1.2]

### Changed

- Maintenance release.

### Fixed

- Metered the signal before volume and mute.
- Improved spectrum bands and smoother rendering.

## [0.1.0]

First release as its own crate.

- `spu`: the SPU voice engine: 24 ADPCM voices, ADSR, 4-point Gaussian
  interpolation, reverb, main volume and the psx-spx presets.
- `player`: `Player` over any `Engine`, with the XA-stream and CD-DA engines.
- `source`: `Blob` and `Source` over memory, callbacks, folders, disc images and
  any `Read + Seek`; `MemorySource`, `CallbackSource`, `FolderSource`,
  `DiscSource` and `ReaderBlob`.
- `export`: WAVE, raw little-endian samples, FLAC and Ogg Vorbis, with Vorbis
  comment tags for titles and loops.
- `error`: one `Error` type and `Result`.
