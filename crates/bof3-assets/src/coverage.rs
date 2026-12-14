//! Round-trip coverage: how much of the disc's EMI content exports and imports to its own bytes.
//!
//! For each type, the line counts the entries of that type on the disc and the bytes they hold, and the part of them
//! that round trips through the type's own format. A type with no round trip here reports zero, and [`has_round_trip`]
//! says which types those are. The text line counts the entries that hold game strings, outside message tables and
//! inside them. The `ETC/GAME.EMI` tables are counted one table at a time.

use std::collections::BTreeMap;
use std::path::Path;

pub mod reconcile;
pub mod source;
use source::Source;

use bof3_catalog::ledger::Ledger;
use bof3_emi::verify::Container;
use bof3_emi::{Archive, Entry};
use bof3_formats::game_tables::TABLES;
use bof3_formats::registry::RoundTrip;
use bof3_formats::{Format, classify, vab};
use psx_cd::Image;

use crate::error::Result;
use crate::types::AssetType;
use bof3_formats::message::table;
use bof3_formats::text::{discover, strings};

/// The disc path of the fixed game tables, whose eight tables are the data-table entries.
const GAME_TABLES_SOURCE: &str = "BIN/ETC/GAME.EMI";
/// The slot of the fixed game tables in that archive.
const GAME_TABLES_SLOT: usize = 0;
/// The disc path of the playable characters' base-stat records, and their slot in that archive.
const CHARACTERS_SOURCE: &str = "BIN/ETC/START.EMI";
const CHARACTERS_SLOT: usize = 8;

/// One line: the entries and bytes on the disc, and the part that round trips.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Line {
    pub entries: usize,
    pub bytes: u64,
    pub both_entries: usize,
    pub both_bytes: u64,
}

impl Line {
    fn count(&mut self, bytes: u64, both: bool) {
        self.count_part(bytes, if both { bytes } else { 0 }, both);
    }

    /// Counts one entry of `bytes` bytes, of which `both_bytes` round trip. `both` says whether the entry counts.
    fn count_part(&mut self, bytes: u64, both_bytes: u64, both: bool) {
        self.entries += 1;
        self.bytes += bytes;
        self.both_bytes += both_bytes;
        if both {
            self.both_entries += 1;
        }
    }
}

/// The lines of a disc: one per type that has entries, the text line, and the palette line of the character sprites.
#[derive(Debug, Default)]
pub struct Report {
    pub types: BTreeMap<AssetType, Line>,
    pub text: Line,
    /// The palette tables of the character sprites, against their decoded bytes. The node data is not decoded.
    pub palettes: Line,
}

/// Whether the type has a round trip in this module. The other types report their entries with zero round-tripped.
pub fn has_round_trip(asset_type: AssetType) -> bool {
    matches!(asset_type, AssetType::AreaMessage | AssetType::AreaEncounters | AssetType::DataTable | AssetType::Text)
        || Format::ALL.iter().any(|format| AssetType::of_format(*format) == asset_type && !matches!(format.describe().round_trip, RoundTrip::None))
}

/// Measures the round trips of every EMI entry on the disc at `image`.
pub fn run(image: &Path) -> Result<Report> {
    let mut disc = Image::open(image)?;
    let mut report = Report::default();
    for file in disc.entries()? {
        let is_emi = file.path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("EMI"));
        if file.is_directory || file.is_xa || !is_emi {
            continue;
        }
        let source = file.path.display().to_string();
        let container = disc.read_file(&file)?;
        check_archive(&mut report, &source, &container)?;
    }
    Ok(report)
}

/// The entry ledger of an extracted disc, ordered by relative path and slot.
pub fn ledger(source: &dyn Source) -> Result<Ledger> {
    let mut paths = source.files()?;
    paths.retain(|name| Path::new(name).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("emi")));
    if paths.is_empty() {
        return Err(crate::Error::Job("disc holds no EMI archives".into()));
    }

    paths.sort();
    if let Some(pair) = paths.windows(2).find(|pair| pair[0] == pair[1]) {
        return Err(crate::Error::Job(format!("duplicate archive {}", pair[0])));
    }
    let mut ledger = Ledger::default();
    for label in paths {
        let bytes = source.read(&label)?;
        let mut container = Container::default();
        let archive = container.check(&label, &bytes).ok_or_else(|| crate::Error::Job(container.failures.remove(0)))?;
        let banks = check_banks(&archive, &bytes);
        ledger
            .record(&label, &archive, &bytes, container.failures.is_empty(), |index, format, payload| format_round_trips(format, &archive.entries()[index], payload, index, &banks))
            .map_err(crate::Error::Job)?;
    }
    Ok(ledger)
}

