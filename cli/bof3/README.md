# bof3 command line

The *Breath of Fire III* toolchain command line: one binary with `disc`, `emi`, `observe`,
`assets`, `text` and `save`. The subcommands parse arguments and print; the libraries hold the logic.

```sh
cargo build --release -p bof3   # the Cargo package; the binary is `bof3`
cargo test -p bof3
target/release/bof3 --help
```

Commands, flags and `extract-all` steps: [the bof3 command line](../../docs/cli.md).
