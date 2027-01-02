// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! PS1 Memory Card (`.mcr`/`.mcd`/`.srm`) and Breath of Fire III save-slot decoder and editor.
//!
//! Handles the 128 KiB PlayStation memory card container (header block + 15 save blocks, 128-byte
//! frame XOR checksums, directory chain inspection, broken-sector table) and reuses
//! `bof3_formats::save` constants and 16-bit byte-sum verification (`+0x70`) for non-destructive
//! round-trip editing of party records, summary fields, and arbitrary `SaveData` flag bytes.

use std::path::Path;

use bof3_emi::text::codec::{name_field, name_text};
use bof3_formats::save as bof3_save;
use serde::{Deserialize, Serialize};

/// Bytes per PlayStation memory card frame (sector).
pub const SECTOR_SIZE: usize = 128;
/// Total frames on a 128 KiB memory card.
pub const SECTOR_COUNT: usize = bof3_save::CARD_BYTES / SECTOR_SIZE;
/// Usable save blocks on one memory card (blocks 1..=15).
pub const SLOT_COUNT: usize = 15;
/// Broken-sector list range inside block 0.
const BROKEN_FRAMES_BEGIN: usize = 16;
const BROKEN_FRAMES_END: usize = 36;
/// Mirror copy of the header frame in block 0.
const TEST_SECTOR_FRAME: usize = 63;
const NEXT_BLOCK_END: u16 = 0xFFFF;

const DIR_NAME_OFFSET: usize = 0x0A;
const DIR_NAME_LEN: usize = 20;
const DIR_SIZE_OFFSET: usize = 0x04;
const DIR_NEXT_OFFSET: usize = 0x08;
const DIR_COUNTRY_OFFSET: usize = 0x0A;

/// Verified `SaveData` offsets matching `bof3_formats::save`.
const CHECKSUM_OFFSET: usize = 0x70;
const RECORDS_OFFSET: usize = 0x90;
const SUMMARY_LEVEL_OFFSET: usize = 0xCA8;
const SUMMARY_EXP_OFFSET: usize = 0xCB0;

/// Verified offsets within each 0xA4-byte `Character` record.
const CHAR_NAME: usize = 0x00;
const CHAR_LEVEL: usize = 0x06;
const CHAR_EXP: usize = 0x08;
const CHAR_HP: usize = 0x14;
const CHAR_AP: usize = 0x16;
const CHAR_FATIGUE: usize = 0x1A;
const CHAR_MASTER: usize = 0x1B;
const CHAR_LIVE_STATS: usize = 0x1C;
const CHAR_BASE_STATS: usize = 0x3C;
const CHAR_MASTER_LEVEL: usize = 0x84;

/// Default editable `SaveData` offsets for optional state-summary inspection.
///
/// Callers can override these via [`FieldOffsets`] when inspecting custom save layouts.
pub const DEFAULT_ZENNY_OFFSET: usize = 0x5B0;
pub const DEFAULT_PLAYTIME_OFFSET: usize = 0x5B4;
pub const DEFAULT_AREA_ID_OFFSET: usize = 0x5B8;

/// Container format derived from filename extension.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CardFormat {
    Mcr,
    Mcd,
    Srm,
    Unknown,
}

impl CardFormat {
    pub fn detect(path: &Path) -> Self {
        match path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
            Some("mcr") => Self::Mcr,
            Some("mcd") => Self::Mcd,
            Some("srm") => Self::Srm,
            _ => Self::Unknown,
        }
    }

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Mcr => "mcr",
            Self::Mcd => "mcd",
            Self::Srm => "srm",
            Self::Unknown => "mcr",
        }
    }
}

/// Directory allocation state for one 8 KiB block (1..=15).
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockState {
    Free,
    InUseFirst,
    InUseMiddle,
    InUseLast,
    DeletedFirst,
    DeletedMiddle,
    DeletedLast,
    Reserved,
}

impl BlockState {
    fn from_raw(raw: u32) -> Self {
        match raw {
            0x51 => Self::InUseFirst,
            0x52 => Self::InUseMiddle,
            0x53 => Self::InUseLast,
            0xA0 => Self::Free,
            0xA1 => Self::DeletedFirst,
            0xA2 => Self::DeletedMiddle,
            0xA3 => Self::DeletedLast,
            _ => Self::Reserved,
        }
    }

