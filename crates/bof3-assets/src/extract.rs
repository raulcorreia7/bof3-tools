// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Walks the disc image, classifies every file and every EMI slot, and writes
//! the asset tree.
//!
//! Output layout: `<out>/<asset_type>/<disc path without .EMI>/<slot>.<ext>` for an EMI
//! entry and `<out>/<asset_type>/<disc path>` for a whole disc file. Each EMI entry's
//! stored bytes are written unchanged (`.img`, `.vh`, `.vb`, `.seq`, `.lz77`
//! or `.bin`, the names `bof3 emi extract -e` uses) next to any derived file.

use std::borrow::Cow;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, sync_channel};
use std::thread;

use bof3_emi::Archive;
use bof3_emi::texture::{Block, ResidentClutBlock};
use bof3_formats::{self as classify, Format, classify};
use psx_cd::checksum::sha256_hex;
use psx_cd::{Entry, Image, cue};

use crate::decode::derive;
use crate::error::{Error, Result};
use crate::report::{DERIVED_TABLE, Failure, RENDERED_ITEM, Report, Row};
use crate::sound;
use crate::types::{AssetType, AudioFormat, Selection};
use bof3_formats::joins::joined_rows_in;
use bof3_formats::registry::Site;

/// Name of the table written next to the asset tree.
pub const TABLE_FILE: &str = "assets.jsonl";
/// The archive whose entry 0 holds the fixed game tables (`wiki: data/records#gameemi-fixed-tables`,
/// "Equipment and shop data").
const GAME_TABLES_SOURCE: &str = "BIN/ETC/GAME.EMI";
const TABLE_EVIDENCE: &str = "wiki: data/records#gameemi-fixed-tables (fixed table locations and record layouts); \
     C records: include/game/item.h, include/game/ability.h, include/game/character.h";
/// Name of the summary written next to the asset tree.
pub const SUMMARY_FILE: &str = "summary.txt";
/// The container extension that marks an EMI archive on the disc.
const EMI_EXTENSION: &str = "EMI";
/// Where the first sectors of a `.STR` file are searched for the MDEC frame
/// magic that tells a movie from an audio bank (`wiki: formats/str`).
const STR_PROBE_SECTORS: usize = 32;
/// First payload byte of the STR frame header in a 2336-byte sector: the 8-byte
/// XA subheader precedes it.
const STR_MAGIC_OFFSET: usize = 8;
/// MDEC frame header magic (`wiki: formats/str`).
const STR_MAGIC: [u8; 4] = [0x60, 0x01, 0x01, 0x80];
/// Queued discs files per worker before the reader waits.
const QUEUE_PER_WORKER: usize = 2;
/// File name of the license sectors in the disc tree.
const LICENSE_FILE: &str = "license_data.dat";
/// The `state` of a row that comes from a whole disc file.
const FILE_STATE: &str = "file";
/// The `format` of a row that comes from a whole disc file.
const FILE_FORMAT: &str = "disc file";

/// How a run reads and writes.
#[derive(Clone, Debug)]
pub struct Options {
    /// The CUE sheet or image to read.
    pub image: PathBuf,
    /// The directory the tree is written to.
    pub out: PathBuf,
    pub selection: Selection,
    /// `false` plans the run: nothing is written or decoded.
    pub write: bool,
    /// Worker threads.
    pub jobs: usize,
}

/// A file read from the disc, waiting for a worker.
struct Job {
    source: String,
    bytes: Vec<u8>,
}

/// One written or planned file.
struct Output<'a> {
    role: &'static str,
    path: String,
    data: Cow<'a, [u8]>,
    /// The loader evidence behind the output; empty for the stored bytes.
    evidence: String,
}

/// One file a run writes, with the row that records it: the plan the shell applies.
struct Planned<'a> {
    row: Row,
    output: Output<'a>,
}

