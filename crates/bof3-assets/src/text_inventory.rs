// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Text sources on the US disc. Counts refer to stored records, so slots that share a message count once.

use std::{collections::BTreeMap, fs, path::Path};

use bof3_emi::Archive;
use bof3_formats::message::table;
use bof3_formats::text::tokens::Form;
use bof3_formats::text::{known, source::Payload, strings};
use bof3_formats::{Format, characters, classify, game_tables};
use psx_cd::checksum::sha256_hex;
use serde::Serialize;

use crate::{Error, Result};

/// Verified table counts and recognized artwork for one disc.
#[derive(Serialize)]
pub struct Inventory {
    pub codec_version: u32,
    /// The assumed decoding profile. Archive discovery cannot verify the disc revision.
    pub revision: &'static str,
    pub revision_verified: bool,
    pub archives: usize,
    pub tables: Vec<Summary>,
    pub textures: Vec<Artwork>,
    pub unclassified_textures: usize,
}

/// A family in one EMI entry with its control and unknown byte frequencies.
#[derive(Serialize)]
pub struct Summary {
    pub archive: String,
    pub entry: usize,
    pub family: &'static str,
    pub encoding: &'static str,
    pub evidence: &'static str,
    pub records: usize,
    pub padding_bytes: usize,
    pub controls: BTreeMap<String, usize>,
}

/// A recognized sheet of baked labels, identified by payload digest.
#[derive(Serialize)]
pub struct Artwork {
    pub archive: String,
    pub entry: usize,
    pub sheet: &'static str,
    pub sha256: String,
}

struct Record {
    family: &'static str,
    form: Form,
    evidence: &'static str,
    offset: usize,
    length: usize,
}

impl Record {
    fn bytes<'a>(&self, payload: &'a [u8]) -> &'a [u8] {
        &payload[self.offset..self.offset + self.length]
    }
}

/// Source of EMI bytes under disc-relative paths with forward slashes.
pub trait Source {
    /// Names of available EMI archives.
    fn archives(&self) -> Result<Vec<String>>;
    /// Original bytes of an archive returned by [`Self::archives`].
    fn read(&self, archive: &str) -> Result<Vec<u8>>;
}

/// An extracted disc rooted at the directory containing BIN.
pub struct Directory<'a>(pub &'a Path);

impl Source for Directory<'_> {
    fn archives(&self) -> Result<Vec<String>> {
        let mut paths = Vec::new();
        super::archives_under(&self.0.join("BIN"), &mut paths)?;
        Ok(paths.iter().map(|path| super::source_of(self.0, path)).collect())
    }

    fn read(&self, archive: &str) -> Result<Vec<u8>> {
        if !archive.starts_with("BIN/") || archive.contains('\\') || archive.split('/').any(|part| matches!(part, "" | "." | "..")) {
            return Err(Error::Job(format!("invalid archive path {archive:?}")));
        }
        Ok(fs::read(self.0.join(archive))?)
    }
}

/// A payload-free inventory in disc path, entry and family order.
pub fn inventory(disc: &Path) -> Result<Inventory> {
    verify(&Directory(disc))
}

/// Validates each record against its original bytes before counting it.
pub fn verify(source: &dyn Source) -> Result<Inventory> {
    let mut paths = source.archives()?;
    if paths.is_empty() {
        return Err(Error::Job("no EMI archives under BIN".into()));
    }
    paths.sort();
    let mut inventory =
        Inventory { codec_version: Form::VERSION, revision: "SLUS-00422", revision_verified: false, archives: paths.len(), tables: Vec::new(), textures: Vec::new(), unclassified_textures: 0 };
    for path in paths {
        let bytes = source.read(&path)?;
        inventory.archive(&path, &bytes).map_err(|error| Error::Job(format!("{path}: {error}")))?;
    }
    Ok(inventory)
}

impl Inventory {
    fn archive(&mut self, archive: &str, bytes: &[u8]) -> Result<()> {
        let emi = Archive::parse(bytes)?;
        for (slot, entry) in emi.entries().iter().enumerate() {
            let payload = emi.payload(bytes, slot)?;
            if entry.file_type == 3 {
                self.artwork(archive, slot, payload);
                continue;
            }
            if !strings::holds_text(entry) {
                continue;
            }
            let source = Payload { source: archive.into(), entry: slot, entry_offset: entry.offset, load: strings::load_address(entry), lba: None };
            let rows = records(&source, classify(entry, payload), payload).map_err(|error| Error::Job(format!("entry {slot}: {error}")))?;
            self.tables.extend(summarize(&source, payload, &rows)?);
        }
        Ok(())
    }

    fn artwork(&mut self, archive: &str, entry: usize, payload: &[u8]) {
        let sha256 = sha256_hex(payload);
        let sheet = match sha256.as_str() {
            "e06a47cfcb16a85833ecc5b40ba7b9b82f0c82729a5d7fc946fc522960665c89" => "title-options",
            "d6a8ad127418dfeb2c8cb9f186d40941b47010ee75dd40e809473599ddf08c9e" => "status-labels",
            _ => {
                self.unclassified_textures += 1;
                return;
            }
        };
        self.textures.push(Artwork { archive: archive.into(), entry, sheet, sha256 });
    }
}

