# CI runners

CI prefers self-hosted Linux x64 runners selected through repository variables. GitHub-hosted
runners cover fork pull requests and owner runs when no self-hosted runner variable is set.

## Runner policy

- Repository-owner runs use `vars.SELF_HOSTED_LINUX_RUNNER` when set and otherwise fall back to
  `ubuntu-26.04`. Linux ARM64 is not released.
- Pull requests from forks run on `ubuntu-26.04` and never reach a self-hosted runner.
- Third-party actions stay pinned to a full commit SHA.

## Self-hosted environment

The self-hosted Linux x64 image provides a preinstalled Rust 1.100.1 toolchain with `rustfmt`,
`clippy` and `cargo-deny`, plus ALSA development headers (`libasound2-dev`) and fast linkers.
Workflows skip `apt-get`, `Swatinem/rust-cache` and `rustup` component installs on
`runner.environment == 'self-hosted'`. The `dependencies` job runs `EmbarkStudios/cargo-deny-action`
on `ubuntu-26.04` when `Cargo.toml` or `Cargo.lock` changes (or outside pull requests). Persistent
Cargo caches keep release builds warm.

## Release targets

`release.yml` builds `linux-x86_64` (on `SELF_HOSTED_LINUX_RUNNER` or `ubuntu-24.04`),
`windows-x86_64` (`windows-latest`), and `macos-arm64` (`macos-latest`). The draft release job runs
on `v*` tags after CI and all platform builds succeed; it is not gated on the runner variable
because the Linux build falls back to GitHub-hosted when the variable is empty. Linux ARM64 is not
released. Release notes come from the matching `CHANGELOG.md` section, and every release publishes
`SHA256SUMS.txt`.
