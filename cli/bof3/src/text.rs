// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Local text sources and translations.

use std::path::PathBuf;

use bof3_assets::text::inventory;
use bof3_assets::{Error, Result};

#[derive(clap::Subcommand)]
pub enum Command {
    /// List text tables, controls and texture sheets on an extracted US disc as JSON.
    Inventory { disc: PathBuf },
}

pub fn run(command: Command) -> Result<i32> {
    match command {
        Command::Inventory { disc } => {
            let inventory = inventory::inventory(&disc)?;
            serde_json::to_writer_pretty(std::io::stdout().lock(), &inventory).map_err(Error::TextIndex)?;
            println!();
        }
    }
    Ok(0)
}