fn summarize(source: &Payload, payload: &[u8], rows: &[Record]) -> Result<Vec<Summary>> {
    let mut groups = BTreeMap::new();
    for row in rows {
        let summary = groups.entry((row.family, row.evidence, row.form.name())).or_insert_with(|| Summary {
            archive: source.source.clone(),
            entry: source.entry,
            family: row.family,
            evidence: row.evidence,
            encoding: row.form.name(),
            records: 0,
            padding_bytes: 0,
            controls: BTreeMap::new(),
        });
        summary.records += 1;
        let tokens = row.form.validate(row.bytes(payload)).map_err(|error| Error::Job(format!("entry {} {} at {:#x}: {error}", source.entry, row.family, row.offset)))?;
        let padding = row.form.padding(&tokens);
        summary.padding_bytes += padding;
        for tag in tokens[..tokens.len() - padding].iter().filter_map(|token| token.marker()) {
            *summary.controls.entry(tag).or_default() += 1;
        }
    }
    Ok(groups.into_values().collect())
}

fn records(source: &Payload, format: Format, payload: &[u8]) -> Result<Vec<Record>> {
    match format {
        Format::AreaMessageTable => messages(payload, 0, |_| "dialogue"),
        Format::SharedResourceTable => resources(payload, source.source.starts_with("BIN/ETC/")),
        Format::CodeImage if source.source == "BIN/SCENARIO/SCENA17.EMI" && source.entry == 0 => credits(payload),
        Format::CodeImage | Format::AreaEncounterTable => inline(source, format, payload),
        _ => Ok(Vec::new()),
    }
}

fn messages(payload: &[u8], base: usize, family: impl Fn(usize) -> &'static str) -> Result<Vec<Record>> {
    let parsed = table::parse(payload)?;
    let mut slots = vec![0; parsed.messages.len()];
    for (slot, index) in parsed.slots.iter().enumerate().rev() {
        if let Some(index) = index {
            slots[*index] = slot;
        }
    }
    let mut rows = Vec::new();
    let mut offset = base + 2 * parsed.slots.len();
    for (message, slot) in parsed.messages.iter().zip(slots) {
        rows.push(Record { family: family(slot), form: if base == 0 { Form::Dialogue } else { Form::Message }, evidence: "offset-table", offset, length: message.len() });
        offset += message.len();
    }
    Ok(rows)
}

fn resources(payload: &[u8], menu: bool) -> Result<Vec<Record>> {
    let [first, second] = bof3_formats::resources::offsets(payload)?;
    let mut rows = messages(&payload[first..second], first, |slot| {
        if !menu {
            return "battle";
        }
        match slot {
            69..=83 => "shop",
            125..=159 | 167..=185 => "system",
            273..=306 => "masters",
            _ => "menu",
        }
    })?;
    rows.extend(messages(&payload[second..], second, |slot| match slot {
        370..=387 => "genes",
        388..=405 => "gene-descriptions",
        _ => "descriptions",
    })?);
    Ok(rows)
}

fn credits(payload: &[u8]) -> Result<Vec<Record>> {
    let mut rows = Vec::new();
    let mut offset = 4;
    let block = payload.get(offset..0xb13).ok_or_else(|| Error::Job("short credit block".into()))?;
    for text in block.split_inclusive(|&byte| byte == 0) {
        if text.len() > 1 {
            rows.push(Record { family: "credits", form: Form::Ascii, evidence: "inline", offset, length: text.len() });
        }
        offset += text.len();
    }
    Ok(rows)
}

fn inline(source: &Payload, format: Format, payload: &[u8]) -> Result<Vec<Record>> {
    let known = known::strings(source, source.entry, format, payload);
    let mut exclude: Vec<_> = known.iter().map(known::Known::range).collect();
    let mut rows = Vec::new();
    for item in known {
        let length = match item.table {
            "characters" => characters::NAME_BYTES,
            "enemies" => 8,
            _ => game_tables::NAME_BYTES,
        };
        rows.push(Record { family: item.table, form: Form::Name, evidence: "fixed", offset: item.offset, length });
    }
    if format != Format::CodeImage {
        return Ok(rows);
    }
    if source.source == "BIN/ETC/SHOP.EMI" && source.entry == 0 {
        let offset = 0x98;
        let end = 0xd9;
        payload.get(offset..end).ok_or_else(|| Error::Job("short save title".into()))?;
        rows.push(Record { family: "save-title", form: Form::SaveTitle, evidence: "inline", offset, length: end - offset });
        exclude.push((offset, end));
    }
    let scan = strings::rows(payload, source.load, Some(source), &exclude)?;
    if !super::scan_holds_text(format, &scan) && rows.is_empty() {
        return Ok(rows);
    }
    let family = match source.source.as_str() {
        "BIN/ETC/SHOP.EMI" => "shop",
        "BIN/ETC/START.EMI" | "BIN/ETC/STATUS.EMI" => "menu",
        "BIN/ETC/SHISU.EMI" | "BIN/ETC/BATE.EMI" => "minigame",
        "BIN/ETC/SISYOU.EMI" => "masters",
        path if path.starts_with("BIN/BATTLE/") || path.starts_with("BIN/BOSS/") => "battle",
        _ => "other",
    };
    for item in scan {
        rows.push(Record { family, form: Form::Span, evidence: "scan", offset: item.origin.offset, length: item.length });
    }
    Ok(rows)
}
