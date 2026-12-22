//! VAB bank view: sample table, tone table, SoundFont/WAVE export, and WAVE sample replacement.

use bof3_formats::vab::soundfont::export as soundfont;
use bof3_formats::vab::vag::pcm_wav;
use gpui::{AnyElement, Context, div, prelude::*, px};
use psx_formats::vab::{Bank, Tone, Vag};

use super::playback::{play_note, play_sample, stop_button};
use super::{ToneKey, grid_row, stem, text, vab_pair};
use crate::app::Editor;
use crate::fonts;
use crate::view::{Entry, Field, input};
use crate::widgets::{GAP, GAP_SECTION, GAP_SMALL, button, mono, muted, separator, strong};

/// Most height the tone list takes before it scrolls, in pixels.
const TONES_HEIGHT: f32 = 320.0;
/// The size table counts a sample's bytes in units of this many (`wiki: formats/audio#bank-layout`).
const SAMPLE_SIZE_UNIT: usize = 8;
/// Width of a tone's note field, in pixels.
const NOTE_FIELD_WIDTH: f32 = 56.0;
/// The highest MIDI note.
const NOTE_LIMIT: u8 = 127;

pub(super) fn show_bank(editor: &Editor, entry: &Entry<'_>, cx: &mut Context<Editor>) -> AnyElement {
    let Some((header_index, body_index)) = vab_pair(entry) else {
        return muted("No matching VAB header and body in this archive.").into_any_element();
    };
    let header = entry.sibling(header_index);
    let body = entry.sibling(body_index);
    let bank = match Bank::parse(header, body) {
        Ok(bank) => bank,
        Err(error) => return muted(format!("The VAB does not parse: {error}")).into_any_element(),
    };
    let title = format!("{}-{header_index}", stem(entry));
    let state = &editor.views.sound;

    let mut top = div().flex().flex_none().items_center().gap(px(GAP)).child(mono(bank_summary(&bank)));
    let (soundfont_header, soundfont_body, soundfont_title) = (header.to_vec(), body.to_vec(), title.clone());
    top = top.child(button("soundfont", "Export SoundFont…", true).on_click(cx.listener(move |editor, _, _, cx| {
        let bytes = soundfont(&soundfont_header, &soundfont_body, &soundfont_title).map_err(|error| error.to_string());
        editor.save_file(format!("{soundfont_title}.sf2"), bytes, cx);
    })));
    if state.player.is_playing() {
        top = top.child(stop_button(cx));
    }

    let mut samples = div().flex().flex_col().font_family(fonts::mono());
    samples = samples.child(grid_row(["#", "bytes", "frames", "loop"].map(|heading| strong(heading).into_any_element()), false));
    for (at, vag) in bank.vags.iter().filter(|vag| !vag.is_empty()).enumerate() {
        let (sample, wave_name) = (vag.index, format!("{title}-{}.wav", vag.index));
        let play = button(("play", sample), "▶ Play", true).on_click(cx.listener(move |editor, _, _, cx| {
            if let Err(error) = play_sample(editor, sample) {
                editor.status = format!("Play: {error}");
            }
            cx.notify();
        }));
        let wave = button(("wave", sample), "Raw WAVE…", true).on_click(cx.listener(move |editor, _, _, cx| {
            let bytes = raw_sample(editor, sample).and_then(|pcm| pcm_wav(&pcm).map_err(|error| error.to_string()));
            editor.save_file(wave_name.clone(), bytes, cx);
        }));
        let replace = button(("import-wave", sample), "Import WAVE…", true).on_click(cx.listener(move |editor, _, _, cx| {
            import_sample(editor, header_index, body_index, sample, cx);
            cx.notify();
        }));
        let cells = [text(vag.index), text(vag.size), text(vag.frames), text(loop_range(vag)), play.into_any_element(), wave.into_any_element(), replace.into_any_element()];
        samples = samples.child(grid_row(cells, at % 2 == 1));
    }

    let arrow = if state.tones_open { "▾" } else { "▸" };
    let tones_title = div().id("tones").cursor_pointer().child(strong(format!("{arrow} Tones ({})", bank.tones.len()))).on_click(cx.listener(|editor, _, _, cx| {
        editor.views.sound.tones_open = !editor.views.sound.tones_open;
        cx.notify();
    }));
    let mut tones = div().id("tone-list").flex().flex_col().max_h(px(TONES_HEIGHT)).overflow_y_scroll().font_family(fonts::mono());
    if state.tones_open {
        let headings = ["program", "sample", "notes", "center", "volume", "pan", "mode", "play note"];
        tones = tones.child(grid_row(headings.map(|heading| strong(heading).into_any_element()), false));
        for (at, tone) in bank.usable_tones().enumerate() {
            let (block, slot) = (tone.storage_block, tone.tone_slot);
            let key = tone_key(entry, header_index, tone);
            let note = state.note(&key, tone).to_string();
            let field = Field::ToneNote { block, slot };
            let note = input(editor, ("tone-note", at), field, &note, "", Some(NOTE_FIELD_WIDTH), cx);
            let answers = tone.min_note <= tone.max_note;
            let play = |id: &'static str, label: &'static str, program: bool| {
                button((id, at), label, answers).on_click(cx.listener(move |editor, _, _, cx| {
                    if let Err(error) = play_note(editor, block, slot, program) {
                        editor.status = format!("Play: {error}");
                    }
                    cx.notify();
                }))
            };
            let cells = [
                text(tone.program),
                text(tone.vag),
                text(note_range(tone)),
                text(tone.center_note),
                text(tone.vol),
                text(tone.pan),
                text(tone.mode),
                note.into_any_element(),
                play("play-tone", "▶ Tone", false).into_any_element(),
                play("play-program", "▶ Program", true).into_any_element(),
            ];
            tones = tones.child(grid_row(cells, at % 2 == 1));
        }
    }

    div()
        .id("sound")
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .gap(px(GAP_SMALL))
        .overflow_y_scroll()
        .child(top)
        .child(separator(false))
        .child(strong("Samples"))
        .child(samples)
        .child(div().h(px(GAP_SECTION)))
        .child(tones_title)
        .child(tones)
        .into_any_element()
}