    fn is_in_use(self) -> bool {
        matches!(self, Self::InUseFirst | Self::InUseMiddle | Self::InUseLast)
    }
}

/// Decoded PS1 directory entry for one of the 15 usable save blocks.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct DirectorySlot {
    pub block: usize,
    pub state: BlockState,
    pub state_raw: u32,
    pub byte_size: u32,
    pub next_block: u16,
    pub filename: String,
    pub country_code: String,
    pub checksum_valid: bool,
    pub stored_xor: u8,
    pub computed_xor: u8,
    pub is_bof3: bool,
    pub title: String,
}

/// Full inspection report for a 128 KiB PlayStation memory card image.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct MemoryCardReport {
    pub size_bytes: usize,
    pub header_magic_ok: bool,
    pub header_checksum_ok: bool,
    pub test_sector_matches: bool,
    pub used_blocks: usize,
    pub free_blocks: usize,
    pub bof3_slots: usize,
    pub broken_sector_entries: usize,
    pub slots: Vec<DirectorySlot>,
}

/// Editable character record snapshot decoded from a BoF3 save block.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CharacterSummary {
    pub index: usize,
    pub name: String,
    pub level: u8,
    pub exp: u32,
    pub hp: u16,
    pub ap: u16,
    pub fatigue: u8,
    pub master: u8,
    pub master_level: u8,
    pub base_stats: [u16; 6],
    pub live_stats: [u16; 6],
}

/// Byte offsets for optional editable summary fields inside `SaveData`.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct FieldOffsets {
    pub zenny: usize,
    pub playtime_frames: usize,
    pub area_id: usize,
}

impl Default for FieldOffsets {
    fn default() -> Self {
        Self { zenny: DEFAULT_ZENNY_OFFSET, playtime_frames: DEFAULT_PLAYTIME_OFFSET, area_id: DEFAULT_AREA_ID_OFFSET }
    }
}

/// Decoded BoF3 `SaveData` slot summary.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Bof3SaveSummary {
    pub block: usize,
    pub filename: String,
    pub stored_checksum: u16,
    pub computed_checksum: u16,
    pub checksum_valid: bool,
    pub summary_level: u8,
    pub summary_exp: u32,
    pub zenny: u32,
    pub playtime_frames: u32,
    pub area_id: u16,
    pub offsets: FieldOffsets,
    pub party: Vec<CharacterSummary>,
    pub flag_bytes_preview: Vec<u8>,
}

/// One byte-level flag override inside `SaveData`.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct FlagPatch {
    pub offset: usize,
    pub value: u8,
    #[serde(default)]
    pub mask: Option<u8>,
}

/// Partial character edit applied non-destructively to one party record.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct CharacterPatch {
    pub index: usize,
    pub name: Option<String>,
    pub level: Option<u8>,
    pub exp: Option<u32>,
    pub hp: Option<u16>,
    pub ap: Option<u16>,
    pub fatigue: Option<u8>,
    pub master: Option<u8>,
    pub master_level: Option<u8>,
    pub base_stats: Option<[u16; 6]>,
    pub live_stats: Option<[u16; 6]>,
}

/// Non-destructive patch targeting one BoF3 save slot.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Bof3SavePatch {
    pub summary_level: Option<u8>,
    pub summary_exp: Option<u32>,
    pub zenny: Option<u32>,
    pub playtime_frames: Option<u32>,
    pub area_id: Option<u16>,
    #[serde(default)]
    pub offsets: Option<FieldOffsets>,
    #[serde(default)]
    pub party: Vec<CharacterPatch>,
    #[serde(default)]
    pub flags: Vec<FlagPatch>,
    #[serde(default)]
    pub recalculate_checksums: bool,
}

/// Computes the PS1 XOR checksum across bytes `0..127` of a 128-byte memory card frame.
pub fn frame_checksum(frame: &[u8; SECTOR_SIZE]) -> u8 {
    frame[..SECTOR_SIZE - 1].iter().fold(0u8, |acc, &b| acc ^ b)
}

/// Updates byte `127` of a 128-byte frame with its computed XOR checksum.
pub fn seal_frame(frame: &mut [u8; SECTOR_SIZE]) {
    frame[SECTOR_SIZE - 1] = frame_checksum(frame);
}

