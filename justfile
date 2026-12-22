# Unified 17-crate Rust workspace recipes for bof3-tools.

set shell := ["bash", "-eu", "-o", "pipefail", "-c"]

# Show available recipes (default).
default: help

# List available recipes.
help:
    @just --justfile {{justfile()}} --list

# Fast workspace check via blaze.
dev:
    blaze check

# Run workspace tests with cargo-nextest.
test:
    cargo nextest run --workspace

# Run Clippy across all workspace targets with warnings denied.
clippy:
    cargo clippy --workspace --all-targets -- -D warnings

# Run cargo-deny policy checks (advisories, bans, licenses, sources).
deny:
    cargo deny check

# Verify workspace crate layering boundaries.
layers:
    python3 tools/check-layers.py

# Run differential parity tests for bof3-openbof-ffi against live libopenbof_ffi.so.
ffi-parity ffi_dir="../openbof3/build/linux-dev/lib" golden_dir="../fixtures/golden":
    OPENBOF_FFI_DIR="{{ffi_dir}}" BOF3_GOLDEN_DIR="{{golden_dir}}" cargo test -p bof3-openbof-ffi --features live-ffi

# Run CLI openbof-verify integration tests against live libopenbof_ffi.so.
cli-ffi-verify ffi_dir="../openbof3/build/linux-dev/lib" golden_dir="../fixtures/golden":
    OPENBOF_FFI_DIR="{{ffi_dir}}" BOF3_GOLDEN_DIR="{{golden_dir}}" cargo test -p bof3 --features openbof-ffi

# Run the full workspace check suite.
check: dev clippy deny layers test
