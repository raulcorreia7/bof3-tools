# Contributing

Issues and pull requests are welcome. All contributions follow the
[code of conduct](CODE_OF_CONDUCT.md). Ask questions in
[Discussions](https://github.com/raulcorreia7/bof3-tools/discussions).

## Set up

Install the [requirements](docs/build.md#requirements), clone the repository and branch from
`main`.

## Checks

Run before every push:

```sh
make check
```

CI runs the same checks on Linux, checks the minimum supported Rust version (`rust-version` in `Cargo.toml`),
checks dependencies with `cargo deny` and builds the CLI. A pull request that changes only docs runs
the format check only.

## Test data

The tests use synthetic fixtures built in code. Cases that need the retail disc skip when it is
absent, so you can work on every crate without one. To run them, dump your own US disc
(Redump-verified CUE sheet and BIN tracks) and keep it outside Git.

Two variables name the retail data, for every crate:

| Variable          | Value                                                                  |
| ----------------- | ---------------------------------------------------------------------- |
| `BOF3_DISC_DIR`   | the extracted disc, the folder that holds `BIN/` (`bof3 disc extract`) |
| `BOF3_DISC_IMAGE` | the disc's `.cue` sheet                                                |

A retail test skips when its variable is unset and fails with the path when it is wrong. A skip
looks green, so a gate that must prove the retail results runs `make check-retail`, which sets
`BOF3_REQUIRE_RETAIL=1` so every skip fails.

Do not commit game data, disc images, extracted assets, game text or build output (`build/`, `target/`, `bin/`).

## Submit a change

1. Branch from `main` and keep each change focused.
2. Commit as `type(scope): subject`, imperative and lowercase, for example
   `fix(emi): reject a short header` or `docs(cli): add a pack example`.
3. Run `make check`, then push and open a pull request that describes the behavior and the checks.

Keep docs, comments and commit messages direct, in present tense, explaining what and why.

## Release cadence

Accumulate user-visible changes and cut substantial releases when a meaningful batch is ready.
Avoid one-change minor or patch releases unless urgent (security, data loss, or a critical
regression). Keep versions and changelogs coherent per repository.

## License

Contributions are under the repository's [MITNC-1.0 license](LICENSE). Do not submit code you
did not write or cannot license.

## Worktrees, branches, and engineering rules

- Work in your own topic branch and Git worktree (`git worktree add ../bof3-tools-<topic> -b <topic>`),
  not in a shared checkout of `main` or `enhanced`.
- Retail game fixes belong in `bof3-decomp` `main` via pull request first, then sync through
  `enhanced` into the ports. Mods target Enhanced; pack sources are in `bof3-modpacks` and
  releases in `bof3-mods`.
- Keep boundaries explicit, interfaces shallow, modules small and cohesive, and subsystems
  composable and replaceable at named seams. Use explicit state machines/data tables, validate
  extension points, use simple domain-facing names without unnecessary `Bof3`/`BOF3_` prefixes,
  and test observable behavior with small deterministic tests.
