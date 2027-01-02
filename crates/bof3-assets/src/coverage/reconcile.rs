// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Reconciliation of extracted entries with the original disc inventory.

use std::collections::BTreeMap;
use std::path::Path;

use bof3_catalog::ledger::{Ledger, Placement};
use bof3_catalog::spans::{self, Owner, Span};
use psx_cd::checksum::sha256_hex;
use serde::Serialize;

use super::source::{Disc, Source};
use crate::types::AssetType;
use crate::{Error, Result};

/// Each slot refers to its position in the path-sorted file inventory.
#[derive(Serialize)]
pub struct File {
    pub slot: usize,
    pub path: String,
    pub lba: u32,
    pub sha256: String,
    pub spans: Vec<Span>,
}

/// File ranges and separate audio track sizes for one disc revision.
#[derive(Serialize)]
pub struct Inventory<'a> {
    #[serde(flatten)]
    pub ledger: &'a Ledger,
    pub inventory_sha256: String,
    pub files: Vec<File>,
    pub audio_track_bytes: BTreeMap<u8, u64>,
}

/// Rejects missing or extra archives, changed bytes and gaps in the ownership of a file.
pub fn run<'a>(root: &dyn Source, image: &Path, ledger: &'a Ledger) -> Result<Inventory<'a>> {
    let disc = Disc::open(image)?;
    let mut rows: BTreeMap<&str, Vec<&Placement>> = BTreeMap::new();
    for row in &ledger.entries {
        rows.entry(&row.archive).or_default().push(row);
    }

    let mut files = Vec::new();
    for (slot, (path, entry)) in disc.files.iter().enumerate() {
        let bytes = disc.read(path)?;
        let placements = rows.remove(path.as_str()).unwrap_or_default();
        let spans = if path.to_ascii_uppercase().ends_with(".EMI") {
            spans::reconcile(path, &bytes, &placements)?
        } else {
            let owner = match crate::extract::file_types(path) {
                [AssetType::Executable | AssetType::System] => Owner::Boot,
                [AssetType::Video, AssetType::XaAudio] => Owner::Stream,
                _ => return Err(Error::Job(format!("{path}: unaccounted disc file"))),
            };
            vec![Span { start: 0, end: bytes.len() as u64, owner }]
        };
        if root.read(path)? != bytes {
            return Err(Error::Job(format!("{path}: extracted bytes differ from the image")));
        }
        files.push(File { slot, path: path.clone(), lba: entry.lba, sha256: sha256_hex(&bytes), spans });
    }
    if let Some((path, _)) = rows.first_key_value() {
        return Err(Error::Job(format!("{path}: archive absent from image")));
    }
    let mut manifest = Vec::new();
    for file in &files {
        manifest.extend(file.path.as_bytes());
        manifest.push(0);
        manifest.extend(file.sha256.as_bytes());
    }
    Ok(Inventory { ledger, inventory_sha256: sha256_hex(&manifest), files, audio_track_bytes: disc.audio_bytes })
}
