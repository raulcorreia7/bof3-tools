# bof3-tools agent guide

`bof3-tools` extracts, inspects, edits, plays, and rebuilds US PlayStation Breath of Fire III
(`SLUS-00422`) disc images and EMI archives in a Rust workspace (edition 2024, MSRV 1.100,
MITNC-1.0, `publish = false`). Read [README.md](README.md), [docs/README.md](docs/README.md),
[docs/build.md](docs/build.md), and [CONTRIBUTING.md](CONTRIBUTING.md); crates live in [docs/crates.md](docs/crates.md).

## Scope and architecture

- `cli/bof3` (`bof3`): `disc`, `emi`, `observe`, plus `assets`, `text`, and `save` under default
  feature `assets`; `--features openbof-ffi` adds `openbof-verify` ([docs/cli.md](docs/cli.md),
  [docs/assets.md](docs/assets.md), [docs/cook.md](docs/cook.md)).
- Shared PlayStation format, disc, audio, and machine crates (`psx-formats`, `psx-cd`, `psx-audio`,
  `psx-machine`, `emi`, `bof3player`) are consumed via git revision pins from `bof3-player`.
- `cli/bof3-studio` (`bof3-studio`, binary `bof3-edit`): headless Axum HTTP + binary `B3FR`
  WebSocket Studio server (`bof3-edit serve --data-dir DIR`) and CLI asset pipeline
  ([docs/editor.md](docs/editor.md)).
- `crates/bof3-studio-core`, `crates/bof3-studio-schema`, `crates/bof3-studio-wasm`: Studio core,
  `ts-rs` schemas, `wasm32-unknown-unknown` cookers; persistent disc cache via OPFS
  `bof3-disc-cache/v1/manifest.json` (chunked streaming, zero-prompt `File.slice()` for Chrome, Firefox,
  Safari, Mobile), IndexedDB `bof3-web-handles` fallback, and remembered last-disc path in TOML.
- `crates/bof3-ffi`: C11 ABI (`cdylib`, `staticlib`, `rlib`) exporting `BOF3_API` symbols in
  [crates/bof3-ffi/include/bof3_tools.h](crates/bof3-ffi/include/bof3_tools.h); guard every entry
  point with `catch_unwind` and preserve opaque handle ownership and `bof3_free_bytes()` cleanup.
- `crates/bof3-openbof-ffi`: thin Rust consumer over external `openbof/ffi.h` (`ABI_VERSION = 2`)
  and `engine_editor_*` ABI v1; zero runtime `[dependencies]`, with `unsafe extern "C"` gated
  behind `--features live-ffi` ([crates/bof3-openbof-ffi/README.md](crates/bof3-openbof-ffi/README.md)).
- Layer rules (`python3 tools/check-layers.py`): no crate depends on an app (`bof3`, `bof3-studio`);
  no first-party crate pulls UI crates (`gpui`, `ratatui`, `cpal`); every first-party `.rs` file
  carries `// SPDX-License-Identifier: LicenseRef-MITNC-1.0`. Keep `bof3-formats` modules
  independent ([ADR 0002](docs/adr/0002-self-contained-formats.md)).

## Engineering and craft rules

- Follow fleet axes: Axis 1 C++23 engine, Axis 2 rendering and color, Axis 3 1:1 UI and game feel,
  Axis 4 Rust backends and CLI, Axis 5 web and previews, Axis 6 decomp, DevRoom, and QA.
- Fix root causes only: zero workarounds, slop, duplication, or symptom patches. Use shallow
  interfaces with deep implementations, strict SRP and OS/core separation, forward-declared
  interfaces with TUs, compact parameter structs, named constants/enums (zero magic numbers), obvious names (`zip`).
- Keep complexity low: CCN soft <=15 and hard <25. Prefer libraries and native tools first: Axum,
  Svelte, shadcn-svelte, Slang, SDL3, RmlUi, rg, fd, ast-grep, ripwire, mold/lld, ccache, and
  ninja. Prefer CLI switches over env vars; `--help` states purpose, switches, defaults, and
  runnable examples; errors name what failed and the next action.
- Apply aggressive zero-sprawl ablation: delete dead code, redundant scripts, wrapper tools, and
  low-value, tautological, or mock-heavy unit tests. Keep tests lean, fast, and behavioral; use
  synthetic fixtures only and never commit game data, disc images, extracted assets, or game text.
