# Agent guide

bof3-tools extracts and rebuilds *Breath of Fire III* (PlayStation) disc images and EMI archives.
It is a Cargo workspace with one CLI (`bof3`), one editor (`bof3-edit`), and seven library crates
including `bof3-ffi` (the 64-symbol C11 ABI in `crates/bof3-ffi/include/bof3_tools.h`). Read
[README.md](README.md) first, then [CONTRIBUTING.md](CONTRIBUTING.md).

## Build and check

Run from this folder. `make build` links `bin/bof3` and `bin/bof3-edit`; run those, not `cargo run`.
Run the gate before every report; CI runs the same checks:

```sh
make check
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
- Change only what the task names; report anything else it needs.
- Never amend, force-push or rewrite history.

## Writing

Docs, comments, commit messages and pull requests use present tense, describe what and why instead of how, use the game developer's own terms, and keep prose direct.
Comments say what, never how: one line, only where a name cannot say it.

## Workspace and engineering rules

- Work in your own topic branch and worktree; never edit a shared `main` or `enhanced` checkout
  as a workspace.
- Retail game fixes go to `bof3-decomp` `main` as a pull request first, then sync through
  `enhanced` into Enhanced and Classic. Mods target Enhanced; pack sources live in
  `bof3-modpacks` and releases in `bof3-mods`.
- Keep boundaries explicit, interfaces shallow, and modules small and cohesive; make
  subsystems composable and replaceable at named seams. Use explicit state machines/data
  tables for lifecycle, validate extension points, use simple domain names without
  unnecessary `Bof3`/`BOF3_` prefixes, and test observable behavior deterministically.