/// Validates that `card` is 128 KiB, starts with `"MC"`, and has a valid header XOR checksum.
pub fn verify_card_header(card: &[u8]) -> bool {
    if card.len() != bof3_save::CARD_BYTES {
        return false;
    }
    let header: &[u8; SECTOR_SIZE] = card[..SECTOR_SIZE].try_into().expect("header frame");
    header[0] == b'M' && header[1] == b'C' && header[SECTOR_SIZE - 1] == frame_checksum(header)
}

/// Creates a newly formatted empty 128 KiB PlayStation memory card image.
pub fn formatted_card() -> Vec<u8> {
    let mut card = vec![0u8; bof3_save::CARD_BYTES];
    card[0] = b'M';
    card[1] = b'C';
    seal_frame(frame_mut(&mut card, 0));
    for block in 1..=SLOT_COUNT {
        let frame = frame_mut(&mut card, block);
        frame[0..4].copy_from_slice(&0xA0u32.to_le_bytes());
        frame[DIR_NEXT_OFFSET..DIR_NEXT_OFFSET + 2].copy_from_slice(&NEXT_BLOCK_END.to_le_bytes());
        seal_frame(frame);
    }
    for idx in BROKEN_FRAMES_BEGIN..BROKEN_FRAMES_END {
        let frame = frame_mut(&mut card, idx);
        frame[0..4].copy_from_slice(&u32::MAX.to_le_bytes());
        frame[DIR_NEXT_OFFSET..DIR_NEXT_OFFSET + 2].copy_from_slice(&NEXT_BLOCK_END.to_le_bytes());
        seal_frame(frame);
    }
    let header_copy = *frame_ref(&card, 0);
    *frame_mut(&mut card, TEST_SECTOR_FRAME) = header_copy;
    card
}

/// Writes a block into a memory card image with a properly sealed directory frame.
pub fn write_bof3_slot(card: &mut [u8], block: usize, filename: &str, payload: &[u8]) -> crate::Result<()> {
    check_card_and_block(card, block)?;
    if payload.len() != bof3_save::PAYLOAD_BYTES {
        return Err(crate::Error::Invalid(format!("BoF3 SaveData payload must be {} bytes, got {}", bof3_save::PAYLOAD_BYTES, payload.len())));
    }
    let name_bytes = filename.as_bytes();
    if name_bytes.len() > DIR_NAME_LEN {
        return Err(crate::Error::Invalid(format!("directory filename too long ({} > {DIR_NAME_LEN})", name_bytes.len())));
    }
    let dir = frame_mut(card, block);
    dir.fill(0);
    dir[0..4].copy_from_slice(&0x51u32.to_le_bytes());
    dir[DIR_SIZE_OFFSET..DIR_SIZE_OFFSET + 4].copy_from_slice(&(bof3_save::BLOCK_BYTES as u32).to_le_bytes());
    dir[DIR_NEXT_OFFSET..DIR_NEXT_OFFSET + 2].copy_from_slice(&NEXT_BLOCK_END.to_le_bytes());
    dir[DIR_NAME_OFFSET..DIR_NAME_OFFSET + name_bytes.len()].copy_from_slice(name_bytes);
    seal_frame(dir);

    let block_start = block * bof3_save::BLOCK_BYTES;
    card[block_start..block_start + 2].copy_from_slice(b"SC");
    card[block_start + 2] = 0x11;
    card[block_start + 3] = 1;
    let payload_dest = &mut card[block_start + bof3_save::PAYLOAD_OFFSET..][..bof3_save::PAYLOAD_BYTES];
    payload_dest.copy_from_slice(payload);
    let sum = bof3_save::checksum(payload_dest);
    payload_dest[CHECKSUM_OFFSET..CHECKSUM_OFFSET + 2].copy_from_slice(&sum.to_le_bytes());
    Ok(())
}