/// Measures the round trips of every entry in one EMI container.
pub fn check_archive(report: &mut Report, source: &str, container: &[u8]) -> Result<()> {
    let Ok(archive) = Archive::parse(container) else { return Ok(()) };
    let banks = check_banks(&archive, container);
    for (index, entry) in archive.entries().iter().enumerate() {
        let payload = archive.payload(container, index)?;
        let format = classify(entry, payload);
        let both = format_round_trips(format, entry, payload, index, &banks);
        report.types.entry(AssetType::of_format(format)).or_default().count(payload.len() as u64, both);
        if strings::holds_text(entry)
            && let Some(text) = text_round_trips(entry, payload)
        {
            report.text.count(payload.len() as u64, text);
        }
        if matches!(format, Format::CharacterSpritesLz77 | Format::CharacterSprites) {
            palettes(report, format, payload);
        }
        if source == GAME_TABLES_SOURCE && index == GAME_TABLES_SLOT {
            game_tables(report, payload)?;
        }
        if source == CHARACTERS_SOURCE && index == CHARACTERS_SLOT {
            characters(report, payload);
        }
    }
    Ok(())
}

/// Whether an entry of this format exports and imports to its own bytes. Formats without a round trip are `false`.
fn format_round_trips(format: Format, entry: &Entry, payload: &[u8], index: usize, banks: &BTreeMap<usize, bool>) -> bool {
    match format.describe().round_trip {
        RoundTrip::Payload(check) => check(entry, payload).is_ok(),
        RoundTrip::Bank => banks.get(&index).copied().unwrap_or(false),
        RoundTrip::None => match format {
            Format::AreaMessageTable => table_round_trips(payload),
            Format::AreaEncounterTable => bof3_formats::encounter::open::export(payload).and_then(|json| bof3_formats::encounter::open::import(&json, payload)).is_ok_and(|rebuilt| rebuilt == payload),
            _ => false,
        },
    }
}

/// Checks each VAB header/body pair in `archive` and maps both slot indices to their round-trip result.
fn check_banks(archive: &Archive, container: &[u8]) -> BTreeMap<usize, bool> {
    let mut results = BTreeMap::new();
    for (index, entry) in archive.entries().iter().enumerate() {
        if !vab::is_header(entry) {
            continue;
        }
        let ok = (|| -> bool {
            let Ok(header) = archive.payload(container, index) else { return false };
            let Ok(body_index) = bof3_emi::entry::vab_body_index(archive.entries(), index) else { return false };
            let Ok(body) = archive.payload(container, body_index) else { return false };
            vab::round_trip(header, body).is_ok()
        })();
        if let Ok(body_index) = bof3_emi::entry::vab_body_index(archive.entries(), index) {
            results.insert(body_index, ok);
        }
        results.insert(index, ok);
    }
    results
}

/// The palette tables of character sprites: the decoded bytes, and its palette tables when they export and import to
/// the decoded bytes. A container that is not in the palette layout is not counted.
fn palettes(report: &mut Report, format: Format, payload: &[u8]) {
    match format {
        Format::CharacterSpritesLz77 => {
            let Ok(decoded) = bof3_emi::lz77::decode(payload) else { return };
            palette_tables(report, &decoded);
        }
        Format::CharacterSprites => palette_tables(report, payload),
        _ => (),
    }
}

fn palette_tables(report: &mut Report, decoded: &[u8]) {
    let Ok(sprites) = bof3_formats::sprite::decode(decoded) else { return };
    let both = bof3_formats::sprite::export_palettes(decoded).and_then(|json| bof3_formats::sprite::import_palettes(&json, decoded)).is_ok_and(|rebuilt| rebuilt == decoded);
    let typed = if both { sprites.table_bytes() as u64 } else { 0 };
    report.palettes.count_part(decoded.len() as u64, typed, both);
}

fn table_round_trips(payload: &[u8]) -> bool {
    table::export(payload).and_then(|json| table::import(&json)).is_ok_and(|rebuilt| rebuilt == payload)
}

