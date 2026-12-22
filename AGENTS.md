# Agent guide

bof3-tools extracts and rebuilds *Breath of Fire III* (PlayStation) disc images and EMI archives.
It is a unified 17-crate Cargo workspace combining `bof3-tools`, `bof3-player`, `bof3-studio` and
`bof3-openbof-ffi`: 14 library crates (including `bof3-ffi`, the 64-symbol C11 ABI in
`crates/bof3-ffi/include/bof3_tools.h`, and `bof3-openbof-ffi`, the thin OpenBOF C11 ABI consumer),
two app crates (`cli/bof3` for `bof3` and `cli/bof3-player` for `bof3player`, `bof3player-tui` and
`bof3player-gui`), and the desktop asset editor (`gui/bof3-studio`, binary `bof3-edit`). See
[docs/crates.md](docs/crates.md) for the full table. Read [README.md](README.md) first, then
[CONTRIBUTING.md](CONTRIBUTING.md).

## Build and check

Run from this folder. `make build` links `bin/bof3` and `bin/bof3-edit`; run those, not `cargo run`.
Prefer the [`justfile`](justfile) recipes for daily checks (`just --list` shows every recipe):

```sh
just check
```

`just check` runs the full workspace gate:

```sh
blaze check                                            # just dev
cargo clippy --workspace --all-targets -- -D warnings  # just clippy
cargo deny check                                       # just deny (4/4 OK)
python3 tools/check-layers.py                          # just layers (layers ok)
cargo nextest run --workspace                          # just test
```

`make check` runs the equivalent Make gate (adding `cargo fmt --all --check` and `--locked`).
To run the live differential parity suite for `bof3-openbof-ffi` against C++23 `libopenbof_ffi.so`:

```sh
just ffi-parity   # defaults: ../openbof3/build/linux-dev/lib and ../fixtures/golden
# or explicitly:
OPENBOF_FFI_DIR=/path/to/openbof_ffi/lib \
BOF3_GOLDEN_DIR=/path/to/fixtures/golden \
cargo test -p bof3-openbof-ffi --features live-ffi
```

Retail tests skip when `BOF3_DISC_DIR` or `BOF3_DISC_IMAGE` is unset, so a green `make check` proves
nothing about retail data. Run `make check-retail` with both set: any skip fails
([CONTRIBUTING.md](CONTRIBUTING.md#test-data)).

## Rules

- Commit no game data, disc images, extracted assets or game text. Tests use synthetic fixtures;
  a test that needs the retail disc skips without it.
- Keep `crates/bof3-ffi/include/bof3_tools.h` and [docs/crates.md](docs/crates.md#bof3-ffi) in sync
  with every exported `BOF3_API` symbol; preserve `catch_unwind` panic guards and opaque handle
  ownership across every FFI boundary.
- Keep `bof3-openbof-ffi` free of runtime `[dependencies]` and gate all `unsafe extern "C"` linkage
  behind `--features live-ffi` ([docs/crates.md](docs/crates.md#bof3-openbof-ffi)).
- Keep crate layering clean (`psx-*` never depends on BoF3 or app crates, `bof3player` never on UI,
  no crate on an app); verify with `python3 tools/check-layers.py`.
- Change only what the task names; report anything else it needs.
- Never amend, force-push or rewrite history.

## Writing

Docs, comments, commit messages and pull requests use present tense, describe what and why instead of how, use the game developer's own terms, and keep prose direct.
Comments say what, never how: one line, only where a name cannot say it.

## Workspace, branches, and mods

- Work in your own topic branch and worktree; never edit a shared `main` or `enhanced` checkout
  as a workspace.
- Retail game fixes go to `bof3-decomp` `main` as a pull request first, then sync through
  `enhanced` into Enhanced and Classic. Mods target Enhanced; pack sources live in
  `bof3-modpacks` and releases in `bof3-mods`.
- Follow [CONTRIBUTING.md](CONTRIBUTING.md) for engineering rules and checks.
