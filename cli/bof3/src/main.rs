// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! `bof3`: the Breath of Fire III toolchain.
//!
//! Subcommands: `disc`, `emi` and `observe`, plus `assets`, `text` and `save` in the default build,
//! and `openbof-verify` with `--features openbof-ffi`.

#[cfg(feature = "assets")]
mod assets;
mod disc;
mod emi;
mod error;
#[cfg(feature = "assets")]
mod extract_all;
mod migrate;
mod observe;
#[cfg(feature = "openbof-ffi")]
mod openbof_verify;
#[cfg(feature = "assets")]
mod save;
#[cfg(feature = "assets")]
mod text;
mod update;

use std::process::ExitCode;

use clap::{CommandFactory, Parser, Subcommand};

/// The Breath of Fire III toolchain: disc, EMI, observe, and asset commands.
#[derive(Parser)]
#[command(name = "bof3", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Extract, checksum, verify and rebuild a PlayStation disc image.
    Disc(disc::DiscCli),
    /// List, extract, pack and inspect EMI archives.
    Emi(emi::EmiCli),
    /// Migrate legacy schema=1 packs or loose folders to deterministic schema=2 .zip or dev/.
    Migrate(migrate::Args),
    /// Run the disc on a route and record how the game draws each texture.
    Observe(observe::Options),
    /// Extract every disc asset, or convert one asset to and from its open form.
    #[cfg(feature = "assets")]
    Assets(assets::AssetsCli),
    /// Inspect and translate game text.
    #[cfg(feature = "assets")]
    #[command(subcommand)]
    Text(text::Command),
    /// List, show and edit the saves on a memory card image.
    #[cfg(feature = "assets")]
    #[command(subcommand)]
    Save(save::Command),
    /// Verify files against the live C++23 `openbof_ffi` shared library.
    #[cfg(feature = "openbof-ffi")]
    #[command(subcommand)]
    OpenbofVerify(openbof_verify::Command),
    /// Check for newer releases on the selected channel.
    #[command(subcommand)]
    Update(update::Command),
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let Some(command) = cli.command else {
        let _ = Cli::command().print_help();
        println!();
        return ExitCode::SUCCESS;
    };
    match command {
        Command::Disc(args) => exit("disc", disc::run(args)),
        Command::Emi(args) => exit("emi", emi::run(args)),
        Command::Migrate(args) => exit("migrate", migrate::run(args)),
        Command::Observe(args) => exit("observe", observe::run(args).map(|()| 0)),
        #[cfg(feature = "assets")]
        Command::Assets(args) => exit("assets", assets::run(args)),
        #[cfg(feature = "assets")]
        Command::Text(command) => exit("text", text::run(command)),
        #[cfg(feature = "assets")]
        Command::Save(command) => exit("save", save::run(command)),
        #[cfg(feature = "openbof-ffi")]
        Command::OpenbofVerify(command) => exit("openbof-verify", openbof_verify::run(command)),
        Command::Update(command) => exit("update", update::run(command)),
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
