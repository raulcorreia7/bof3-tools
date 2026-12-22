# Documentation index

Index of every documentation file, decision record, and repository guide in `bof3-tools`. When an
index entry disagrees with its target document or the code, the target and code win.

## Guides and references

| Document | Kind | Answers |
| --- | --- | --- |
| [cli.md](cli.md) | reference | `bof3` subcommands, flags, manifest packing contract, `extract-all`, `observe`, `text`, and `save` |
| [assets.md](assets.md) | reference | Extracted asset tree, raw vs modern modes, `assets.jsonl`, text output, Psy-Q files, and round-trip coverage |
| [cook.md](cook.md) | reference | Offline `bof3_assets::cook` binary and JSON formats (`image.idx`, `image.tex`, `placement.json`, `sprite.json`) |
| [editor.md](editor.md) | descriptive | `bof3-edit` views, game catalog rules, per-format edit/round-trip coverage, and observed draw routes |
| [crates.md](crates.md) | reference | All 17 workspace crates, `bof3-ffi` C11 ABI (64 symbols), and `bof3-openbof-ffi` consumer |
| [build.md](build.md) | runbook | Requirements, Linux system packages, build targets, optional FFI discovery, `just` recipes, and Make checks |
| [ci.md](ci.md) | descriptive | CI runner policy, self-hosted environment details, and `linux-x86_64` release targets |

## Architecture decision records

Accepted ADRs are immutable historical records; supersede them with new dated entries rather than
rewriting old decisions.

| ADR | Status | Topic |
| --- | --- | --- |
| [0001-one-workspace-and-gpui.md](adr/0001-one-workspace-and-gpui.md) | accepted | Unified Cargo workspace, `gpui` for GUIs, vendored patches, and ignored RUSTSEC notices |
| [0002-self-contained-formats.md](adr/0002-self-contained-formats.md) | accepted | Self-contained `bof3-formats` module contract, registry, and independence rule |
| [0003-area-3d-rendering.md](adr/0003-area-3d-rendering.md) | accepted | Offscreen `psx-render` architecture with OpenGL ES 3.0 (`gles`) and software fallback |

## Top-level and crate docs

- [README.md](../README.md): project overview, modder quick start, and developer quick start.
- [AGENTS.md](../AGENTS.md): coding-agent routing, gates, invariants, and known limitations.
- [CONTRIBUTING.md](../CONTRIBUTING.md): setup, `BOF3_DISC_DIR` / `BOF3_DISC_IMAGE` retail test
  rules, commit format, and contribution rules.
- [SECURITY.md](../SECURITY.md): vulnerability reporting instructions.
- [CHANGELOG.md](../CHANGELOG.md): release notes consumed by `.github/workflows/release.yml`.
- [llms.txt](../llms.txt): compact inference-time index for LLMs and agents.
- [data/README.md](../data/README.md): provenance and editing rules for `data/bof3-names.json`.
- [crates/bof3-ffi/include/bof3_tools.h](../crates/bof3-ffi/include/bof3_tools.h): C11 ABI header
  (64 `BOF3_API` symbols).
- [crates/bof3-openbof-ffi/README.md](../crates/bof3-openbof-ffi/README.md): live parity test
  coverage and library discovery (`OPENBOF_FFI_DIR`, `PKG_CONFIG_PATH`).
- [crates/psx-machine/README.md](../crates/psx-machine/README.md): headless PlayStation model,
  rasterizer evidence, and `ps1-tests` comparison.
- [cli/bof3/README.md](../cli/bof3/README.md),
  [crates/bof3-assets/README.md](../crates/bof3-assets/README.md),
  [crates/bof3-emi/README.md](../crates/bof3-emi/README.md),
  [crates/bof3-ffi/README.md](../crates/bof3-ffi/README.md): short crate entry points.

## Known documentation gaps

- [crates.md](crates.md#bof3-openbof-ffi) states `ABI_VERSION = 1`, while
  `crates/bof3-openbof-ffi/src/lib.rs` defines `ABI_VERSION = 2`.
- [data/README.md](../data/README.md) and several crate READMEs (`crates/bof3player/README.md`,
  `crates/emi/README.md`, `crates/psx-audio/README.md`, `crates/psx-cd/README.md`,
  `crates/psx-formats/README.md`, `crates/psx-machine/README.md`) contain broken relative links to
  missing docs or single-level `../docs/crates.md` paths.
- `bof3player` CLI (`cli/bof3-player`) has no dedicated guide under `docs/`; inspect `--help` or
  `cli/bof3-player/src/cli/mod.rs`.
- `README.md` mentions AArch64 release archives, while [ci.md](ci.md) and
  `.github/workflows/release.yml` release `linux-x86_64` only.
