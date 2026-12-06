# Agent guide

bof3-tools extracts and rebuilds *Breath of Fire III* (PlayStation) disc images and EMI archives.
It is a Cargo workspace with one CLI, `bof3`, one editor, `bof3-edit`, and a C interface in `capi/` ([docs/c-api.md](docs/c-api.md)). Read [README.md](README.md) first, then
[CONTRIBUTING.md](CONTRIBUTING.md).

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
- Change only what the task names; report anything else it needs.
- Never amend, force-push or rewrite history. CI rejects a pull request title or body that breaks the [template](.github/PULL_REQUEST_TEMPLATE.md) or names a tool.

## Writing

Docs, comments, commit messages and pull requests follow the [project standard](https://github.com/raulcorreia7/bof3/blob/main/docs/standard.md#writing): present tense, what and why instead of how, in the game developer's own terms, and Orwell's six rules.
Comments say what, never how: one line, only where a name cannot say it ([standard](https://github.com/raulcorreia7/bof3/blob/main/docs/standard.md#comments)).