/// The text of an entry: `None` when it holds none, otherwise whether that text round trips.
fn text_round_trips(entry: &bof3_emi::Entry, payload: &[u8]) -> Option<bool> {
    if let Some(records) = discover::table_records(payload) {
        return (!records.is_empty()).then(|| table_round_trips(payload));
    }
    let base = strings::load_address(entry);
    if discover::strings(payload, base).is_empty() {
        return None;
    }
    Some(strings::export(payload, base).and_then(|json| strings::import(&json, payload)).is_ok_and(|rebuilt| rebuilt == payload))
}

/// Each record of the playable characters: its stored bytes, and whether the table's JSON reads back to them.
fn characters(report: &mut Report, payload: &[u8]) {
    let both = bof3_formats::characters::export(payload).and_then(|json| bof3_formats::characters::import(&json, payload)).is_ok_and(|rebuilt| rebuilt == payload);
    for _ in 0..bof3_formats::characters::CHARACTERS {
        report.types.entry(AssetType::DataTable).or_default().count(bof3_formats::characters::RECORD_BYTES as u64, both);
    }
}

/// Each fixed table of the game tables entry: its stored bytes, and whether its JSON reads back to them.
fn game_tables(report: &mut Report, payload: &[u8]) -> Result<()> {
    let files = bof3_formats::game_tables::open::files(payload)?;
    for table in TABLES {
        let start = table.archive_offset - bof3_formats::game_tables::PAYLOAD_START;
        let stored = &payload[start..start + table.count * table.record];
        let json = files.iter().find(|(name, _)| *name == table.name).map(|(_, json)| json.as_slice());
        let both = json.is_some_and(|json| bof3_formats::game_tables::open::import_in_payload(table.name, json, payload).is_ok_and(|rebuilt| rebuilt == stored));
        report.types.entry(AssetType::DataTable).or_default().count(stored.len() as u64, both);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bof3_emi::pack::{Payload, pack_payloads};

    #[test]
    fn ledger_rejects_duplicate_source_names() {
        struct Memory(Vec<String>);

        impl Source for Memory {
            fn files(&self) -> Result<Vec<String>> {
                Ok(self.0.clone())
            }

            fn read(&self, _: &str) -> Result<Vec<u8>> {
                Ok(pack_payloads(0, &[Payload { file_type: 8, ram_ptr: 0, bytes: &[1, 2, 3, 4] }])?)
            }
        }

        let mut source = Memory(vec!["A.EMI".into()]);
        assert!(ledger(&source).unwrap().entries[0].typed_decoded);
        source.0.push("A.EMI".into());
        assert!(ledger(&source).is_err());
    }

    #[test]
    fn has_round_trip_covers_all_codec_backed_types() {
        for expected in [
            AssetType::Texture,
            AssetType::Palette,
            AssetType::AudioBank,
            AssetType::AudioSequence,
            AssetType::AudioCues,
            AssetType::AreaMessage,
            AssetType::AreaScript,
            AssetType::BattleScript,
            AssetType::AreaActorDefs,
            AssetType::AreaEncounters,
            AssetType::AreaMap,
            AssetType::MagicScriptTable,
            AssetType::DataTable,
            AssetType::Text,
        ] {
            assert!(has_round_trip(expected), "{} should report round-trip coverage", expected.name());
        }
        for raw_only in [AssetType::Code, AssetType::Reserve, AssetType::Unknown, AssetType::Executable, AssetType::System] {
            assert!(!has_round_trip(raw_only), "{} should not report round-trip coverage", raw_only.name());
        }
    }

    #[test]
    fn check_archive_counts_round_trips_across_types() {
        // One CLUT block (type 0 in the palette arena band, 16-color row = 32 bytes) and one cue table (type 8, 4-byte record).
        let clut = vec![0x1Fu8; 32];
        let cue = vec![0x01u8, 0x02, 0x03, 0x04];
        let entries = [Payload { file_type: 0, ram_ptr: 0x8003_3800, bytes: &clut }, Payload { file_type: 8, ram_ptr: 0, bytes: &cue }];
        let container = pack_payloads(0, &entries).expect("pack synthetic archive");
        let mut report = Report::default();
        check_archive(&mut report, "BIN/TEST.EMI", &container).expect("synthetic archive");

        assert_eq!(report.types.get(&AssetType::Palette), Some(&Line { entries: 1, bytes: 32, both_entries: 1, both_bytes: 32 }));
        assert_eq!(report.types.get(&AssetType::AudioCues), Some(&Line { entries: 1, bytes: 4, both_entries: 1, both_bytes: 4 }));
    }
}
