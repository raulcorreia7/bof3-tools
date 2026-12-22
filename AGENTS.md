# Agent guide

`bof3-tools` extracts, inspects, edits, plays, and rebuilds US PlayStation *Breath of Fire III*
(`SLUS-00422`) disc images and EMI archives. It is a 17-crate Cargo workspace (edition 2024, MSRV
1.100, `LicenseRef-MITNC-1.0`, `publish = false`). Start with [README.md](README.md),
[docs/README.md](docs/README.md), and [CONTRIBUTING.md](CONTRIBUTING.md).

## Workspace map and owners

Every crate and its doc owner lives in [docs/crates.md](docs/crates.md) and
[Cargo.toml](Cargo.toml). Primary entry points:

- `cli/bof3` (binary `bof3`, entry `cli/bof3/src/main.rs`): `disc`, `emi`, `observe`, plus
  `assets`, `text`, and `save` under default feature `assets`; optional `--features openbof-ffi`
  adds `openbof-verify {memcard,emi,tim,vab}`. Reference: [docs/cli.md](docs/cli.md).
- `cli/bof3-player` (crate `bof3player-app`, entries `cli/bof3-player/src/bin/bof3player.rs`,
  `bof3player-tui.rs`, `bof3player-gui.rs`): audio CLI (`doctor`, `list`, `search`, `info`, `play`,
  `render`, `export`, `verify`, `stats`, `music`), terminal browser, and `gpui` window (default
  feature `gui`; `--no-default-features` omits `gpui`).
- `gui/bof3-studio` (crate `bof3-studio`, binary `bof3-edit`, entry `gui/bof3-studio/src/main.rs`):
  `gpui` desktop asset editor (default feature `gles` enables `psx-render/gles`). Coverage:
  [docs/editor.md](docs/editor.md).
- `crates/bof3-ffi`: C11 ABI (`cdylib`, `staticlib`, `rlib`) exporting 64 `BOF3_API` symbols in
  [`crates/bof3-ffi/include/bof3_tools.h`](crates/bof3-ffi/include/bof3_tools.h)
  (`BOF3_ABI_VERSION` 1.0.0).
- `crates/bof3-openbof-ffi`: thin Rust consumer over the external `openbof/ffi.h` C11 ABI
  (`ABI_VERSION = 2` in `crates/bof3-openbof-ffi/src/lib.rs`); zero runtime `[dependencies]`,
  `unsafe extern "C"` gated behind `--features live-ffi`.
- `crates/bof3-assets`: all-assets extraction (`docs/assets.md`), `codec` export/import table, and
  offline deterministic cooking library (`bof3_assets::cook`, [docs/cook.md](docs/cook.md)).
- `crates/bof3-formats`: self-contained format modules, registry, and coverage checks
  ([ADR 0002](docs/adr/0002-self-contained-formats.md)).
- `crates/bof3-observe`: scripted `psx-machine` route runner (`routes/*.toml`) writing draw
  evidence caches under `build/cache/observe/`.
- `crates/bof3-catalog`: pure rules over bytes (`archive`, `catalog`, `edits`, `ledger`, `spans`).
- `crates/bof3-emi`, `crates/emi`: EMI container and game primitives (`no_std + alloc` without
  `std`).
- `crates/psx-formats`, `crates/psx-cd`, `crates/psx-audio`, `crates/psx-machine`,
  `crates/psx-render`, `crates/bof3player`: PlayStation formats, disc I/O, SPU/XA audio, headless
  machine, offscreen field renderer ([ADR 0003](docs/adr/0003-area-3d-rendering.md)), and player
  library.
- `vendor/stacksafe-macro`, `vendor/taffy`: excluded workspace patches required by `gpui = "=0.2.2"`
  ([ADR 0001](docs/adr/0001-one-workspace-and-gpui.md)).
- `data/bof3-names.json`: shipped track and bank names ([data/README.md](data/README.md)).

## Public workflows

- **Extract and rebuild discs/assets:** run `make build` to link `bin/bof3` and `bin/bof3-edit`.
  Follow [docs/cli.md](docs/cli.md) for `disc`, `emi`, `assets extract`, `assets extract-all`,
  `assets coverage`, `text`, `save`, and `observe`, and [docs/assets.md](docs/assets.md) for output
  layout, Psy-Q files, and round-trip behavior.