/// Inspects a 128 KiB PlayStation memory card image and reports all 15 directory blocks.
pub fn inspect_card(card: &[u8]) -> crate::Result<MemoryCardReport> {
    if card.len() != bof3_save::CARD_BYTES {
        return Err(crate::Error::Invalid(format!("invalid memory card size: expected {} bytes, got {}", bof3_save::CARD_BYTES, card.len())));
    }
    let header = frame_ref(card, 0);
    let header_magic_ok = header[0] == b'M' && header[1] == b'C';
    let header_checksum_ok = header[SECTOR_SIZE - 1] == frame_checksum(header);
    let test_sector_matches = frame_ref(card, TEST_SECTOR_FRAME) == header;
    let broken_sector_entries = (BROKEN_FRAMES_BEGIN..BROKEN_FRAMES_END).filter(|&i| u32_le(frame_ref(card, i), 0) != u32::MAX).count();

    let mut slots = Vec::with_capacity(SLOT_COUNT);
    let mut used_blocks = 0usize;
    let mut free_blocks = 0usize;
    let mut bof3_slots = 0usize;

    for block in 1..=SLOT_COUNT {
        let dir = frame_ref(card, block);
        let state_raw = u32_le(dir, 0);
        let state = BlockState::from_raw(state_raw);
        let computed_xor = frame_checksum(dir);
        let stored_xor = dir[SECTOR_SIZE - 1];
        let raw_name = &dir[DIR_NAME_OFFSET..DIR_NAME_OFFSET + DIR_NAME_LEN];
        let nul = raw_name.iter().position(|&b| b == 0).unwrap_or(raw_name.len());
        let name_slice = &raw_name[..nul];
        let filename = String::from_utf8_lossy(name_slice).into_owned();
        let country_code = String::from_utf8_lossy(&dir[DIR_COUNTRY_OFFSET..DIR_COUNTRY_OFFSET + 2]).into_owned();
        let is_bof3 = state == BlockState::InUseFirst && name_slice.starts_with(bof3_save::FILE_PREFIX);
        let title = if state.is_in_use() { read_slot_title(card, block) } else { String::new() };
        if state.is_in_use() {
            used_blocks += 1;
        } else if state == BlockState::Free {
            free_blocks += 1;
        }
        if is_bof3 {
            bof3_slots += 1;
        }
        slots.push(DirectorySlot {
            block,
            state,
            state_raw,
            byte_size: u32_le(dir, DIR_SIZE_OFFSET),
            next_block: u16_le(dir, DIR_NEXT_OFFSET),
            filename,
            country_code,
            checksum_valid: stored_xor == computed_xor,
            stored_xor,
            computed_xor,
            is_bof3,
            title,
        });
    }

    Ok(MemoryCardReport { size_bytes: card.len(), header_magic_ok, header_checksum_ok, test_sector_matches, used_blocks, free_blocks, bof3_slots, broken_sector_entries, slots })
}

/// Decodes one BoF3 save slot (`block` in `1..=15`) using `bof3_formats::save` offsets.
pub fn inspect_bof3_slot(card: &[u8], block: usize) -> crate::Result<Bof3SaveSummary> {
    inspect_bof3_slot_with_offsets(card, block, FieldOffsets::default())
}

