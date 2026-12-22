// SPDX-License-Identifier: MIT
//! Optional reconstruction inventory for separate raw Mode 2 and CD-DA tracks.
//! Supply executable ranges from a trusted revision map, independently of the inventory.

use crate::cue::{self, TrackMode};
use crate::image::{RAW_FORM1_DATA_OFFSET, RAW_HEADER_SIZE};
use crate::{Entry, Error, ISO_SECTOR_SIZE, Image, RAW_SECTOR_SIZE, Result, XA_SECTOR_SIZE, checksum};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// Where reconstruction obtains a span. File offsets are relative to the named ISO file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Owner {
    /// Original CUE text, including whitespace and line endings.
    Cue,
    /// Sync, header, subheader or trailing sector checks.
    Sector,
    /// Named file data, including the full 2336-byte extracted payload for XA.
    File(PathBuf, u64),
    /// Code that must come from the matching build.
    Regenerate(PathBuf, u64),
    /// Payload outside named files, including ISO tables and slack.
    Residue,
    /// Audio sectors stored before INDEX 01.
    Pregap,
    /// CD-DA sectors starting at INDEX 01.
    Audio,
}

/// One nonempty half-open range within a source file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Span {
    /// Byte offsets in the original CUE or BIN file.
    pub bytes: Range<u64>,
    /// Sole reconstruction source for these bytes.
    pub owner: Owner,
    /// Lowercase SHA-256 of exactly these bytes.
    pub sha256: String,
}

impl Span {
    fn new(start: u64, bytes: &[u8], owner: Owner) -> Self {
        Self { bytes: start..start + bytes.len() as u64, owner, sha256: checksum::sha256_hex(bytes) }
    }
}

/// Ordered spans for one CUE and its two distinct BIN files.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TwoTrackInventory {
    /// Entire cue sheet.
    pub cue: Span,
    /// Raw Mode 2 sectors in file order.
    pub data: Vec<Span>,
    /// Stored pregap and audio. A synthetic PREGAP has no source bytes.
    pub audio: Vec<Span>,
}

impl TwoTrackInventory {
    /// Inventory a two-file sheet using file-relative code ranges. The caller must
    /// identify all executable bytes in ascending order per file. This assumes
    /// code lies in named files and does not infer a code map from disc bytes.
    pub fn read(path: &Path, code: &[(&Path, Range<u64>)]) -> Result<Self> {
        let text = fs::read_to_string(path)?;
        let sheet = cue::parse(&text, path.parent().unwrap_or(Path::new(".")))?;
        let [data, audio] = sheet.tracks.as_slice() else { return Err(Error::InvalidImage("expected two tracks")) };
        if data.mode != TrackMode::Mode2_2352
            || data.index01 != 0
            || data.index00.is_some_and(|index| index != 0)
            || audio.mode != TrackMode::Audio
            || data.file.canonicalize()? == audio.file.canonicalize()?
        {
            return Err(Error::InvalidImage("expected separate Mode 2 and audio files starting with data at sector zero"));
        }
        let (start, end) = cue::audio_track_range(&sheet, 1)?;
        if start == end || audio.index00.is_some_and(|index| index != 0) {
            return Err(Error::InvalidImage("invalid stored audio pregap"));
        }
        let mut image = Image::from_reader(File::open(&data.file)?)?;
        if !image.is_raw_mode2() {
            return Err(Error::InvalidImage("expected raw Mode 2 data"));
        }
        let mut files = image.entries()?;
        files.retain(|entry| !entry.is_directory && entry.size != 0);
        files.sort_by_key(|entry| entry.lba);
        let sectors = fs::metadata(&data.file)?.len() / RAW_SECTOR_SIZE;
        let mut next = 0;
        let mut ranges = BTreeMap::new();
        for file in &files {
            let first = u64::from(file.lba);
            let size = if file.is_xa { file.sectors() * XA_SECTOR_SIZE as u64 } else { u64::from(file.size) };
            if file.extended_attributes != 0 || first < next || first + file.sectors() > sectors || ranges.insert(file.path.as_path(), (size, Vec::new())).is_some() {
                return Err(Error::InvalidImageDetail(format!("unsupported or invalid extent for {}", file.path.display())));
            }
            next = first + file.sectors();
        }
        for (path, range) in code {
            let invalid = || Error::InvalidImageDetail(format!("invalid code range for {} at {}", path.display(), range.start));
            let (size, spans) = ranges.get_mut(path).ok_or_else(invalid)?;
            if range.is_empty() || range.end > *size || spans.last().is_some_and(|prev: &Range<u64>| prev.end > range.start) {
                return Err(invalid());
            }
            spans.push(range.clone());
        }
        let mut entries = files.iter().peekable();
        let data = scan(&data.file, |offset, bytes, spans| {
            let lba = offset / RAW_SECTOR_SIZE;
            while entries.peek().is_some_and(|file| u64::from(file.lba) + file.sectors() <= lba) {
                entries.next();
            }
            let file = entries.peek().copied().filter(|file| u64::from(file.lba) <= lba);
            let code = file.map_or(&[][..], |entry| ranges[entry.path.as_path()].1.as_slice());
            data_sector(offset, bytes, file, code, spans)
        })?;
        let audio = scan(&audio.file, |offset, bytes, spans| {
            let owner = if offset / RAW_SECTOR_SIZE < start { Owner::Pregap } else { Owner::Audio };
            spans.push(Span::new(offset, bytes, owner));
        })?;
        Ok(Self { cue: Span::new(0, text.as_bytes(), Owner::Cue), data, audio })
    }