/// Reads the disc and writes every selected type the image holds; the `text` type reads the
/// extracted disc through [`crate::text::extract`].
pub fn run(options: &Options) -> Result<Report> {
    let mut image = Image::open(&options.image)?;
    let entries = image.entries()?;
    let resident = resident_blocks(&mut image, &entries, &options.selection);
    let sheet = image.cue_sheet()?;
    let license = if options.selection.contains(AssetType::System) { image.license()? } else { None };
    let (sender, receiver) = sync_channel::<Job>(options.jobs.max(1) * QUEUE_PER_WORKER);
    let receiver = Mutex::new(receiver);
    let report = Mutex::new(Report::default());

    thread::scope(|scope| -> Result<()> {
        for _ in 0..options.jobs.max(1) {
            scope.spawn(|| worker(&receiver, options, &report, &resident));
        }
        if let Some(license) = license {
            send(&sender, LICENSE_FILE.to_string(), license)?;
        }
        for entry in entries.iter().filter(|entry| !entry.is_directory) {
            if !wanted(entry, &options.selection) {
                continue;
            }
            let bytes = image.read_file(entry)?;
            send(&sender, disc_path(entry), bytes)?;
        }
        drop(sender);
        Ok(())
    })?;

    let mut report = report.into_inner().expect("workers do not panic");
    if let Some(sheet) = sheet.filter(|_| options.selection.contains(AssetType::Cdda)) {
        cdda_rows(&sheet, options, &mut report)?;
    }
    let sound_types = [AssetType::AudioBank, AssetType::AudioSequence, AssetType::XaAudio];
    if options.write && sound_types.iter().any(|asset_type| options.selection.contains(*asset_type)) {
        sound_rows(&options.image, options, &mut report)?;
    }
    report.sort();
    Ok(report)
}

fn send(sender: &std::sync::mpsc::SyncSender<Job>, source: String, bytes: Vec<u8>) -> Result<()> {
    sender.send(Job { source, bytes }).map_err(|_| Error::WorkerStopped)
}

fn worker(receiver: &Mutex<Receiver<Job>>, options: &Options, report: &Mutex<Report>, resident: &[ResidentClutBlock]) {
    loop {
        let job = receiver.lock().expect("receiver lock").recv();
        let Ok(job) = job else {
            return;
        };
        let mut local = Report::default();
        if let Err(error) = process(&job, options, &mut local, resident) {
            local.failures.push(Failure::Payload { source: job.source.clone(), error });
        }
        let mut shared = report.lock().expect("report lock");
        shared.rows.append(&mut local.rows);
        shared.failures.append(&mut local.failures);
    }
}

/// The disc path of an entry with forward slashes.
fn disc_path(entry: &Entry) -> String {
    entry.path.to_string_lossy().replace('\\', "/")
}

/// Every CLUT block the selected archives carry, with the archive that loads it.
///
/// The banks are the resident set a texture join may fall back on when its own archive has no
/// bank for a row. The set is read from the archives on the disc, not from a table of families:
/// a bank's archive is its disc path and identical banks collapse in the join rule. The scan
/// reads each archive's table and palette-band payloads only, so it does not load the texture
/// payloads a second time.
fn resident_blocks(image: &mut Image, entries: &[Entry], selection: &Selection) -> Vec<ResidentClutBlock> {
    if !(selection.contains(AssetType::Texture) || selection.contains(AssetType::Palette)) {
        return Vec::new();
    }
    let mut blocks = Vec::new();
    for entry in entries.iter().filter(|entry| !entry.is_directory) {
        let source = disc_path(entry);
        if !is_emi(&source) || !wanted(entry, selection) {
            continue;
        }
        let mut reader = DiscRange::new(image, entry);
        let Ok(archive) = Archive::from_reader(&mut reader) else {
            continue;
        };
        for (slot, slot_entry) in archive.entries().iter().enumerate() {
            if Block::new(slot, slot_entry.ram_ptr, slot_entry.size as usize).is_none() {
                continue;
            }
            let Ok(payload) = archive.read_payload(&mut reader, slot) else {
                continue;
            };
            blocks.extend(ResidentClutBlock::new(&source, slot, slot_entry.ram_ptr, &payload));
        }
    }
    blocks
}