/// The frames a sample loops over, or `-`.
fn loop_range(vag: &Vag) -> String {
    if vag.has_loop { format!("{}..{}", vag.loop_start_frame, vag.loop_end_frame) } else { "-".into() }
}

/// The one-line summary of a bank.
fn bank_summary(bank: &Bank) -> String {
    format!("VAB id {}  {} programs  {} tones  {} samples  volume {}  pan {}", bank.id, bank.program_count, bank.tone_count, bank.vag_count, bank.master_vol, bank.master_pan)
}

/// The notes a tone answers, as `low..high`.
fn note_range(tone: &Tone) -> String {
    format!("{}..{}", tone.min_note, tone.max_note)
}

/// The note a tone plays unless the user picks another: its centre note, inside the notes it answers.
pub(super) fn centre_note(tone: &Tone) -> u8 {
    if tone.min_note <= tone.max_note { tone.center_note.clamp(tone.min_note, tone.max_note) } else { tone.center_note }
}

pub(super) fn tone_key(entry: &Entry<'_>, header: usize, tone: &Tone) -> ToneKey {
    (entry.archive.path.0.clone(), header, tone.storage_block, tone.tone_slot)
}

/// The shown bank's header and body, edits included.
pub(super) fn shown_bank(editor: &Editor) -> Result<(Entry<'_>, usize, Vec<u8>, Vec<u8>), String> {
    let entry = editor.current().ok_or("no entry")?;
    let (header, body) = vab_pair(&entry).ok_or("no matching VAB header and body in this archive")?;
    let (header_bytes, body_bytes) = (entry.sibling(header).to_vec(), entry.sibling(body).to_vec());
    Ok((entry, header, header_bytes, body_bytes))
}

/// One pass of sample `index` of the shown bank, decoded as stored: no pitch, envelope or loop.
fn raw_sample(editor: &Editor, index: u32) -> Result<Vec<i16>, String> {
    let (_, _, header, body) = shown_bank(editor)?;
    let bank = Bank::parse(&header, &body).map_err(|error| error.to_string())?;
    bank.decode_vag(&body, index).map_err(|error| error.to_string())
}

/// Sets the note tone `block`/`slot` of the shown bank plays. Returns a status message when the text is
/// not a note the tone answers.
pub fn note_changed(editor: &mut Editor, block: u8, slot: u8, text: &str) -> Option<String> {
    let (key, note) = {
        let (entry, header_index, header, body) = match shown_bank(editor) {
            Ok(shown) => shown,
            Err(error) => return Some(error),
        };
        let bank = Bank::parse(&header, &body).ok()?;
        let tone = bank.tones.iter().find(|tone| tone.storage_block == block && tone.tone_slot == slot)?;
        let rule = format!("The tone answers notes {} to {}.", tone.min_note, tone.max_note);
        match text.trim().parse::<u8>() {
            Ok(note) if note <= NOTE_LIMIT && (tone.min_note..=tone.max_note).contains(&note) => (tone_key(&entry, header_index, tone), note),
            _ => return Some(rule),
        }
    };
    editor.views.sound.notes.insert(key, note);
    None
}

/// The bank's header and body with sample `index` replaced by `vag`, a sample's stored bytes. The header's
/// size table and bank size follow the new length; every other byte of both keeps its value.
fn with_sample(header: &[u8], body: &[u8], index: u32, vag: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
    if index == 0 {
        return Err("sample 0 is the bank's null sample".into());
    }
    let mut bank = Bank::parse(header, body).map_err(|error| error.to_string())?;
    let (offset, size) = bank.vag(index).map(|old| (old.offset as usize, old.size as usize)).map_err(|error| error.to_string())?;
    let (start, end) = (offset, offset + size);
    if end > body.len() {
        return Err(format!("sample {index} runs past the body"));
    }

    let units = u16::try_from(vag.len() / SAMPLE_SIZE_UNIT)
        .ok()
        .filter(|_| vag.len().is_multiple_of(SAMPLE_SIZE_UNIT))
        .ok_or_else(|| format!("a sample is a multiple of {SAMPLE_SIZE_UNIT} bytes, at most {} bytes", usize::from(u16::MAX) * SAMPLE_SIZE_UNIT))?;
    let grown = i64::from(bank.file_size) + vag.len() as i64 - size as i64;
    bank.file_size = u32::try_from(grown).map_err(|_| "the bank size does not fit its word".to_string())?;
    bank.size_table[index as usize] = units;

    let mut new_body = Vec::with_capacity(body.len() - size + vag.len());
    new_body.extend_from_slice(&body[..start]);
    new_body.extend_from_slice(vag);
    new_body.extend_from_slice(&body[end..]);
    Ok((bank.encode_header(), new_body))
}

