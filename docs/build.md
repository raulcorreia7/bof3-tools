# Build and test

How to build `bof3` and `bof3-edit` from source and run the checks. For a ready-made binary, use a
[release archive](https://github.com/raulcorreia7/bof3-tools/releases) instead.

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

`make build` compiles the release workspace and links `bof3` and `bof3-edit` into `bin/`. To build
only the command-line tool:

```sh
cargo build --release --locked -p bof3
```

## Test and check

```sh
make check
```

`make check` runs `cargo fmt --all --check`, `cargo clippy` with warnings denied, `cargo deny check`,
`python3 tools/check-layers.py`, and the workspace test suite. Retail tests skip automatically when
no disc is configured. Retail tests and `make check-retail` are in
[CONTRIBUTING.md § Test data](../CONTRIBUTING.md#test-data).

Run `make help` to list all Makefile targets.