/// A disc file as a `Read + Seek` source: reads its bytes through the image's sector mapping.
struct DiscRange<'a> {
    image: &'a mut Image,
    entry: &'a Entry,
    position: u64,
    size: u64,
}

impl<'a> DiscRange<'a> {
    fn new(image: &'a mut Image, entry: &'a Entry) -> Self {
        Self { image, entry, position: 0, size: u64::from(entry.size) }
    }
}

impl Read for DiscRange<'_> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let left = self.size.saturating_sub(self.position);
        let want = out.len().min(usize::try_from(left).unwrap_or(usize::MAX));
        if want == 0 {
            return Ok(0);
        }
        let read = self.image.read_entry_range(self.entry, self.position, &mut out[..want]).map_err(std::io::Error::other)?;
        self.position += read as u64;
        Ok(read)
    }
}

impl Seek for DiscRange<'_> {
    fn seek(&mut self, from: SeekFrom) -> std::io::Result<u64> {
        let position = match from {
            SeekFrom::Start(offset) => i128::from(offset),
            SeekFrom::Current(offset) => i128::from(self.position) + i128::from(offset),
            SeekFrom::End(offset) => i128::from(self.size) + i128::from(offset),
        };
        if !(0..=i128::from(u64::MAX)).contains(&position) {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "seek outside the file"));
        }
        self.position = position as u64;
        Ok(self.position)
    }
}

fn is_emi(source: &str) -> bool {
    Path::new(source).extension().is_some_and(|extension| extension.eq_ignore_ascii_case(EMI_EXTENSION))
}

/// Whether any selected type can come from this file, judged by name alone.
fn wanted(entry: &Entry, selection: &Selection) -> bool {
    let source = disc_path(entry);
    if is_emi(&source) {
        return AssetType::ALL.iter().any(|asset_type| !is_file_type(*asset_type) && selection.contains(*asset_type));
    }
    file_types(&source).iter().any(|asset_type| selection.contains(*asset_type))
}

/// Types the image does not produce: `text` is written from the extracted disc.
fn is_file_type(asset_type: AssetType) -> bool {
    matches!(asset_type, AssetType::Executable | AssetType::System | AssetType::Video | AssetType::XaAudio | AssetType::Cdda | AssetType::Text)
}

/// The types a non-EMI disc file can have, from its name.
pub(crate) fn file_types(source: &str) -> &'static [AssetType] {
    let name = source.rsplit('/').next().unwrap_or(source);
    let extension = Path::new(name).extension().map(std::ffi::OsStr::to_ascii_uppercase);
    match extension.as_deref().and_then(|value| value.to_str()) {
        Some("EXE") => &[AssetType::Executable],
        Some("CNF") => &[AssetType::System],
        Some("STR") => &[AssetType::Video, AssetType::XaAudio],
        _ if name.starts_with("SLUS_") => &[AssetType::Executable],
        _ if name == LICENSE_FILE => &[AssetType::System],
        _ => &[AssetType::Unknown],
    }
}

/// Whether an XA stream opens with MDEC frames rather than audio only.
fn is_movie(bytes: &[u8]) -> bool {
    bytes.chunks(psx_cd::XA_SECTOR_SIZE).take(STR_PROBE_SECTORS).any(|sector| sector.get(STR_MAGIC_OFFSET..STR_MAGIC_OFFSET + STR_MAGIC.len()) == Some(&STR_MAGIC))
}

