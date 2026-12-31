# Agent guide

`bof3-tools` extracts, inspects, edits, plays, and rebuilds US PlayStation *Breath of Fire III*
(`SLUS-00422`) disc images and EMI archives. It is a 20-crate Cargo workspace (edition 2024, MSRV
1.100, `LicenseRef-MITNC-1.0`, `publish = false`). Start with [README.md](README.md),
[docs/README.md](docs/README.md), and [CONTRIBUTING.md](CONTRIBUTING.md).

## Workspace map and entry points

Full crate ownership lives in [docs/crates.md](docs/crates.md) and [Cargo.toml](Cargo.toml).
Primary entry points:

- `cli/bof3` (binary `bof3`): `disc`, `emi`, `observe`, plus `assets`, `text`, and `save` under
  default feature `assets`; optional `--features openbof-ffi` adds `openbof-verify`. See
  [docs/cli.md](docs/cli.md), [docs/assets.md](docs/assets.md), and [docs/cook.md](docs/cook.md).
- `cli/bof3-player` (crate `bof3player-app`): `bof3player` CLI and `bof3player-tui` terminal audio
  player (zero GPUI or display dependencies).
- `gui/bof3-studio` (crate `bof3-studio`, binary `bof3-edit`): headless Axum HTTP + binary WebSocket
  (`B3FR`) Studio server (`bof3-edit serve --data-dir DIR`) and CLI asset pipeline. See
  [docs/editor.md](docs/editor.md).
- `crates/bof3-studio-core`, `crates/bof3-studio-schema`, `crates/bof3-studio-wasm`: transport-agnostic
  Studio core with `--data-dir` / `BOF3_DATA_DIR` auto-discovery, `ts-rs` TypeScript schema exports,
  and pure-Rust `wasm32-unknown-unknown` browser modpack cookers.
- `crates/bof3-ffi`: C11 ABI (`cdylib`, `staticlib`, `rlib`) exporting `BOF3_API` symbols in
  [`crates/bof3-ffi/include/bof3_tools.h`](crates/bof3-ffi/include/bof3_tools.h).
- `crates/bof3-openbof-ffi`: thin Rust consumer over external `openbof/ffi.h` (`ABI_VERSION = 2`)
  and `engine_editor_*` ABI v1; zero runtime `[dependencies]`, `unsafe extern "C"` gated behind
  `--features live-ffi`. See [crates/bof3-openbof-ffi/README.md](crates/bof3-openbof-ffi/README.md).

## Build and check gates

Exact recipes live in [`justfile`](justfile), [`Makefile`](Makefile), and
[docs/build.md](docs/build.md).

- Iterate fast with `blaze check`, `blaze test`, and `blaze build`.
- Verify final changes with `make check` (`cargo fmt --all --check`, `cargo clippy` with
  `-D warnings` across `--workspace --all-targets --locked`, `cargo deny --locked check`,
  `python3 tools/check-layers.py`, workspace tests) and `cargo build --release` /
  `cargo test --release`.
- Docs-only PRs must still pass `cargo fmt --all --check` and `python3 tools/check-layers.py`
  ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)). Pull requests run CI only when labeled
  `ci` or `full-ci`.
- Retail tests skip when `BOF3_DISC_DIR` or `BOF3_DISC_IMAGE` is unset; run `make check-retail`
  with both set to fail on skips ([CONTRIBUTING.md](CONTRIBUTING.md#test-data)).
- Release tags (`v[0-9]*`) require matching versions in `cli/bof3/Cargo.toml` and `CHANGELOG.md`
  ([docs/ci.md](docs/ci.md)).

## Rules

- Work in a dedicated topic branch and worktree under `../bof3-tools-<topic>` (never under `/tmp`,
  which is RAM-backed `tmpfs` on Linux); run `git config --local core.fsmonitor false` in each
  worktree and never edit `main` directly.
- Commit no game data, disc images, extracted assets, or game text. Use synthetic fixtures in tests.
- Keep crate layers strict (`python3 tools/check-layers.py`): `psx-*` never depends on BoF3, app,
  or UI crates; `bof3player` never depends on terminal or audio backend crates (`ratatui`, `cpal`); no crate
  depends on an app (`bof3`, `bof3-studio`, `bof3player-app`).
- Keep `crates/bof3-ffi/include/bof3_tools.h` and [docs/crates.md](docs/crates.md#bof3-ffi) synced
  with exported `BOF3_API` symbols. Guard every FFI entry point with `catch_unwind` and preserve
  opaque handle ownership and `bof3_free_bytes()` cleanup.
- Keep `bof3-openbof-ffi` free of runtime `[dependencies]` and gate all `unsafe extern "C"` linkage
  behind `--features live-ffi`. Keep default `bof3` CLI free of C++ dependencies, and keep
  `bof3-formats` modules independent ([ADR 0002](docs/adr/0002-self-contained-formats.md)).
- Visual changes in `bof3-edit` or `psx-render` require matched proofs in `bof3-previews`: compact
  `>= 1280x720` `+faststart` H.264/AAC MP4 (`<= 3.5 MB`) with original engine `--audio-out` audio
  only (never synthetic audio; `-an` only when genuinely silent) plus lossless WebP stills and 2x
  crops, zero redundant GIFs, and never `bof3-status`.
- Apply Boy Scout cleanup: delete dead or redundant files, tests, and scripts; avoid standalone
  wrapper scripts when existing `Makefile`, `justfile`, or Cargo targets suffice.
- Keep prose in present tense with sentence-case headings and one fact per home. Use zero em
  dashes, zero en dashes, zero spaced double-hyphens, and zero AI co-author trailers. Never amend,
  force-push, or rewrite history.

## Notes

- `dprint.json` is not configured here; Rust formatting uses [`rustfmt.toml`](rustfmt.toml).
- `psx-render` GLES parity tests skip without an EGL display; software rasterization is the
  reference backend.

## Previewing changes and PR previews

Run `make run-studio` or `bof3 studio` for a local Studio preview from repository data or your
own disc, or follow the canonical fleet flow with `make preview`. Visual PR evidence lives in
[bof3-previews](https://raulcorreia7.github.io/bof3-previews/) as pure data (`site.json`,
`public/previews/catalog.json`, and track manifests for share, Open Graph, and reproduction)
with zero code edits. CI publishes a PR preview summary and artifact; run
`make preview-pr PR=<N>` to reproduce that bundle locally. Keep previews free of retail data,
disc images, private repository names, runner names, and local paths.
