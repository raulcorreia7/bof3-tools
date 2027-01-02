# bof3-tools front door: cargo wrapped in the verbs every bof3 project shares.
# Needs GNU make and cargo. Cargo writes to target/; set CARGO_TARGET_DIR to move it.
# Release binaries are linked (or copied on Windows) into bin/.

.DELETE_ON_ERROR:
.DEFAULT_GOAL := help

BIN_DIR := bin
RELEASE_DIR := $(abspath $(or $(CARGO_TARGET_DIR),target))/release
BINS := bof3 bof3-edit
ARGS ?=

ifeq ($(OS),Windows_NT)
EXE := .exe
COPY_BIN = cp -f "$(RELEASE_DIR)/$$b$(EXE)" "$(BIN_DIR)/$$b$(EXE)"
else
EXE :=
UNAME_S := $(shell uname -s 2>/dev/null || echo unknown)
ifeq ($(UNAME_S),Linux)
ifeq ($(origin RUSTFLAGS),undefined)
FAST_LD_ARG := $(shell \
	for ld in wild mold lld; do \
		if printf 'int main(void){return 0;}\n' | $${CC:-cc} -x c - -fuse-ld=$$ld -o /dev/null 2>/dev/null; then \
			printf -- '-C link-arg=-fuse-ld=%s' "$$ld"; break; \
		elif [ "$$ld" = wild ] && printf 'int main(void){return 0;}\n' | $${CC:-cc} -x c - --ld-path=wild -o /dev/null 2>/dev/null; then \
			printf -- '-C link-arg=--ld-path=wild'; break; \
		fi; \
	done)
ifneq ($(FAST_LD_ARG),)
ifeq (,$(filter build build-% release,$(MAKECMDGOALS)))
export RUSTFLAGS := $(FAST_LD_ARG) -C split-debuginfo=unpacked
else
export RUSTFLAGS := $(FAST_LD_ARG)
endif
endif
endif
endif
COPY_BIN = ln -sf "$(RELEASE_DIR)/$$b$(EXE)" "$(BIN_DIR)/$$b$(EXE)"
endif

SCCACHE := $(shell command -v sccache 2>/dev/null || true)
ifneq ($(SCCACHE),)
export RUSTC_WRAPPER ?= $(SCCACHE)
endif
JOBS ?= $(BOF3_MAX_JOBS)
ifneq ($(JOBS),)
export CARGO_BUILD_JOBS ?= $(JOBS)
endif
NEXTEST := $(shell command -v cargo-nextest 2>/dev/null || true)
TEST_RUN := $(if $(NEXTEST),cargo nextest run,cargo test)
BLAZE := $(shell command -v blaze 2>/dev/null || true)
PYTHON := $(shell if command -v python3 >/dev/null 2>&1; then echo python3; elif command -v python >/dev/null 2>&1; then echo python; else echo python3; fi)

.PHONY: help setup doctor dev build build-ffi run-studio test test-retail check-retail \
  format format-check lint check-fast check clean distclean need-cargo need-deny

help: ## List the targets (default).
	@echo "bof3-tools: disc, archive and asset tools (cargo)"
	@awk -F':.*## ' '/^[a-z-]+:.*## /{printf "  %-14s %s\n", $$1, $$2}' $(MAKEFILE_LIST)
	@echo "Variables: CHECK=1 (format: verify only), ARGS='<args>' (run-studio), CARGO_TARGET_DIR=<dir> (cargo output), BOF3_DISC_DIR and BOF3_DISC_IMAGE (test-retail)."

need-cargo:
	@command -v cargo >/dev/null 2>&1 || { echo "make: cargo is missing. Install Rust: https://rustup.rs/" >&2; exit 1; }
need-deny: need-cargo
	@command -v cargo-deny >/dev/null 2>&1 || { echo "make: cargo-deny is missing. Run: make setup" >&2; exit 1; }

setup: need-cargo ## Install rustfmt/clippy if rustup is present, fetch locked deps, and install cargo-deny.
	@if command -v rustup >/dev/null 2>&1; then rustup component add rustfmt clippy; fi
	cargo fetch --locked
	@command -v cargo-deny >/dev/null 2>&1 || cargo install cargo-deny --locked

doctor: ## List required and optional host tools and report any missing requirement.
	@m=0; for t in cargo rustfmt cargo-clippy cargo-deny $(PYTHON); do \
	  if command -v $$t >/dev/null 2>&1; then printf '  ok       %s\n' $$t; else printf '  MISSING  %s\n' $$t; m=1; fi; done; \
	for t in cargo-nextest sccache just blaze; do \
	  if command -v $$t >/dev/null 2>&1; then printf '  ok       %s (optional)\n' $$t; else printf '  optional %s (not installed)\n' $$t; fi; done; \
	[ $$m = 0 ] || { echo "make: install the missing required tools (cargo-deny: make setup)" >&2; exit 1; }

dev: need-cargo ## Fast workspace check (blaze check if available, else cargo check).
	$(if $(BLAZE),blaze check,cargo check --workspace --locked --all-targets)

build: need-cargo ## Build the release tools (bof3 and bof3-edit) and place them in bin/.
	cargo build --release --locked --bin bof3 --bin bof3-edit
	@mkdir -p $(BIN_DIR)
	@for b in $(BINS); do $(COPY_BIN); done

build-ffi: need-cargo ## Build the release C11 FFI library (bof3-ffi).
	cargo build --release --locked -p bof3-ffi

run-studio: need-cargo ## Launch bof3-edit (pass args via ARGS='DISC_DIR PROJECT_DIR').
	cargo run --locked --bin bof3-edit -- $(ARGS)

test: need-cargo ## Run the workspace tests; retail tests skip without the disc.
	$(TEST_RUN) --workspace --locked

test-retail: need-cargo ## Run the tests with the retail disc required (BOF3_DISC_DIR, BOF3_DISC_IMAGE).
	@test -n "$$BOF3_DISC_DIR" -a -n "$$BOF3_DISC_IMAGE" || { echo "make: set BOF3_DISC_DIR (extracted disc) and BOF3_DISC_IMAGE (cue sheet)" >&2; exit 1; }
	BOF3_REQUIRE_RETAIL=1 $(TEST_RUN) --workspace --locked

check-retail: test-retail ## Alias for test-retail.

format: need-cargo ## Format with cargo fmt; CHECK=1 only verifies.
	cargo fmt --all $(if $(filter 1,$(CHECK)),--check)

format-check: ## Check formatting with cargo fmt without writing files.
	$(MAKE) format CHECK=1

lint: need-deny ## Run clippy with warnings denied, cargo deny and layer checks.
	cargo clippy --workspace --all-targets --locked -- -D warnings
	cargo deny --locked check
	$(PYTHON) tools/check-layers.py

check-fast: ## Fast gate: format check, workspace check, and layer check.
	$(MAKE) format CHECK=1
	$(MAKE) dev
	$(PYTHON) tools/check-layers.py

check: ## Full gate: format check, lint, and test.
	$(MAKE) format CHECK=1
	$(MAKE) lint
	$(MAKE) test

clean: ## Remove the bin/ entries and the release build.
	@for b in $(BINS); do rm -f "$(BIN_DIR)/$$b$(EXE)"; done
	@rmdir $(BIN_DIR) 2>/dev/null || true
	cargo clean --release

distclean: clean ## Also remove every cargo build output.
	cargo clean