fn process(job: &Job, options: &Options, report: &mut Report, resident: &[ResidentClutBlock]) -> Result<()> {
    if is_emi(&job.source) {
        match Archive::parse(&job.bytes) {
            Ok(archive) => return emi_rows(job, &archive, options, report, resident),
            Err(error) => {
                let note = format!("not an EMI container: {error}");
                return file_rows(job, AssetType::Unknown, &note, options, report);
            }
        }
    }
    let types = file_types(&job.source);
    let asset_type = match types {
        [AssetType::Video, AssetType::XaAudio] if is_movie(&job.bytes) => AssetType::Video,
        [AssetType::Video, AssetType::XaAudio] => AssetType::XaAudio,
        [asset_type] => *asset_type,
        _ => AssetType::Unknown,
    };
    if !options.selection.contains(asset_type) {
        return Ok(());
    }
    file_rows(job, asset_type, "", options, report)
}

/// A whole disc file, copied unchanged.
fn file_rows(job: &Job, asset_type: AssetType, note: &str, options: &Options, report: &mut Report) -> Result<()> {
    let base = Row { size: job.bytes.len() as u64, note: note.to_string(), ..Row::new(job.source.clone(), FILE_FORMAT, asset_type, FILE_STATE, "raw") };
    let output = Output { role: "raw", path: format!("{}/{}", asset_type.name(), job.source), data: Cow::Borrowed(&job.bytes), evidence: String::new() };
    commit(plan_output(&base, output, options), options, report)
}

/// Every selected slot of one container.
fn emi_rows(job: &Job, archive: &Archive, options: &Options, report: &mut Report, resident: &[ResidentClutBlock]) -> Result<()> {
    let stem = job.source.strip_suffix(&format!(".{EMI_EXTENSION}")).unwrap_or(&job.source);
    let mut payloads = Vec::with_capacity(archive.entries().len());
    for slot in 0..archive.entries().len() {
        payloads.push(archive.payload(&job.bytes, slot)?);
    }
    let rows = joined_rows_in(&job.source, archive.entries(), &payloads, resident);
    for (slot, entry) in archive.entries().iter().enumerate() {
        let payload = payloads[slot];
        let format = classify(entry, payload);
        let asset_type = AssetType::of_format(format);
        if slot == 0 && job.source == GAME_TABLES_SOURCE && options.selection.contains(AssetType::DataTable) {
            commit(plan_game_tables(job, entry, payload, options, report), options, report)?;
        }
        if !options.selection.contains(asset_type) {
            continue;
        }
        let base = Row::new(job.source.clone(), format.name(), asset_type, format.state().label(), "raw").at_slot(slot, entry);
        if format == Format::Reserve {
            let mut row = base;
            row.role = "none";
            report.rows.push(row);
            continue;
        }
        let site = Site { stem, slot, entries: archive.entries(), payloads: &payloads, rows: rows.get(&slot).map_or(&[], Vec::as_slice) };
        let (outputs, note) = slot_outputs(&site, format, entry, asset_type, options.write);
        let planned: Vec<_> = outputs
            .into_iter()
            .enumerate()
            .filter_map(|(position, output)| {
                let mut row = base.clone();
                if position == 0 {
                    row.note.clone_from(&note);
                }
                plan_output(&row, output, options)
            })
            .collect();
        commit(planned, options, report)?;
    }
    Ok(())
}

/// The raw payload of one slot and, when writing, its derived and opened files, with the note on any that were skipped.
fn slot_outputs<'a>(site: &Site<'a>, format: Format, entry: &bof3_emi::Entry, asset_type: AssetType, write: bool) -> (Vec<Output<'a>>, String) {
    let payload = site.payloads[site.slot];
    let name = |tag: &str, extension: &str| format!("{}/{}/{}{tag}.{extension}", asset_type.name(), site.stem, site.slot);
    let mut outputs = vec![Output { role: "raw", path: name("", classify::extension(format)), data: Cow::Borrowed(payload), evidence: String::new() }];
    let mut note = String::new();
    if write {
        match derive(format, entry.ram_ptr, payload) {
            Ok(derived) => outputs.extend(derived.into_iter().map(|file| Output { role: file.role, path: name("", file.extension), data: Cow::Owned(file.data), evidence: String::new() })),
            Err(error) => note = format!("derived output skipped: {error}"),
        }
        if let Some(open) = format.describe().open {
            let opened = open(site);
            outputs.extend(opened.files.into_iter().map(|file| Output { role: file.role, path: name(&file.tag, file.extension), data: Cow::Owned(file.data), evidence: file.evidence }));
            if let Some(skipped) = opened.skipped {
                note = skipped;
            }
        }
    }
    (outputs, note)
}

