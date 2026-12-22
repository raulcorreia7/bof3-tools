//! Audio preview playback for VAB samples, tones, programs, and SEP sequences.

use bof3_assets::sound::sequence_pcm;
use bof3_studio::preview::{Keys, Note, note_pcm, sample_pcm};
use gpui::{Context, prelude::*};
use psx_formats::VAB_SAMPLE_RATE;
use psx_formats::vab::{Bank, Tone};

use super::samples::{shown_bank, tone_key};
use crate::app::Editor;
use crate::widgets::button;

/// How much of a sequence the Play button renders, in seconds; a looping song never ends.
const SEQUENCE_PREVIEW_SECONDS: f64 = 90.0;
/// The shortest and the longest hold of a preview note before its key-off, in seconds.
const NOTE_HOLD_SECONDS: f64 = 1.0;
const NOTE_HOLD_LIMIT: f64 = 20.0;
/// Semitones in an octave, which doubles the pitch.
const SEMITONES_PER_OCTAVE: f64 = 12.0;

/// Stop button shown while any sound preview is playing.
pub(super) fn stop_button(cx: &mut Context<Editor>) -> impl IntoElement {
    button("stop", "Stop", true).on_click(cx.listener(|editor, _, _, cx| {
        editor.views.sound.player.stop();
        cx.notify();
    }))
}

/// Plays sample `index` of the shown bank as the audio library auditions it.
pub(super) fn play_sample(editor: &mut Editor, index: u32) -> Result<(), String> {
    let (_, _, header, body) = shown_bank(editor)?;
    let pcm = sample_pcm(&header, &body, index)?;
    editor.views.sound.player.play(&pcm)
}

/// How long a preview note is held: one pass of the tone's sample at the note, at least
/// [`NOTE_HOLD_SECONDS`] and at most [`NOTE_HOLD_LIMIT`]. The pass is reckoned in equal temperament, which
/// is near enough for a hold.
fn hold(bank: &Bank, tone: &Tone, note: u8) -> f64 {
    let frames = bank.vags.get(tone.vag as usize).map_or(0, |vag| vag.frames);
    let octaves = (f64::from(tone.center_note) - f64::from(note)) / SEMITONES_PER_OCTAVE;
    let pass = f64::from(frames) / f64::from(VAB_SAMPLE_RATE) * octaves.exp2();
    pass.clamp(NOTE_HOLD_SECONDS, NOTE_HOLD_LIMIT)
}

/// Plays the note picked for tone `block`/`slot` of the shown bank: the tone alone, or with `program`
/// every tone of its program that answers the note.
pub(super) fn play_note(editor: &mut Editor, block: u8, slot: u8, program: bool) -> Result<(), String> {
    let pcm = {
        let (entry, header_index, header, body) = shown_bank(editor)?;
        let bank = Bank::parse(&header, &body).map_err(|error| error.to_string())?;
        let tone = bank.tones.iter().find(|tone| tone.storage_block == block && tone.tone_slot == slot).ok_or("the bank has no such tone")?;
        let note = editor.views.sound.note(&tone_key(&entry, header_index, tone), tone);
        let keys = if program { Keys::Program(u8::try_from(tone.program).map_err(|_| "the tone names no program")?) } else { Keys::Tone { block, slot } };
        note_pcm(&header, &body, &Note { keys, note, hold: hold(&bank, tone, note) })?
    };
    editor.views.sound.player.play(&pcm)
}

/// Renders the sequence with id `sequence` of the shown archive, edits included, and plays it.
pub(super) fn play_sequence(editor: &mut Editor, sequence: u16) -> Result<(), String> {
    let entry = editor.current().ok_or("no entry")?;
    let archive = entry.project.current_archive(entry.archive)?;
    let path = entry.archive.path.0.clone();
    let pcm = sequence_pcm(&path, &archive, u32::from(sequence), SEQUENCE_PREVIEW_SECONDS).map_err(|error| error.to_string())?;
    editor.views.sound.player.play(&pcm)
}
