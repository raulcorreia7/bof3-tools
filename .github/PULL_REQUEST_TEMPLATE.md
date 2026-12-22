<!-- Title: a conventional subject, such as `fix: ...` or `docs: ...`. -->

## What

<!-- One or two sentences in the present tense: what changes. -->

## Why

<!-- One sentence: why the change is needed. -->

## Usage and examples

<!-- Concrete CLI commands, inputs/outputs, or API snippets for user-facing changes. Write N/A if internal-only. -->

## Visual proof

<!-- Before/after screenshots, GIFs, or short clips for `bof3-edit` or `bof3player` UI/rendering changes. Write N/A otherwise. -->

## Verification and numbers

<!-- Exact commands run and empirical metrics (test counts, build/bench timings, binary sizes). -->

## Checks

- [ ] `make check` passes.
- [ ] `kacl-cli verify` passes when `CHANGELOG.md` changes.
- [ ] No private paths, game data, or disc assets are committed.
- [ ] `CHANGELOG.md` and docs are updated when behavior changes.
