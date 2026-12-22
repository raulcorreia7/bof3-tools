//! Sound banks and sequences: play a VAB's samples and its tones at a chosen note, list its programs
//! and tones, export WAVE, SoundFont and MIDI files, replace a sample from a WAVE file, edit a
//! sequence's header and import a sequence from MIDI. Every preview renders through the audio
//! library's sound driver and SPU (`bof3_studio::preview`), in stereo at the library's rate.

mod playback;
mod samples;
mod sequences;

use std::collections::HashMap;

use bof3_emi::entry::vab_body_index;
use bof3_formats::Format;
use gpui::{AnyElement, Context, Div, div, prelude::*, px};
use psx_formats::sep::Sequence;
use psx_formats::vab::Tone;

pub use self::samples::note_changed;
pub use self::sequences::header_changed;
use super::Entry;
use crate::app::Editor;
use crate::audio::Player;
use crate::theme::{RAISED, color};
use crate::widgets::{GAP, ROW_HEIGHT};

/// Width of a sample or tone column, in pixels.
const COLUMN_WIDTH: f32 = 80.0;
/// The largest tempo the header's three bytes hold, in microseconds per quarter note.
const TEMPO_LIMIT: u32 = 0xFF_FFFF;
/// The largest beat-note exponent the header stores: a 128th note.
const BEAT_NOTE_EXPONENT_LIMIT: u32 = 7;

/// A sequence header field (`wiki: formats/audio`): what the sequencer starts the sequence with.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Part {
    /// Ticks per quarter note.
    Resolution,
    /// Microseconds per quarter note.
    Tempo,
    /// The time signature's numerator.
    Beats,
    /// The time signature's denominator, stored as its power-of-two exponent.
    BeatNote,
}

impl Part {
    pub(super) const ALL: [Part; 4] = [Part::Resolution, Part::Tempo, Part::Beats, Part::BeatNote];

    pub(super) fn label(self) -> &'static str {
        match self {
            Part::Resolution => "ticks per beat",
            Part::Tempo => "µs per beat",
            Part::Beats => "beats",
            Part::BeatNote => "beat note",
        }
    }

    /// What the field accepts, for the status line.
    fn rule(self) -> &'static str {
        match self {
            Part::Resolution => "Ticks per quarter note is a number from 1 to 65535.",
            Part::Tempo => "A tempo is 1 to 16777215 microseconds per quarter note.",
            Part::Beats => "The beats of a bar are a number from 1 to 255.",
            Part::BeatNote => "The beat note is 1, 2, 4, 8, 16, 32, 64 or 128.",
        }
    }

    /// The field's text for `sequence`.
    pub(super) fn text(self, sequence: &Sequence) -> String {
        match self {
            Part::Resolution => sequence.resolution.to_string(),
            Part::Tempo => sequence.tempo_us.to_string(),
            Part::Beats => sequence.time_num.to_string(),
            Part::BeatNote => match 1u32.checked_shl(u32::from(sequence.time_den)) {
                Some(note) if u32::from(sequence.time_den) <= BEAT_NOTE_EXPONENT_LIMIT => note.to_string(),
                _ => format!("2^{}", sequence.time_den),
            },
        }
    }

    /// Sets the field of `sequence` from `text`, or says what the field accepts.
    pub(super) fn set(self, sequence: &mut Sequence, text: &str) -> Result<(), String> {
        let number: u32 = text.trim().parse().map_err(|_| self.rule().to_string())?;
        let valid = match self {
            Part::Resolution => u16::try_from(number).ok().filter(|&ticks| ticks > 0).map(|ticks| {
                sequence.resolution = ticks;
            }),
            Part::Tempo => (1..=TEMPO_LIMIT).contains(&number).then(|| sequence.tempo_us = number),
            Part::Beats => u8::try_from(number).ok().filter(|&beats| beats > 0).map(|beats| {
                sequence.time_num = beats;
            }),
            Part::BeatNote => (number.is_power_of_two() && number.trailing_zeros() <= BEAT_NOTE_EXPONENT_LIMIT).then(|| sequence.time_den = number.trailing_zeros() as u8),
        };
        valid.ok_or_else(|| self.rule().to_string())
    }
}

/// A tone of one bank: the archive, the header entry, and the tone's program block and slot.
pub(super) type ToneKey = (String, usize, u8, u8);

#[derive(Default)]
pub struct State {
    pub player: Player,
    /// Whether a clip played at the last tick, so the window redraws when it ends.
    was_playing: bool,
    tones_open: bool,
    /// The note each tone plays, when the user picked one; the tone's centre note otherwise.
    notes: HashMap<ToneKey, u8>,
}

impl State {
    /// The note tone `key` plays.
    pub(super) fn note(&self, key: &ToneKey, tone: &Tone) -> u8 {
        self.notes.get(key).copied().unwrap_or_else(|| samples::centre_note(tone))
    }

    /// Returns true when the playing state changed since the last tick.
    pub fn tick(&mut self) -> bool {
        let playing = self.player.is_playing();
        let changed = playing != self.was_playing;
        self.was_playing = playing;
        changed
    }
}

/// The header and body entries of the VAB an entry belongs to.
pub(super) fn vab_pair(entry: &Entry<'_>) -> Option<(usize, usize)> {
    let entries = entry.archive.entries();
    match entry.format() {
        Format::VabHeader => Some((entry.index, vab_body_index(entries, entry.index).ok()?)),
        Format::VabBody => (0..entries.len())
            .filter(|&header| entry.archive.formats[header] == Format::VabHeader)
            .find(|&header| vab_body_index(entries, header).ok() == Some(entry.index))
            .map(|header| (header, entry.index)),
        _ => None,
    }
}

/// The archive's file name without `.EMI`, the stem of every exported file.
pub(super) fn stem(entry: &Entry<'_>) -> String {
    entry.archive.path.split().1.trim_end_matches(".EMI").to_string()
}

/// A row of fixed-width cells.
pub(super) fn grid_row(cells: impl IntoIterator<Item = AnyElement>, striped: bool) -> Div {
    let mut row = div().flex().items_center().gap(px(GAP)).min_h(px(ROW_HEIGHT)).when(striped, |row| row.bg(color(RAISED)));
    for cell in cells {
        row = row.child(div().w(px(COLUMN_WIDTH)).flex_none().child(cell));
    }
    row
}

pub(super) fn text(value: impl ToString) -> AnyElement {
    div().child(value.to_string()).into_any_element()
}

pub fn show(editor: &Editor, entry: &Entry<'_>, cx: &mut Context<Editor>) -> AnyElement {
    if entry.format() == Format::SepPackage { sequences::show_sequences(editor, entry, cx) } else { samples::show_bank(editor, entry, cx) }
}
