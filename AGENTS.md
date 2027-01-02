# bof3-tools agent guide

Extracts, inspects, edits, plays, and rebuilds US PlayStation Breath of Fire III (`SLUS-00422`) disc images and EMI archives. Rust workspace (edition 2024, MSRV 1.100, MITNC-1.0, `publish = false`). Read [README.md](README.md), [docs/README.md](docs/README.md), [docs/build.md](docs/build.md), and [CONTRIBUTING.md](CONTRIBUTING.md).

## Workspace

- `cli/bof3` (`bof3`): `disc`, `emi`, `observe`, `assets`, `text`, `save`; `--features openbof-ffi` adds `openbof-verify`.
- `cli/bof3-studio` (`bof3-edit`): headless Axum HTTP + `B3FR` WebSocket Studio server and asset pipeline; core, `ts-rs` schema, and `wasm32` cookers in `crates/bof3-studio-*`.
- `crates/bof3-ffi`: C11 ABI in [crates/bof3-ffi/include/bof3_tools.h](crates/bof3-ffi/include/bof3_tools.h); guard entry points with `catch_unwind`, keep `bof3_free_bytes()` cleanup.
- `crates/bof3-openbof-ffi`: thin Rust consumer over external `openbof/ffi.h` (`ABI_VERSION = 2`), no runtime dependencies, live FFI behind `--features live-ffi`.
- Shared `psx-*`, `emi`, and `bof3player` crates are pinned by git revision from `bof3-player`.

## Verification

- `blaze check`, `blaze test`, `blaze build`; `make check` (fmt, clippy `-D warnings`, `cargo deny --locked check`, layers, tests) and `cargo build/test --release`.
- Docs-only PRs still pass `cargo fmt --all --check` and `python3 tools/check-layers.py`; CI runs on `ci` or `full-ci` labels.
- Retail tests skip unless `BOF3_DISC_DIR` or `BOF3_DISC_IMAGE` is set; `make check-retail` requires both and fails on skips. Release tags `v[0-9]*` require matching versions in `cli/bof3/Cargo.toml` and `CHANGELOG.md`.
- Run `ripwire --quality-delta`. Layer rules: `python3 tools/check-layers.py`; every first-party `.rs` file carries SPDX `LicenseRef-MITNC-1.0`.

## Boundaries

- Keep `bof3-formats` modules independent ([ADR 0002](docs/adr/0002-self-contained-formats.md)) and the default `bof3` CLI free of C++ dependencies.
- Preserve retail fidelity and hue-locked crystal glow (hue delta <= 2 degrees); keep 0-bug WASM builds (`-Wl,--fatal-warnings`) and DevRoom flags (`--dev-script`, `capture_all_spells`).
- Delete dead code, wrappers, and low-value tests. Tests use synthetic fixtures only; never commit game data, disc images, extracted assets, or game text.
- Visual changes use the `bof3-previews` pure-data workbench: clips 6-12s, `>= 1280x720`, `<= 8 MB`, H.264/AAC with `+faststart` and engine `--audio-out` audio, zero GIFs.
- Work in a topic branch and worktree outside `/tmp` with `core.fsmonitor=false`; never edit shared `main` or `enhanced`. Never publish local paths, private repository or runner names, or retail data. No AI co-author trailers, em/en dashes, or spaced `--` in prose.

## Style

- Write plain, concise text in docs, comments, and PRs. Skip filler and unnecessary jargon; use exact domain terms when they add precision.
