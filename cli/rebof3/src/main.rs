// SPDX-License-Identifier: MIT
//! `bof3`: the Breath of Fire III toolchain.
//!
//! Subcommands: `disc`, `emi` and `observe`, plus `assets` in the default build. Each keeps
//! the flags and help of the command it replaced.

#[cfg(feature = "assets")]
mod assets;
mod disc;
mod emi;
#[cfg(feature = "assets")]
mod extract_all;
mod observe;

use std::env;
use std::ffi::OsString;
use std::process::ExitCode;

#[cfg(feature = "assets")]
const USAGE: &str = "\
bof3: the Breath of Fire III toolchain.

Usage: bof3 <COMMAND> [ARGS...]
       bof3 <COMMAND> --help

Commands:
  disc    extract, checksum, verify and rebuild a PlayStation disc image
  emi     list, extract, pack and inspect EMI archives
  assets  extract every disc asset, or convert one asset to and from its open form
  observe run the disc on a route and record how the game draws each texture

Options:
  -h, --help     print this text, or a command's own help
  -V, --version  print the version

Examples:
  bof3 disc extract -i \"Breath of Fire III (USA).cue\" -o build/disc
  bof3 emi list \"BIN/BGM/BGM000.EMI\"

Every command prints its purpose, every switch with its default, and runnable
examples: bof3 <COMMAND> --help, then bof3 <COMMAND> <VERB> --help.
";

#[cfg(not(feature = "assets"))]
const USAGE: &str = "\
bof3: disc and EMI tools for game setup.

Usage: bof3 <COMMAND> [ARGS...]

Commands:
  disc    extract, checksum, verify and rebuild a PlayStation disc image
  emi     list, extract, pack and inspect EMI archives
  observe run the disc on a route and record how the game draws each texture

Options:
  -h, --help     print this text
  -V, --version  print the version

Asset conversion requires the full build: cargo build --release -p rebof3 --features assets
Run bof3 <COMMAND> --help for command options.
";

fn main() -> ExitCode {
    let mut args = env::args_os();
    args.next();
    let Some(command) = args.next() else {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    };
    let rest = args.collect::<Vec<OsString>>();
    match command.to_str() {
        Some("disc") => exit("disc", disc::run(rest)),
        Some("emi") => exit("emi", emi::run(rest)),
        Some("observe") => exit("observe", observe::run(rest).map(|()| 0)),
        #[cfg(feature = "assets")]
        Some("assets") => exit("assets", assets::run(rest)),
        Some("-h" | "--help" | "help") => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some("-V" | "--version") => {
            println!("bof3 {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!(
                "bof3: unknown command {command:?}; run `bof3 --help` for the commands, or \
                 `bof3 <COMMAND> --help` for one command\n\n{USAGE}"
            );
            ExitCode::from(2)
        }
    }
}

/// Turns a subcommand's result into an exit code, printing errors under its command name.
fn exit<E: std::fmt::Display>(command: &str, result: Result<i32, E>) -> ExitCode {
    match result {
        Ok(code) => ExitCode::from(code as u8),
        Err(error) => {
            eprintln!("bof3 {command}: {error}");
            ExitCode::from(2)
        }
    }
}

/// Parses `args` into `T`; a parse error is clap's first line.
pub(crate) fn parse<T: clap::Parser>(args: &[OsString]) -> Result<T, String> {
    let command = T::command().no_binary_name(true).disable_help_flag(true).disable_version_flag(true).args_override_self(true);
    let usage = |error: clap::Error| {
        let text = error.to_string();
        let line = text.lines().next().unwrap_or_default();
        line.strip_prefix("error: ").unwrap_or(line).to_string()
    };
    T::from_arg_matches(&command.try_get_matches_from(args).map_err(usage)?).map_err(usage)
}
