// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Coverage of each stored entry, keyed by disc path and slot.

use std::collections::BTreeMap;

use bof3_emi::Archive;
use bof3_formats::{Format, State, classify};
use psx_cd::checksum::sha256_hex;
use serde::Serialize;

use crate::error::{Error, Result};

/// Versioned coverage of a disc, with one row per archive entry.
#[derive(Serialize)]
pub struct Ledger {
    schema_version: u32,
    pub entries: Vec<Placement>,
    pub families: BTreeMap<&'static str, Totals>,
}

/// A stored payload, its classification and the checks that pass on it.
#[derive(Serialize)]
pub struct Placement {
    pub archive: String,
    pub index: usize,
    pub offset: u64,
    pub size: u32,
    pub sha256: String,
    pub family: &'static str,
    pub format: &'static str,
    pub raw_round_trip: bool,
    pub typed_decoded: bool,
    pub editable: bool,
    pub unknown: bool,
}

/// Counts within one asset family. Each flag counts entries independently.
#[derive(Default, Serialize)]
pub struct Totals {
    pub entries: usize,
    pub bytes: u64,
    pub raw_round_trip: usize,
    pub typed_decoded: usize,
    pub editable: usize,
    pub unknown: usize,
}

impl Default for Ledger {
    fn default() -> Self {
        Self { schema_version: 1, entries: Vec::new(), families: BTreeMap::new() }
    }
}

impl Ledger {
    /// Counts each placement once, even when several share a payload.
    pub fn record(&mut self, path: &str, archive: &Archive, bytes: &[u8], raw_round_trip: bool, decoded: impl Fn(usize, Format, &[u8]) -> bool) -> Result<()> {
        for (index, entry) in archive.entries().iter().enumerate() {
            let payload = archive.payload(bytes, index).map_err(|source| Error::Entry { archive: path.into(), index, source: source.into() })?;
            let format = classify(entry, payload);
            let family = format.describe().asset_type;
            let typed_decoded = decoded(index, format, payload);
            let editable = typed_decoded && has_import(format);
            let unknown = format.state() == State::Unknown;
            let totals = self.families.entry(family).or_default();
            totals.entries += 1;
            totals.bytes += u64::from(entry.size);
            totals.raw_round_trip += usize::from(raw_round_trip);
            totals.typed_decoded += usize::from(typed_decoded);
            totals.editable += usize::from(editable);
            totals.unknown += usize::from(unknown);
            self.entries.push(Placement {
                archive: path.to_owned(),
                index,
                offset: entry.offset,
                size: entry.size,
                sha256: sha256_hex(payload),
                family,
                format: format.name(),
                raw_round_trip,
                typed_decoded,
                editable,
                unknown,
            });
        }
        Ok(())
    }
}

fn has_import(format: Format) -> bool {
    matches!(
        format,
        Format::VramUpload
            | Format::Block
            | Format::VabHeader
            | Format::VabBody
            | Format::SepPackage
            | Format::AreaMessageTable
            | Format::AreaEncounterTable
            | Format::AreaMapBundle
            | Format::AreaScriptTable
            | Format::BattleScriptTable
            | Format::MagicScriptTable
            | Format::CharacterSprites
    )
}