/// Decodes one BoF3 save slot with explicit header offsets for zenny, playtime, and area id.
pub fn inspect_bof3_slot_with_offsets(card: &[u8], block: usize, offsets: FieldOffsets) -> crate::Result<Bof3SaveSummary> {
    check_card_and_block(card, block)?;
    let dir = frame_ref(card, block);
    let raw_name = &dir[DIR_NAME_OFFSET..DIR_NAME_OFFSET + DIR_NAME_LEN];
    let filename = String::from_utf8_lossy(&raw_name[..raw_name.iter().position(|&b| b == 0).unwrap_or(raw_name.len())]).into_owned();
    let payload = bof3_save::payload(card, block);
    let stored_checksum = bof3_save::stored_checksum(payload);
    let computed_checksum = bof3_save::checksum(payload);

    let mut party = Vec::with_capacity(bof3_save::CHARACTERS);
    for index in 0..bof3_save::CHARACTERS {
        let rec = &payload[RECORDS_OFFSET + index * bof3_save::RECORD_BYTES..][..bof3_save::RECORD_BYTES];
        let char_name = name_text(&rec[CHAR_NAME..CHAR_NAME + 5]);
        let level = rec[CHAR_LEVEL];
        if level == 0 && char_name.is_empty() {
            continue;
        }
        let base_stats = std::array::from_fn(|i| u16_le(rec, CHAR_BASE_STATS + i * 2));
        let live_stats = std::array::from_fn(|i| u16_le(rec, CHAR_LIVE_STATS + i * 2));
        party.push(CharacterSummary {
            index,
            name: char_name,
            level,
            exp: u32_le(rec, CHAR_EXP),
            hp: u16_le(rec, CHAR_HP),
            ap: u16_le(rec, CHAR_AP),
            fatigue: rec[CHAR_FATIGUE],
            master: rec[CHAR_MASTER],
            master_level: rec[CHAR_MASTER_LEVEL],
            base_stats,
            live_stats,
        });
    }

    let zenny = if offsets.zenny + 4 <= payload.len() { u32_le(payload, offsets.zenny) } else { 0 };
    let playtime_frames = if offsets.playtime_frames + 4 <= payload.len() { u32_le(payload, offsets.playtime_frames) } else { 0 };
    let area_id = if offsets.area_id + 2 <= payload.len() { u16_le(payload, offsets.area_id) } else { 0 };
    let flag_bytes_preview = payload.get(0x5C0..0x5E0).unwrap_or(&[]).to_vec();

    Ok(Bof3SaveSummary {
        block,
        filename,
        stored_checksum,
        computed_checksum,
        checksum_valid: stored_checksum == computed_checksum,
        summary_level: payload[SUMMARY_LEVEL_OFFSET],
        summary_exp: u32_le(payload, SUMMARY_EXP_OFFSET),
        zenny,
        playtime_frames,
        area_id,
        offsets,
        party,
        flag_bytes_preview,
    })
}

/// Applies a non-destructive patch to one BoF3 save slot, leaving untouched bytes intact and
/// recalculating the BoF3 `+0x70` 16-bit byte sum plus directory/header frame XOR checksums.
pub fn apply_bof3_patch(card: &mut [u8], block: usize, patch: &Bof3SavePatch) -> crate::Result<Bof3SaveSummary> {
    check_card_and_block(card, block)?;
    let offsets = patch.offsets.unwrap_or_default();
    let payload = bof3_save::payload_mut(card, block);

    if let Some(level) = patch.summary_level {
        payload[SUMMARY_LEVEL_OFFSET] = level;
    }
    if let Some(exp) = patch.summary_exp {
        put_u32_le(payload, SUMMARY_EXP_OFFSET, exp);
    }
    if let Some(zenny) = patch.zenny {
        if offsets.zenny + 4 > payload.len() {
            return Err(crate::Error::Invalid("zenny offset out of bounds".into()));
        }
        put_u32_le(payload, offsets.zenny, zenny);
    }
    if let Some(playtime) = patch.playtime_frames {
        if offsets.playtime_frames + 4 > payload.len() {
            return Err(crate::Error::Invalid("playtime offset out of bounds".into()));
        }
        put_u32_le(payload, offsets.playtime_frames, playtime);
    }
    if let Some(area) = patch.area_id {
        if offsets.area_id + 2 > payload.len() {
            return Err(crate::Error::Invalid("area_id offset out of bounds".into()));
        }
        put_u16_le(payload, offsets.area_id, area);
    }

    for cp in &patch.party {
        if cp.index >= bof3_save::CHARACTERS {
            return Err(crate::Error::Invalid(format!("character index {} out of range 0..{}", cp.index, bof3_save::CHARACTERS)));
        }
        let rec = &mut payload[RECORDS_OFFSET + cp.index * bof3_save::RECORD_BYTES..][..bof3_save::RECORD_BYTES];
        if let Some(ref name) = cp.name {
            let encoded = name_field(name, 5).map_err(|e| crate::Error::Invalid(format!("encode name {name:?}: {e}")))?;
            rec[CHAR_NAME..CHAR_NAME + 5].copy_from_slice(&encoded);
        }
        if let Some(level) = cp.level {
            rec[CHAR_LEVEL] = level;
        }
        if let Some(exp) = cp.exp {
            put_u32_le(rec, CHAR_EXP, exp);
        }
        if let Some(hp) = cp.hp {
            put_u16_le(rec, CHAR_HP, hp.min(bof3_save::STAT_MAX));
        }
        if let Some(ap) = cp.ap {
            put_u16_le(rec, CHAR_AP, ap.min(bof3_save::STAT_MAX));
        }
        if let Some(fatigue) = cp.fatigue {
            rec[CHAR_FATIGUE] = fatigue;
        }
        if let Some(master) = cp.master {
            rec[CHAR_MASTER] = master;
        }
        if let Some(master_level) = cp.master_level {
            rec[CHAR_MASTER_LEVEL] = master_level;
        }
        if let Some(base) = cp.base_stats {
            for (i, val) in base.into_iter().enumerate() {
                put_u16_le(rec, CHAR_BASE_STATS + i * 2, val.min(bof3_save::STAT_MAX));
            }
        }
        if let Some(live) = cp.live_stats {
            for (i, val) in live.into_iter().enumerate() {
                put_u16_le(rec, CHAR_LIVE_STATS + i * 2, val.min(bof3_save::STAT_MAX));
            }
        }
    }

    for fp in &patch.flags {
        if fp.offset >= payload.len() {
            return Err(crate::Error::Invalid(format!("flag offset {:#x} out of bounds", fp.offset)));
        }
        if fp.offset == CHECKSUM_OFFSET || fp.offset == CHECKSUM_OFFSET + 1 {
            return Err(crate::Error::Invalid("cannot overwrite checksum bytes via flag patch".into()));
        }
        if let Some(mask) = fp.mask {
            payload[fp.offset] = (payload[fp.offset] & !mask) | (fp.value & mask);
        } else {
            payload[fp.offset] = fp.value;
        }
    }

    let sum = bof3_save::checksum(payload);
    put_u16_le(payload, CHECKSUM_OFFSET, sum);

    if patch.recalculate_checksums {
        seal_frame(frame_mut(card, 0));
        seal_frame(frame_mut(card, block));
        let header_copy = *frame_ref(card, 0);
        *frame_mut(card, TEST_SECTOR_FRAME) = header_copy;
    }

    inspect_bof3_slot_with_offsets(card, block, offsets)
}

