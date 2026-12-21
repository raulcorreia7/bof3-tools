# Build and test

How to build `bof3`, `bof3-edit` and the `bof3-ffi` C11 library from source and run the checks. For
a ready-made binary, use a [release archive](https://github.com/raulcorreia7/bof3-tools/releases)
instead.

## Requirements

| Need | Version | Get it |
| --- | --- | --- |
| Rust (`rustup`, `cargo`) | 1.100 or later | [rustup.rs](https://rustup.rs); `rust-toolchain.toml` selects stable, and `rustup update stable` updates it |
| Git, GNU make, a C compiler, `pkg-config` | any recent | your distribution's packages |
| `cargo-deny` | any | `cargo install cargo-deny --locked` (needed for `make check` only) |
| System libraries | Linux only | listed below |
| The disc | US release, serial SLUS-00422 | your own dump: a Redump-verified CUE sheet and its two BIN tracks in one folder |

Linux system libraries for `bof3-edit` (`make build` builds both tools; `cargo build -p bof3`
builds the `bof3` CLI with only a C compiler):

| Distribution | Packages |
| --- | --- |
| Debian, Ubuntu | `build-essential pkg-config libasound2-dev libfontconfig1-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libvulkan-dev` |
| Arch | `base-devel alsa-lib fontconfig wayland libxkbcommon libxkbcommon-x11 libxcb vulkan-icd-loader` |

`bof3-edit` renders with [gpui](https://crates.io/crates/gpui) and needs a Vulkan driver at run
time. Run `make doctor` to check which host tools are installed, or `make setup` to fetch locked
dependencies and install `cargo-deny`.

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
See [Crates § bof3-ffi](crates.md#bof3-ffi) for the 64-symbol ABI surface and ownership rules.

## Test and check

```sh
make check
```

`make check` runs `cargo fmt --all --check`, `cargo clippy` with warnings denied, `cargo deny check`,
`python3 tools/check-layers.py`, and the workspace test suite (including `cargo test --locked -p
bof3-ffi`, which compiles and runs the strict C11 smoke test, checks C++11 header compatibility, and
exercises the shared library via Python `ctypes`). Retail tests skip automatically when no disc is
configured. Retail tests and `make check-retail` are in
[CONTRIBUTING.md § Test data](../CONTRIBUTING.md#test-data).

Run `make help` to list all Makefile targets.
