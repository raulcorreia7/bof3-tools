# Build and test

How to build and check the unified 13-crate Rust workspace (`bof3`, `bof3-studio-core`,
`bof3-studio-schema`, `bof3-studio-wasm`, `bof3-edit`, `bof3-ffi`, and `bof3-openbof-ffi`). For a
ready-made binary, use a [release archive](https://github.com/raulcorreia7/bof3-tools/releases)
instead. PlayStation format, disc, audio, and machine crates (`psx-formats`, `psx-cd`, `psx-audio`,
`psx-machine`, `emi`, `bof3player`) are pulled from
[`bof3-player`](https://github.com/raulcorreia7/bof3-player).

## Requirements

| Need                                                 | Version                       | Get it                                                                                                      |
| ---------------------------------------------------- | ----------------------------- | ----------------------------------------------------------------------------------------------------------- |
| Rust (`rustup`, `cargo`)                             | 1.100 or later                | [rustup.rs](https://rustup.rs); `rust-toolchain.toml` selects stable, and `rustup update stable` updates it |
| `just`                                               | any recent                    | runs the recipes in [`justfile`](../justfile)                                                               |
| `blaze`                                              | any recent                    | fast workspace check (`blaze check` / `just dev`)                                                           |
| `cargo-nextest`                                      | any recent                    | runs workspace tests (`cargo nextest run --workspace` / `just test`)                                        |
| `cargo-deny`                                         | any                           | `cargo install cargo-deny --locked` (policy check: 4/4 OK)                                                  |
| Git, GNU make, a C compiler, `pkg-config`, `python3` | any recent                    | your distribution's packages                                                                                |
| `wasm32-unknown-unknown` target                      | optional                      | `rustup target add wasm32-unknown-unknown` for `bof3-studio-wasm`                                           |
| The disc                                             | US release, serial SLUS-00422 | your own dump: a Redump-verified CUE sheet and its two BIN tracks in one folder                             |

All binaries (`bof3`, `bof3-edit`) build headless with zero GPU, Vulkan, ALSA, or display-server
dependencies. Run `make doctor` to check which host tools the Makefile targets need, or `make setup`
to fetch locked dependencies and install `cargo-deny`.

Keep your disc dump outside Git.

## Build

```sh
git clone https://github.com/raulcorreia7/bof3-tools.git
cd bof3-tools
make build
```

`make build` compiles `bof3` and `bof3-edit` and links them into `bin/`. To build only the
command-line tool or the C11 FFI library:

```sh
cargo build --release --locked -p bof3
make build-ffi   # or: cargo build --release --locked -p bof3-ffi
```

Building `bof3-ffi` produces the shared and static libraries (`libbof3_ffi.so` and `libbof3_ffi.a`
on Linux, `.dylib`/`.a` on macOS, `.dll`/`.lib` on Windows) in `target/release/`, paired with the
C11/C++ header [`crates/bof3-ffi/include/bof3_tools.h`](../crates/bof3-ffi/include/bof3_tools.h).
See [Crates § bof3-ffi](crates.md#bof3-ffi) for the 64-symbol ABI surface and ownership rules, and
[Crates § bof3-openbof-ffi](crates.md#bof3-openbof-ffi) for the thin OpenBOF C11 ABI consumer
(linked only under `--features live-ffi` or `bof3 --features openbof-ffi`).

### Optional OpenBOF C++23 FFI discovery

The default `bof3` CLI is 100% C++-free. When building with `--features openbof-ffi` (which adds
`bof3 openbof-verify {memcard,emi,tim,vab}`) or testing `bof3-openbof-ffi --features live-ffi`:

- **Rust (`bof3-openbof-ffi/build.rs`)**: set `OPENBOF_FFI_DIR` to the directory containing
  `libopenbof_ffi.so` (`.dylib` on macOS, `openbof_ffi.lib` on Windows), for example
  `<openbof-ffi-build>/lib`. On Unix, `build.rs` embeds `-Wl,-rpath,$OPENBOF_FFI_DIR`.
- **CMake consumers**: install the `FFI` component from the OpenBOF FFI build and use
  `find_package(OpenBOFFFI)` to link the exported `OpenBOF::FFI` target (`share/cmake/OpenBOFFFI/`).
- **pkg-config consumers**: add `<prefix>/<libdir>/pkgconfig` to `PKG_CONFIG_PATH` and query
  `openbof_ffi` (`openbof_ffi.pc`).

See [`crates/bof3-openbof-ffi/README.md`](../crates/bof3-openbof-ffi/README.md) for parity coverage.

## Test and check

Run the full workspace gate with [`just`](../justfile):

```sh
just check
```

| Recipe                | Command                                                                                      | What it verifies                                                                                                                    |
| --------------------- | -------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| `just dev`            | `blaze check`                                                                                | Fast type and borrow check across all 13 crates                                                                                     |
| `just clippy`         | `cargo clippy --workspace --all-targets -- -D warnings`                                      | Lint check with warnings denied                                                                                                     |
| `just deny`           | `cargo deny --locked check`                                                                  | Advisories, bans, licenses and sources (4/4 OK; `[licenses.private] ignore = true` skips first-party `LicenseRef-MITNC-1.0` crates) |
| `just layers`         | `python3 tools/check-layers.py`                                                              | Crate layering boundaries (`layers ok`)                                                                                             |
| `just test`           | `cargo nextest run --workspace`                                                              | Workspace test suite (retail cases skip without a disc)                                                                             |
| `just ffi-parity`     | `OPENBOF_FFI_DIR=... BOF3_GOLDEN_DIR=... cargo test -p bof3-openbof-ffi --features live-ffi` | Differential parity against live C++23 `libopenbof_ffi.so`                                                                          |
| `just cli-ffi-verify` | `OPENBOF_FFI_DIR=... BOF3_GOLDEN_DIR=... cargo test -p bof3 --features openbof-ffi`          | CLI `openbof-verify` integration tests against live `libopenbof_ffi.so`                                                             |

`just ffi-parity` and `just cli-ffi-verify` take positional `<ffi_dir> <golden_dir>` arguments
pointing at the directory containing `libopenbof_ffi.so` and the golden fixtures directory. See
[Crates § bof3-openbof-ffi](crates.md#bof3-openbof-ffi) for what the parity suite compares.

`make check` runs the equivalent Make gate (`cargo fmt --all --check`, `cargo clippy`,
`cargo deny check`, `python3 tools/check-layers.py` and the workspace tests with `--locked`),
including `cargo test --locked -p bof3-ffi`, which compiles and runs the strict C11 smoke test,
checks C++11 header compatibility and exercises the shared library via Python `ctypes`. Retail
tests skip automatically when no disc is configured. Retail tests and `make check-retail` are in
[CONTRIBUTING.md § Test data](../CONTRIBUTING.md#test-data).

Run `just --list` to list all `justfile` recipes, or `make help` to list all Makefile targets.