- **Instant tools pillar:** use mold/lld, ccache/sccache, ninja, yyjson, ankerl::unordered_dense, Wuffs,
  BLAKE3 (<100ms warm cook cache), Google Highway SIMD, blaze, cargo-nextest, rayon, memmap2, Svelte 5,
  Vite/esbuild, rg, fd, ast-grep, ripwire, dprint, ruff, uv, and OPFS random-access `File.slice()`; never
  ship slow custom or Python wrappers when a faster native library or tool exists.
- Keep 0-bug WASM builds (`-Wl,--fatal-warnings`) for browser cookers and preserve Studio/engine
  flags needed by scriptable DevRoom (`--dev-script`, `capture_all_spells`) automation. Preserve
  1:1 retail fidelity and subtle hue-faithful visual craft in `bof3-edit`/`psx-render`: real disc
  textures, unchanged authored palette colors; crystals (Chrysm veins, Plant 049 prism, Dauna
  Area 024 giant crystal, shards, Dragon Genes) use subtle, reactive, strictly hue-locked
  emissive glow and dielectric Fresnel sheen with hue angle delta <= 2 degrees (never flat
  zero-emission or green/white washout). The RmlUi UI port is entirely 1:1 in behavior, look,
  sound, and feel to all original BOF3 UI, HUD, and menus (navigation, cursor cadence, authentic
  SPU SFX, real disc textures, CLUTs, layout proportions), with modern capabilities cleanly
  layered on top: resolution-independent from 4:3 to 32:9 and 1280x800, accessible, moddable,
  flexible.
- Write present-tense prose in developer voice: sentence-case headings, one fact per home, zero em
  dashes, en dashes, or spaced double-hyphens. Formatting uses [rustfmt.toml](rustfmt.toml) and
  [dprint.json](dprint.json). `psx-render` GLES parity tests skip without an EGL display;
  software rasterization is the reference backend.

## Previewing changes and PR previews

- Run `make run-studio` or `bof3 studio` for local Studio previews from repository data or your
  own disc, or use `make preview` for the canonical local preview flow. Automated CI publishes a
  PR preview summary and artifact; run `make preview-pr PR=<N>` to reproduce it locally.
- Visual PR evidence lives in [bof3-previews](https://raulcorreia7.github.io/bof3-previews/) as
  pure data: `public/previews/site.json`, `public/previews/catalog.json`, and track manifests for
  `share.summary`, `share.og`, and `repro`, with zero code edits. Visual changes in `bof3-edit` or
  `psx-render` require matched proofs in `bof3-previews` (never `bof3-status`): compact `>= 1280x720`
  `+faststart` H.264/AAC MP4 (`<= 8 MB`, 6-12s) capturing the full narrative arc (Before: calm lead-in
  or telegraph; During: complete cast, action, and impact; After: damage numbers, hit-recoil, particle
  dissipation, camera or light settle) with original engine `--audio-out` audio only (no synthetic
  audio; `-an` only when genuinely silent), lossless WebP stills and 2x crops, and zero GIFs. Keep
  previews free of retail data, disc images, private repository or runner names, and local paths.

## Worktrees, verification, and PR hygiene

- Work in a topic branch and worktree outside `/tmp` (`../bof3-tools-<topic>`), set
  `git config --local core.fsmonitor false`, never edit shared `main`, remove after merge.
- Iterate with `blaze check`, `blaze test`, and `blaze build`; verify with `make check`
  (`cargo fmt --all --check`, clippy `-D warnings` across `--workspace --all-targets --locked`,
  `cargo deny --locked check`, `python3 tools/check-layers.py`, workspace tests) plus
  `cargo build --release` and `cargo test --release`. Docs-only PRs still pass `cargo fmt --all --check`
  and `python3 tools/check-layers.py`; CI runs on `ci` or `full-ci` labels.
- Retail tests skip when `BOF3_DISC_DIR` or `BOF3_DISC_IMAGE` is unset; run `make check-retail`
  with both set to fail on skips. Keep FFI headers and crate docs synced and the default `bof3` CLI
  free of C++ dependencies.
- Shift left with `ripwire --quality-delta`; prefer consolidated PRs, allow max-speed hotfixes only
  for urgent failures with immediate tests, and use independent visual and adversarial QA for
  visual and UI/UX checks.
- Author commits and PRs naturally as the repository owner: zero AI co-author trailers, zero
  em/en dashes, zero spaced double-hyphens, never amend or force-push shared history. Release tags
  (`v[0-9]*`) require matching versions in `cli/bof3/Cargo.toml` and `CHANGELOG.md`
  ([docs/ci.md](docs/ci.md)); public repositories keep private repository/runner names, local
  paths, and retail data out of code and PRs.