/// The fixed game tables of entry 0 of `ETC/GAME.EMI`, one JSON file per table. The entry itself stays a
/// code image; its tables are outputs of it, not entries.
fn plan_game_tables<'a>(job: &Job, entry: &bof3_emi::Entry, payload: &'a [u8], options: &Options, report: &mut Report) -> Vec<Planned<'a>> {
    let tables = bof3_formats::game_tables::open::files(payload).and_then(|files| Ok((files, bof3_formats::game_tables::open::stored(payload)?)));
    let (files, stored) = match tables {
        Ok(tables) => tables,
        Err(error) => {
            report.failures.push(Failure::Tables { source: job.source.clone(), error });
            return Vec::new();
        }
    };
    let stem = job.source.strip_suffix(&format!(".{EMI_EXTENSION}")).unwrap_or(&job.source);
    let mut planned = Vec::new();
    for ((name, data), (table, bytes)) in files.into_iter().zip(stored) {
        let base = Row::new(job.source.clone(), DERIVED_TABLE, AssetType::DataTable, "codec", "json").at_slot(0, entry);
        // The stored bytes are the table's span of the disc file: `offset` and `size` locate them in the archive.
        let original = Row { offset: table.archive_offset as u64, size: bytes.len() as u64, ..base.clone() };
        let output = Output { role: "raw", path: format!("{}/{stem}/{name}.bin", AssetType::DataTable.name()), data: Cow::Borrowed(bytes), evidence: String::new() };
        planned.extend(plan_output(&original, output, options));
        let output = Output { role: "json", path: format!("{}/{stem}/{name}.json", AssetType::DataTable.name()), data: Cow::Owned(data), evidence: TABLE_EVIDENCE.to_string() };
        planned.extend(plan_output(&base, output, options));
    }
    planned
}

/// Whether the asset a row belongs to has a conversion. Modern mode writes the original bytes of an asset that has
/// none: they are its only export.
fn converts(base: &Row) -> bool {
    match base.asset_type {
        AssetType::Cdda
        | AssetType::Texture
        | AssetType::Palette
        | AssetType::AudioBank
        | AssetType::AudioSequence
        | AssetType::AudioCues
        | AssetType::AreaActorDefs
        | AssetType::AreaEncounters
        | AssetType::AreaMap
        | AssetType::DataTable
        | AssetType::XaAudio => true,
        // Only the LZ77-packed form decodes; the other character sprites are stored as they are used.
        AssetType::CharacterSprites => base.format == Format::CharacterSpritesLz77.name(),
        _ => false,
    }
}

/// The row and file of `output` when the mode writes it; the file is hashed when the run writes.
fn plan_output<'a>(base: &Row, output: Output<'a>, options: &Options) -> Option<Planned<'a>> {
    if !options.selection.mode().writes(output.role, converts(base)) {
        return None;
    }
    let mut row = base.clone();
    row.role = output.role;
    row.bytes = output.data.len() as u64;
    row.output = Some(output.path.clone());
    row.evidence.clone_from(&output.evidence);
    if options.write {
        row.sha256 = sha256_hex(&output.data);
    }
    Some(Planned { row, output })
}