/// Asks for a WAVE file and puts it in place of sample `index`, rewriting the header and the body as one
/// undo step.
fn import_sample(editor: &mut Editor, header: usize, body: usize, index: u32, cx: &mut Context<Editor>) {
    let Some(entry) = editor.current() else { return };
    let archive = entry.archive.path.clone();
    editor.open_file("WAVE file to import (mono, 16-bit, 44100 Hz)", cx, move |editor, wav| {
        let replaced = editor.rewrite_entries(&archive, &[header, body], |payloads| {
            let vag = bof3_formats::vab::vag::import(&wav).map_err(|error| error.to_string())?;
            let (header, body) = with_sample(payloads[0], payloads[1], index, &vag)?;
            Ok(vec![header, body])
        });
        match replaced {
            Ok(()) => format!("Imported sample {index} from WAVE."),
            Err(error) => format!("Import: {error}"),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use bof3_emi::entry::vab_body_index;
    use bof3_formats::Format;

    /// The bytes of one silent ADPCM block of `fill`, a stand-in for a sample's stored bytes.
    fn block(fill: u8) -> Vec<u8> {
        vec![fill; 16]
    }

    #[test]
    fn a_sample_import_rewrites_the_size_table_and_the_body() {
        let (header, body) = psx_formats::vab::encode_bank(0, &[], &[block(1), block(2), block(3)]).unwrap();
        let longer = [block(9), block(9)].concat();

        let (new_header, new_body) = with_sample(&header, &body, 2, &longer).unwrap();
        assert_eq!(new_body, [block(1), longer.clone(), block(3)].concat());
        let bank = Bank::parse(&new_header, &new_body).unwrap();
        assert_eq!(bank.vag_bytes(&new_body, 2).unwrap(), longer.as_slice());
        assert_eq!(bank.vag_bytes(&new_body, 3).unwrap(), block(3).as_slice());
        assert!(bank.problems().is_empty(), "{:?}", bank.problems());
        assert_eq!(new_header.len(), header.len());
    }

    #[test]
    fn a_sample_import_refuses_what_the_header_cannot_hold() {
        let (header, body) = psx_formats::vab::encode_bank(0, &[], &[block(1)]).unwrap();
        assert!(with_sample(&header, &body, 0, &block(0)).is_err(), "the null sample");
        assert!(with_sample(&header, &body, 2, &block(0)).is_err(), "no sample 2");
        assert!(with_sample(&header, &body, 1, &[0; 12]).is_err(), "not whole units");
        let too_long = vec![0; (usize::from(u16::MAX) + 1) * SAMPLE_SIZE_UNIT];
        assert!(with_sample(&header, &body, 1, &too_long).is_err(), "past the size table's unit");
    }

    /// Every sample of every retail bank, put back in place of itself, leaves the header and the body as
    /// stored. Point `BOF3_DISC_DIR` at an extracted disc; without it the test skips.
    #[test]
    fn every_retail_sample_imports_back_in_place() {
        let Some(disc) = crate::retail_support::retail_disc() else { return };
        let folder = std::env::temp_dir().join(format!("bof3-edit-samples-{}", std::process::id()));
        let mut project = crate::project::Project::open(disc.as_ref(), &folder).expect("project opens");

        let (mut samples, mut failures) = (0, Vec::new());
        for path in project.archives.clone() {
            let archive = project.load(&path).expect("archive loads");
            for header in (0..archive.entries().len()).filter(|&index| archive.formats[index] == Format::VabHeader) {
                let Ok(body) = vab_body_index(archive.entries(), header) else { continue };
                let (header_bytes, body_bytes) = (archive.original(header), archive.original(body));
                let Ok(bank) = Bank::parse(header_bytes, body_bytes) else { continue };
                for vag in bank.vags.iter().filter(|vag| !vag.is_empty()) {
                    let Ok(stored) = bank.vag_bytes(body_bytes, vag.index) else { continue };
                    samples += 1;
                    let back = with_sample(header_bytes, body_bytes, vag.index, stored);
                    if back != Ok((header_bytes.to_vec(), body_bytes.to_vec())) {
                        failures.push(format!("{}#{header} sample {}", path.0, vag.index));
                    }
                }
            }
        }

        let _ = std::fs::remove_dir_all(&folder);
        eprintln!("samples: {} of {samples} do not import back in place", failures.len());
        assert!(samples > 0 && failures.is_empty(), "{:?}", failures.iter().take(8).collect::<Vec<_>>());
    }
}