- **Cook offline assets:** call `bof3_assets::cook::{upload, indexed, sprites}` from Rust; there is
  no `bof3` CLI subcommand for cooking. Format spec: [docs/cook.md](docs/cook.md).
- **Edit assets:** run `bin/bof3-edit DISC_DIR PROJECT_DIR`. The disc folder stays read-only; edits
  save under `PROJECT_DIR/edits/`. See [docs/editor.md](docs/editor.md).
- **Verify against external C11 FFI:** pass `OPENBOF_FFI_DIR` (or `PKG_CONFIG_PATH` for
  `openbof_ffi.pc`) and `BOF3_GOLDEN_DIR` when running `cargo test -p bof3-openbof-ffi --features
  live-ffi` or `cargo test -p bof3 --features openbof-ffi`. Details:
  [crates/bof3-openbof-ffi/README.md](crates/bof3-openbof-ffi/README.md).

## Build and check gates

Exact recipe commands live in [`justfile`](justfile), [`Makefile`](Makefile), and
[docs/build.md](docs/build.md).

```sh
just check   # blaze check, just clippy, cargo deny check, layer check, cargo nextest
make check   # cargo fmt --all --check, cargo clippy (--locked), cargo deny, layers, tests (--locked)
```

- `just check` does not run `cargo fmt`; `make check` does not run `blaze check`. Run `cargo fmt
  --all --check` and `python3 tools/check-layers.py` at minimum for docs-only PRs, because CI runs
  both even when code jobs are skipped ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)).
- CI on pull requests runs only when the PR carries the `ci` or `full-ci` label.
- Retail tests skip silently when `BOF3_DISC_DIR` or `BOF3_DISC_IMAGE` is unset. Run
  `make check-retail` with both set so skips fail ([CONTRIBUTING.md](CONTRIBUTING.md#test-data)).
- Release builds target `linux-x86_64` on `v[0-9]*` tags and require matching versions in
  `cli/bof3/Cargo.toml` and `CHANGELOG.md` ([docs/ci.md](docs/ci.md),
  [`.github/workflows/release.yml`](.github/workflows/release.yml)).

## Rules

- Commit no game data, disc images, extracted assets, or game text. Use synthetic fixtures in tests.
- Keep crate layers strict: `psx-*` never depends on BoF3, app, or UI crates; `bof3player` never
  depends on UI crates (`gpui`, `ratatui`, `cpal`); no crate depends on an app (`bof3`,
  `bof3-studio`, `bof3player-app`). Verify with `python3 tools/check-layers.py`.
- Keep `crates/bof3-ffi/include/bof3_tools.h` and [docs/crates.md](docs/crates.md#bof3-ffi) aligned
  with every exported `BOF3_API` symbol. Guard every FFI entry point with `catch_unwind` and keep
  opaque handle ownership and `bof3_free_bytes()` cleanup intact.
- Keep `bof3-openbof-ffi` free of runtime `[dependencies]` and gate all `unsafe extern "C"` linkage
  behind `--features live-ffi`.
- Keep format modules independent in `bof3-formats` (enforced by
  `crates/bof3-formats/tests/independence.rs` per
  [ADR 0002](docs/adr/0002-self-contained-formats.md)).
- Keep the default `bof3` CLI free of C++ dependencies.
- Use topic branches and dedicated Git worktrees; never amend, force-push, or rewrite history.
- Keep changes scoped to the task; report unrelated issues instead of fixing them silently.

## Writing and known limitations

- Follow present tense, sentence-case headings, and direct phrasing. Avoid em dashes, en dashes,
  changelog sections, "last updated" fields, and delivery-history narrative in docs. Put each fact
  in one owning document and link to it elsewhere.
- `dprint.json` is not configured here; Rust formatting uses [`rustfmt.toml`](rustfmt.toml).
- `psx-render` GLES parity tests skip when no EGL display is available; software rasterization is
  the reference backend.
- `bof3-openbof-ffi` defines `ABI_VERSION = 2` in code, while [docs/crates.md](docs/crates.md#bof3-openbof-ffi)
  still states `ABI_VERSION = 1`.
- Several pre-existing crate READMEs under `crates/` and `data/README.md` contain outdated relative
  links to docs that are missing or one directory deeper; treat [docs/README.md](docs/README.md) as
  the current index.