/// Writes the planned files unless the run only plans, and records their rows.
fn commit<'a>(planned: impl IntoIterator<Item = Planned<'a>>, options: &Options, report: &mut Report) -> Result<()> {
    for Planned { row, output } in planned {
        if options.write {
            let rel = Path::new(&output.path);
            if output.path.contains('\\') || rel.is_absolute() || !rel.components().all(|c| matches!(c, std::path::Component::Normal(_))) {
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("unsafe extract output path: {}", output.path)).into());
            }
            let path = options.out.join(rel);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&path, &output.data)?;
        }
        report.rows.push(row);
    }
    Ok(())
}

/// The sound items `bof3player` renders from the disc image in the selected audio format.
fn sound_rows(image: &Path, options: &Options, report: &mut Report) -> Result<()> {
    let library = match sound::open(image) {
        Ok(library) => library,
        Err(error) => {
            report.failures.push(Failure::SoundLibrary(error));
            return Ok(());
        }
    };
    let failures = sound::render_with_jobs(
        &library,
        |asset_type| options.selection.contains(asset_type),
        options.selection.mode(),
        options.selection.audio(),
        options.jobs,
        |clip| {
            let base = Row::new(clip.source, RENDERED_ITEM, clip.asset_type, "codec", "raw");
            let mut planned = Vec::new();
            planned.extend(plan_output(&base, Output { role: clip.extension, path: clip.output.clone(), data: Cow::Owned(clip.bytes), evidence: clip.evidence.clone() }, options));
            if let Some(midi) = clip.midi {
                let path = Path::new(&clip.output).with_extension("mid").to_string_lossy().into_owned();
                planned.extend(plan_output(&base, Output { role: "midi", path, data: Cow::Owned(midi), evidence: clip.evidence }, options));
            }
            // A sample's original bytes: its waveform data, as the VAB body stores it.
            if let Some(original) = clip.original {
                planned.extend(plan_output(&base, Output { role: "vag", path: original.output, data: Cow::Owned(original.bytes), evidence: String::new() }, options));
            }
            commit(planned, options, report)?;
            Ok(())
        },
    )?;
    report.failures.extend(failures);
    Ok(())
}

struct CddaForms {
    raw: bool,
    converted: bool,
}

/// Writes the wanted forms of every audio track; returns the files written and the scratch directory to remove.
fn write_cdda_tracks(sheet: &cue::Sheet, directory: &Path, audio: AudioFormat, forms: CddaForms) -> Result<(Vec<PathBuf>, Option<PathBuf>)> {
    let mut written = Vec::new();
    let mut temporary = None;
    if forms.raw {
        written.extend(cue::extract_raw_audio_tracks(sheet, directory)?);
    }
    if forms.converted {
        if audio == AudioFormat::Wav {
            written.extend(cue::extract_audio_tracks(sheet, directory)?);
        } else {
            // The cue layer writes WAVE; convert each finished track and keep only the chosen file.
            let source = directory.join(".wav-source");
            cue::extract_audio_tracks(sheet, &source)?;
            temporary = Some(source.clone());
            for track in sheet.tracks.iter().filter(|track| track.mode == cue::TrackMode::Audio) {
                written.push(convert_wav_track(&source, directory, track.number, audio)?);
            }
        }
    }
    Ok((written, temporary))
}

/// Parses a WAVE buffer and extracts `(rate, channels, pcm)` with bounds validation.
fn decode_wav_pcm(wav: &[u8]) -> Result<(u32, u32, Vec<i16>)> {
    let info = psx_formats::wav::parse(wav)?;
    let start = info.data_offset as usize;
    let data_bytes = info.data_bytes as usize;
    let end = start.checked_add(data_bytes).ok_or_else(|| Error::Job(format!("WAVE data range overflows: offset {start}, length {data_bytes}")))?;
    let slice = wav.get(start..end).ok_or_else(|| Error::Job(format!("truncated WAVE data: need {start}..{end} in {} bytes", wav.len())))?;
    let pcm = slice.as_chunks::<2>().0.iter().map(|pair| i16::from_le_bytes(*pair)).collect();
    Ok((info.rate, info.channels, pcm))
}

