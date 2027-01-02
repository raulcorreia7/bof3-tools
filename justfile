# Unified 13-crate Rust workspace recipes for bof3-tools.
# Cross-platform across Linux, macOS, and Windows.

set shell := ["sh", "-eu", "-c"]
set windows-shell := ["powershell.exe", "-NoLogo", "-Command"]

py := if os_family() == "windows" { "python" } else { "python3" }

# Show available recipes (default).
default: help

# List available recipes.
help:
    @just --justfile {{justfile()}} --list

# Check required and optional host tools.
doctor:
    @{{py}} -c "import shutil, sys; req = ['cargo', 'rustfmt', 'cargo-clippy', 'cargo-deny', 'python3' if sys.platform != 'win32' else 'python']; opt = ['cargo-nextest', 'sccache', 'just', 'blaze']; miss = [t for t in req if shutil.which(t) is None]; [print(f'  ok       {t}' if shutil.which(t) else f'  MISSING  {t}') for t in req]; [print(f'  ok       {t} (optional)' if shutil.which(t) else f'  optional {t} (not installed)') for t in opt]; sys.exit(1 if miss else 0)"

# Install rustfmt/clippy if rustup is present, fetch locked deps, and install cargo-deny.
setup:
    @{{py}} -c "import shutil, subprocess; shutil.which('rustup') and subprocess.check_call(['rustup', 'component', 'add', 'rustfmt', 'clippy'])"
    cargo fetch --locked
    @{{py}} -c "import shutil, subprocess; shutil.which('cargo-deny') or subprocess.check_call(['cargo', 'install', 'cargo-deny', '--locked'])"

# Fast workspace check (blaze check if available, else cargo check).
dev:
    @{{py}} -c "import shutil, subprocess; cmd = ['blaze', 'check'] if shutil.which('blaze') else ['cargo', 'check', '--workspace', '--all-targets', '--locked']; raise SystemExit(subprocess.call(cmd))"

# Build the release tools (bof3 and bof3-edit) and place them in bin/.
build:
    cargo build --release --locked --bin bof3 --bin bof3-edit
    @{{py}} -c "import os, shutil, sys; from pathlib import Path; ext = '.exe' if sys.platform == 'win32' else ''; rel = Path(os.environ.get('CARGO_TARGET_DIR', 'target')).resolve() / 'release'; out = Path('bin'); out.mkdir(parents=True, exist_ok=True); [((out / f'{b}{ext}').unlink(missing_ok=True), shutil.copy2(rel / f'{b}{ext}', out / f'{b}{ext}') if sys.platform == 'win32' else (out / f'{b}{ext}').symlink_to(rel / f'{b}{ext}')) for b in ('bof3', 'bof3-edit')]"

# Build the release C11 FFI library (bof3-ffi).
build-ffi:
    cargo build --release --locked -p bof3-ffi

# Launch bof3-edit (pass args after `just run-studio`).
run-studio *args:
    cargo run --locked --bin bof3-edit -- {{args}}

# Run workspace tests (prefers cargo-nextest when installed).
test:
    @{{py}} -c "import shutil, subprocess; cmd = ['cargo', 'nextest', 'run', '--workspace', '--locked'] if shutil.which('cargo-nextest') else ['cargo', 'test', '--workspace', '--locked']; raise SystemExit(subprocess.call(cmd))"

# Run tests with the retail disc required (BOF3_DISC_DIR, BOF3_DISC_IMAGE).
test-retail:
    @{{py}} -c "import os, shutil, subprocess, sys; d, img = os.environ.get('BOF3_DISC_DIR', ''), os.environ.get('BOF3_DISC_IMAGE', ''); (print('just: set BOF3_DISC_DIR and BOF3_DISC_IMAGE', file=sys.stderr), sys.exit(1)) if not (d and img) else None; env = dict(os.environ, BOF3_REQUIRE_RETAIL='1'); cmd = ['cargo', 'nextest', 'run', '--workspace', '--locked'] if shutil.which('cargo-nextest') else ['cargo', 'test', '--workspace', '--locked']; raise SystemExit(subprocess.call(cmd, env=env))"

# Alias for test-retail.
check-retail: test-retail

# Format workspace with cargo fmt (pass --check to verify only).
format *args:
    cargo fmt --all {{args}}

# Run Clippy across all workspace targets with warnings denied.
clippy:
    cargo clippy --workspace --all-targets --locked -- -D warnings

# Run cargo-deny policy checks (advisories, bans, licenses, sources).
deny:
    cargo deny --locked check

# Verify workspace crate layering boundaries.
layers:
    {{py}} tools/check-layers.py

# Run clippy, cargo-deny, and layer checks.
lint: clippy deny layers

# Run differential parity tests for bof3-openbof-ffi against a live C11 FFI library.
ffi-parity ffi_dir golden_dir:
    @{{py}} -c "import os, subprocess, sys; env = dict(os.environ, OPENBOF_FFI_DIR=sys.argv[1], BOF3_GOLDEN_DIR=sys.argv[2]); raise SystemExit(subprocess.call(['cargo', 'test', '-p', 'bof3-openbof-ffi', '--features', 'live-ffi'], env=env))" "{{ffi_dir}}" "{{golden_dir}}"

# Run CLI openbof-verify integration tests against a live C11 FFI library.
cli-ffi-verify ffi_dir golden_dir:
    @{{py}} -c "import os, subprocess, sys; env = dict(os.environ, OPENBOF_FFI_DIR=sys.argv[1], BOF3_GOLDEN_DIR=sys.argv[2]); raise SystemExit(subprocess.call(['cargo', 'test', '-p', 'bof3', '--features', 'openbof-ffi'], env=env))" "{{ffi_dir}}" "{{golden_dir}}"

# Fast gate: format check, workspace check, and layer check.
check-fast:
    cargo fmt --all --check
    @just --justfile {{justfile()}} dev
    @just --justfile {{justfile()}} layers

# Run the full workspace check suite.
check:
    cargo fmt --all --check
    @just --justfile {{justfile()}} lint
    @just --justfile {{justfile()}} test

# Remove bin/ entries and release build outputs.
clean:
    @{{py}} -c "import sys; from pathlib import Path; ext = '.exe' if sys.platform == 'win32' else ''; out = Path('bin'); [(out / f'{b}{ext}').unlink(missing_ok=True) for b in ('bof3', 'bof3-edit')]; out.exists() and not any(out.iterdir()) and out.rmdir()"
    cargo clean --release

# Remove bin/ entries and all cargo build outputs.
distclean: clean
    cargo clean