/// Validates and returns a clean round-trip memory card byte vector for export.
pub fn export_card_bytes(card: &[u8]) -> crate::Result<Vec<u8>> {
    if !verify_card_header(card) {
        return Err(crate::Error::Invalid("memory card failed size or header checksum verification".into()));
    }
    Ok(card.to_vec())
}

fn check_card_and_block(card: &[u8], block: usize) -> crate::Result<()> {
    if card.len() != bof3_save::CARD_BYTES {
        return Err(crate::Error::Invalid(format!("expected {} byte card image, got {}", bof3_save::CARD_BYTES, card.len())));
    }
    if !(1..=SLOT_COUNT).contains(&block) {
        return Err(crate::Error::Invalid(format!("block index {block} outside 1..={SLOT_COUNT}")));
    }
    Ok(())
}

fn read_slot_title(card: &[u8], block: usize) -> String {
    let start = block * bof3_save::BLOCK_BYTES;
    if &card[start..start + 2] != b"SC" {
        return String::new();
    }
    let raw = &card[start + 4..start + 68];
    let nul = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    raw[..nul].iter().filter(|b| b.is_ascii_graphic() || **b == b' ').map(|&b| b as char).collect::<String>().trim().to_string()
}

fn frame_ref(card: &[u8], index: usize) -> &[u8; SECTOR_SIZE] {
    card[index * SECTOR_SIZE..(index + 1) * SECTOR_SIZE].try_into().expect("128-byte frame")
}

fn frame_mut(card: &mut [u8], index: usize) -> &mut [u8; SECTOR_SIZE] {
    (&mut card[index * SECTOR_SIZE..(index + 1) * SECTOR_SIZE]).try_into().expect("128-byte frame")
}

