# CI runners

CI prefers self-hosted Linux x64 runners selected through repository variables. GitHub-hosted
runners cover fork pull requests and owner runs when no self-hosted runner variable is set.

## Runner policy

- Repository-owner runs use `vars.SELF_HOSTED_LINUX_RUNNER` when set and otherwise fall back to
  `ubuntu-24.04`; arm64 release builds use `vars.SELF_HOSTED_LINUX_ARM64_RUNNER` or
  `ubuntu-24.04-arm`.
- Pull requests from forks run on `ubuntu-24.04` and never reach a self-hosted runner.
- Third-party actions stay pinned to a full commit SHA.

## Self-hosted environment

The self-hosted Linux x64 image provides a preinstalled Rust 1.100 toolchain with `rustfmt`,
`clippy` and `cargo-deny`, plus the system audio, Wayland, X11/XCB and Vulkan development libraries.
Workflows skip `apt-get`, `Swatinem/rust-cache`, `rustup` component installs and the `cargo-deny`
action on `runner.environment == 'self-hosted'`; the dependency job runs `cargo deny check`
directly. Persistent Cargo caches keep release builds warm.

The `msrv` job still installs the workspace `rust-version` with rustup so the minimum supported Rust
version is exercised as before.

## Release targets

`release.yml` builds `linux-x86_64` on `SELF_HOSTED_LINUX_RUNNER` or `ubuntu-24.04` and
`linux-aarch64` on `SELF_HOSTED_LINUX_ARM64_RUNNER` or `ubuntu-24.04-arm`. The draft release job
runs on `v*` tags after CI and both builds succeed; it is not gated on the runner variables
because each build falls back to GitHub-hosted when its variable is empty. Release notes come
from the matching `CHANGELOG.md` section, and every release publishes `SHA256SUMS.txt`.
