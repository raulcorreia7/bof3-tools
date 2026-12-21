# bof3-tools front door: cargo wrapped in the verbs every bof3 project shares. Needs GNU make and cargo.
# Cargo writes to target/; set CARGO_TARGET_DIR to move it. Release binaries are linked into bin/.

SHELL := bash
.SHELLFLAGS := -eu -o pipefail -c
.DELETE_ON_ERROR:
.DEFAULT_GOAL := help

BIN_DIR := bin
RELEASE_DIR := $(abspath $(or $(CARGO_TARGET_DIR),target))/release
BINS := bof3 bof3-edit
ifeq ($(origin RUSTFLAGS),undefined)
FAST_LD := $(shell if command -v mold >/dev/null 2>&1; then echo mold; elif command -v lld >/dev/null 2>&1; then echo lld; fi)
ifneq ($(FAST_LD),)
export RUSTFLAGS := -C link-arg=-fuse-ld=$(FAST_LD)
endif
endif
SCCACHE := $(shell command -v sccache 2>/dev/null || true)
ifneq ($(SCCACHE),)
export RUSTC_WRAPPER ?= $(SCCACHE)
endif
NEXTEST := $(shell command -v cargo-nextest 2>/dev/null || true)
TEST_RUN := $(if $(NEXTEST),cargo nextest run,cargo test)

.PHONY: help setup doctor build build-ffi check-retail test format lint check clean distclean need-cargo need-deny

help: ## List the targets (default).
	@echo "bof3-tools: disc, archive and asset tools (cargo)"
	@awk -F':.*## ' '/^[a-z-]+:.*## /{printf "  %-14s %s\n", $$1, $$2}' $(MAKEFILE_LIST)
	@echo "Variables: CHECK=1 (format: verify only), CARGO_TARGET_DIR=<dir> (cargo output), BOF3_DISC_DIR and BOF3_DISC_IMAGE (check-retail)."

need-cargo:
	@command -v cargo >/dev/null 2>&1 || { echo "make: cargo is missing. Install Rust: https://rustup.rs/" >&2; exit 1; }
need-deny: need-cargo
	@command -v cargo-deny >/dev/null 2>&1 || { echo "make: cargo-deny is missing. Run: make setup" >&2; exit 1; }

setup: need-cargo ## Fetch the locked dependencies and install cargo-deny when missing.
	cargo fetch --locked
	@command -v cargo-deny >/dev/null 2>&1 || cargo install cargo-deny --locked

doctor: ## List the host tools the targets need and which are missing.
	@m=0; for t in cargo rustfmt cargo-clippy cargo-deny python3; do \
	  if command -v $$t >/dev/null 2>&1; then printf '  ok       %s\n' $$t; else printf '  MISSING  %s\n' $$t; m=1; fi; done; \
	  [ $$m = 0 ] || { echo "make: install the missing tools (cargo-deny: make setup)" >&2; exit 1; }

build: need-cargo ## Build the release tools (bof3 and bof3-edit) and link them into bin/.
	cargo build --release --locked --bin bof3 --bin bof3-edit
	@mkdir -p $(BIN_DIR)
	@for b in $(BINS); do ln -sf "$(RELEASE_DIR)/$$b" "$(BIN_DIR)/$$b"; done

build-ffi: need-cargo ## Build the release C11 FFI library (bof3-ffi).
	cargo build --release --locked -p bof3-ffi

test: need-cargo ## Run the workspace tests; retail tests skip without the disc.
	$(TEST_RUN) --workspace --locked

format: need-cargo ## Format with cargo fmt; CHECK=1 only verifies.
	cargo fmt --all $(if $(filter 1,$(CHECK)),--check)

lint: need-deny ## Run clippy with warnings denied, cargo deny and the repository checks.
	cargo clippy --workspace --all-targets --locked -- -D warnings
	cargo deny check
	python3 tools/check-layers.py

check: ## The full gate: format check, lint and test.
	$(MAKE) format CHECK=1
	$(MAKE) lint
	$(MAKE) test

# The retail tests skip when their input is unset; here a skip is a failure.
check-retail: need-cargo ## Run the tests with the retail disc required (BOF3_DISC_DIR, BOF3_DISC_IMAGE).
	@test -n "$$BOF3_DISC_DIR" -a -n "$$BOF3_DISC_IMAGE" || { echo "make: set BOF3_DISC_DIR (extracted disc) and BOF3_DISC_IMAGE (cue sheet)" >&2; exit 1; }
	BOF3_REQUIRE_RETAIL=1 $(TEST_RUN) --workspace --locked

clean: ## Remove the bin/ links and the release build.
	@for b in $(BINS); do rm -f "$(BIN_DIR)/$$b"; done
	@rmdir $(BIN_DIR) 2>/dev/null || true
	cargo clean --release

distclean: clean ## Also remove every cargo build output.
	cargo clean