fn u16_le(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_le(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn put_u16_le(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn put_u32_le(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_bof3_card() -> Vec<u8> {
        let mut card = formatted_card();
        let mut payload = vec![0u8; bof3_save::PAYLOAD_BYTES];
        payload[0..4].copy_from_slice(b"BOF3");
        payload[SUMMARY_LEVEL_OFFSET] = 10;
        put_u32_le(&mut payload, SUMMARY_EXP_OFFSET, 1500);
        put_u32_le(&mut payload, DEFAULT_ZENNY_OFFSET, 4200);
        put_u32_le(&mut payload, DEFAULT_PLAYTIME_OFFSET, 3600);
        put_u16_le(&mut payload, DEFAULT_AREA_ID_OFFSET, 42);
        payload[0x5C0] = 0x05;

        let rec = &mut payload[RECORDS_OFFSET..RECORDS_OFFSET + bof3_save::RECORD_BYTES];
        let encoded = name_field("Ryu", 5).expect("name");
        rec[CHAR_NAME..CHAR_NAME + 5].copy_from_slice(&encoded);
        rec[CHAR_LEVEL] = 10;
        put_u32_le(rec, CHAR_EXP, 1500);
        put_u16_le(rec, CHAR_HP, 85);
        put_u16_le(rec, CHAR_AP, 32);
        rec[CHAR_FATIGUE] = 1;
        rec[CHAR_MASTER] = bof3_save::NO_MASTER;
        put_u16_le(rec, CHAR_BASE_STATS, 90);
        put_u16_le(rec, CHAR_LIVE_STATS, 95);
        write_bof3_slot(&mut card, 1, "BASLUS-00422BOF301", &payload).expect("write slot");
        card
    }

    #[test]
    fn formats_inspects_and_detects_checksum_errors() {
        let mut card = formatted_card();
        assert!(verify_card_header(&card));
        let empty = inspect_card(&card).expect("inspect empty");
        assert_eq!(empty.free_blocks, 15);
        assert_eq!(empty.used_blocks, 0);
        assert!(empty.header_magic_ok && empty.header_checksum_ok && empty.test_sector_matches);

        card[SECTOR_SIZE + 5] ^= 0xFF;
        let broken = inspect_card(&card).expect("inspect broken");
        assert!(!broken.slots[0].checksum_valid);
        assert_eq!(CardFormat::detect(Path::new("save01.mcr")), CardFormat::Mcr);
        assert_eq!(CardFormat::detect(Path::new("save01.mcd")), CardFormat::Mcd);
        assert_eq!(CardFormat::detect(Path::new("save01.srm")), CardFormat::Srm);
    }

    #[test]
    fn edits_bof3_slot_non_destructively_and_recomputes_checksums() {
        let mut card = synthetic_bof3_card();
        let report = inspect_card(&card).expect("inspect");
        assert_eq!(report.bof3_slots, 1);
        assert_eq!(report.used_blocks, 1);
        assert_eq!(report.free_blocks, 14);
        assert!(report.slots[0].is_bof3);
        assert!(report.slots[0].checksum_valid);

        let before = inspect_bof3_slot(&card, 1).expect("before");
        assert!(before.checksum_valid);
        assert_eq!(before.party.len(), 1);
        assert_eq!(before.party[0].name, "Ryu");
        assert_eq!(before.zenny, 4200);
        assert_eq!(before.area_id, 42);

        let untouched_marker = bof3_save::payload(&card, 1)[0x40];
        let patch = Bof3SavePatch {
            summary_level: Some(25),
            summary_exp: Some(9876),
            zenny: Some(99999),
            playtime_frames: Some(7200),
            area_id: Some(108),
            party: vec![CharacterPatch { index: 0, level: Some(25), hp: Some(240), ap: Some(90), base_stats: Some([250, 95, 60, 50, 40, 45]), ..CharacterPatch::default() }],
            flags: vec![FlagPatch { offset: 0x5C0, value: 0x10, mask: Some(0x10) }],
            recalculate_checksums: true,
            ..Bof3SavePatch::default()
        };
        let after = apply_bof3_patch(&mut card, 1, &patch).expect("patch");
        assert!(after.checksum_valid);
        assert_eq!(after.summary_level, 25);
        assert_eq!(after.zenny, 99999);
        assert_eq!(after.playtime_frames, 7200);
        assert_eq!(after.area_id, 108);
        assert_eq!(after.party[0].hp, 240);
        assert_eq!(after.party[0].ap, 90);
        assert_eq!(after.party[0].base_stats[0], 250);
        assert_eq!(bof3_save::payload(&card, 1)[0x5C0], 0x15);
        assert_eq!(bof3_save::payload(&card, 1)[0x40], untouched_marker);

        let exported = export_card_bytes(&card).expect("export");
        assert_eq!(exported.len(), bof3_save::CARD_BYTES);
    }
}