    /// Check against the original sources and independent code map. Report the first
    /// missing, overlapping, relabeled or changed span in source order.
    pub fn validate(&self, path: &Path, code: &[(&Path, Range<u64>)]) -> Result<()> {
        let expected = Self::read(path, code)?;
        if self.cue != expected.cue {
            return Err(Error::InvalidImage("inventory mismatch at CUE byte 0"));
        }
        for (track, actual, wanted) in [("data", &self.data, expected.data), ("audio", &self.audio, expected.audio)] {
            let matched = actual.iter().zip(&wanted).take_while(|(a, b)| a == b).count();
            if matched != actual.len() || matched != wanted.len() {
                let offset = [actual.get(matched), wanted.get(matched)].into_iter().flatten().map(|span| span.bytes.start).min().unwrap_or(0);
                return Err(Error::InvalidImageDetail(format!("inventory mismatch at {track} byte {offset}")));
            }
        }
        Ok(())
    }
}

fn scan(path: &Path, mut sector: impl FnMut(u64, &[u8], &mut Vec<Span>)) -> Result<Vec<Span>> {
    let mut file = BufReader::new(File::open(path)?);
    let len = file.get_ref().metadata()?.len();
    if !len.is_multiple_of(RAW_SECTOR_SIZE) {
        return Err(Error::InvalidImage("incomplete raw sector"));
    }
    let mut spans = Vec::new();
    let mut bytes = [0; RAW_SECTOR_SIZE as usize];
    for lba in 0..len / RAW_SECTOR_SIZE {
        file.read_exact(&mut bytes)?;
        sector(lba * RAW_SECTOR_SIZE, &bytes, &mut spans);
    }
    Ok(spans)
}

fn data_sector(offset: u64, bytes: &[u8], file: Option<&Entry>, code: &[Range<u64>], spans: &mut Vec<Span>) {
    let mut cursor = 0;
    let mut emit = |end: u64, owner| {
        if cursor < end {
            spans.push(Span::new(offset + cursor, &bytes[cursor as usize..end as usize], owner));
            cursor = end;
        }
    };
    let (payload, capacity) = if file.is_some_and(|entry| entry.is_xa) { (RAW_HEADER_SIZE, XA_SECTOR_SIZE as u64) } else { (RAW_FORM1_DATA_OFFSET, ISO_SECTOR_SIZE) };
    emit(payload, Owner::Sector);
    if let Some(file) = file {
        let first = (offset / RAW_SECTOR_SIZE - u64::from(file.lba)) * capacity;
        let end = if file.is_xa { first + capacity } else { u64::from(file.size).min(first + capacity) };
        let at = |pos| payload + pos - first;
        let mut pos = first;
        for range in code.iter().filter(|r| r.start < end && r.end > first) {
            let start = range.start.max(first);
            emit(at(start), Owner::File(file.path.clone(), pos));
            pos = range.end.min(end);
            emit(at(pos), Owner::Regenerate(file.path.clone(), start));
        }
        emit(at(end), Owner::File(file.path.clone(), pos));
    }
    emit(payload + capacity, Owner::Residue);
    emit(RAW_SECTOR_SIZE, Owner::Sector);
}