/// Re-encodes one extracted WAVE track into `directory` in the chosen audio format.
fn convert_wav_track(source: &Path, directory: &Path, number: u8, audio: AudioFormat) -> Result<PathBuf> {
    let wav = fs::read(source.join(format!("track{number:02}.wav")))?;
    let (rate, channels, pcm) = decode_wav_pcm(&wav)?;
    let title = format!("Track {number:02}");
    let tags = bof3player::export::Tags { title: &title, artist: "Breath of Fire III", album: "Breath of Fire III", track: Some(u32::from(number)), loop_start: None, loop_length: None };
    let bytes = sound::encode(audio, &pcm, rate, channels, &tags)?;
    let path = directory.join(format!("track{number:02}.{}", audio.extension()));
    fs::write(&path, bytes)?;
    Ok(path)
}

/// The audio tracks of the CUE sheet: the sectors as the disc stores them (`.pcm`) and the
/// selected audio container.
fn cdda_rows(sheet: &cue::Sheet, options: &Options, report: &mut Report) -> Result<()> {
    let directory = options.out.join(AssetType::Cdda.name());
    let mode = options.selection.mode();
    let audio = options.selection.audio();
    let audio_extension = audio.extension();
    let forms = [("raw", "pcm"), (audio_extension, audio_extension)].map(|(role, extension)| (role, extension, mode.writes(role, true)));
    let (written, temporary) = if options.write { write_cdda_tracks(sheet, &directory, audio, CddaForms { raw: forms[0].2, converted: forms[1].2 })? } else { (Vec::new(), None) };
    for (position, track) in sheet.tracks.iter().enumerate().filter(|(_, track)| track.mode == cue::TrackMode::Audio) {
        let stem = format!("track{:02}", track.number);
        let size = cue::audio_track_range(sheet, position).map_or(0, |(start, end)| (end - start) * cue::AUDIO_SECTOR_SIZE);
        for (role, extension, wanted) in forms {
            if !wanted {
                continue;
            }
            let name = format!("{stem}.{extension}");
            let path = directory.join(&name);
            let (bytes, sha256) = if written.contains(&path) {
                let data = fs::read(&path)?;
                (data.len() as u64, sha256_hex(&data))
            } else {
                (0, String::new())
            };
            report.rows.push(Row { size, output: Some(format!("{}/{name}", AssetType::Cdda.name())), bytes, sha256, ..Row::new(stem.clone(), FILE_FORMAT, AssetType::Cdda, FILE_STATE, role) });
        }
    }
    if let Some(source) = temporary {
        fs::remove_dir_all(source)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav_with_declared_data_bytes(declared: u32, payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36u32.saturating_add(payload.len() as u32)).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); // PCM
        out.extend_from_slice(&2u16.to_le_bytes()); // stereo
        out.extend_from_slice(&44100u32.to_le_bytes());
        out.extend_from_slice(&(44100u32 * 4).to_le_bytes());
        out.extend_from_slice(&4u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&declared.to_le_bytes());
        out.extend_from_slice(payload);
        out
    }

    #[test]
    fn decode_wav_pcm_rejects_truncated_data_chunk() {
        let wav = wav_with_declared_data_bytes(1024, &[0, 1, 2, 3]);
        let err = decode_wav_pcm(&wav).expect_err("truncated WAVE data must return Err");
        assert!(err.to_string().contains("truncated WAVE data"), "{err}");
    }

    #[test]
    fn decode_wav_pcm_reads_valid_samples() {
        let samples = [100i16, -200i16];
        let payload: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let wav = wav_with_declared_data_bytes(payload.len() as u32, &payload);
        let (rate, channels, pcm) = decode_wav_pcm(&wav).expect("valid WAVE");
        assert_eq!(rate, 44100);
        assert_eq!(channels, 2);
        assert_eq!(pcm, samples);
    }
}
