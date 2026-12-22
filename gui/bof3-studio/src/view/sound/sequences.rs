//! SEP sequence package view: header editing, MIDI export, and MIDI import.

use bof3_formats::sep::midi::export as sequence_midi;
use gpui::{AnyElement, Context, div, prelude::*, px};
use psx_formats::sep::{Package, Sequence};

use super::playback::{play_sequence, stop_button};
use super::{Part, grid_row, stem, text};
use crate::app::Editor;
use crate::view::{Entry, Field, input};
use crate::widgets::{GAP, GAP_SMALL, button, muted, strong};

/// Width of a sequence header field, in pixels.
const HEADER_FIELD_WIDTH: f32 = 72.0;
/// Microseconds in a minute, to show a tempo as beats per minute.
const MICROSECONDS_PER_MINUTE: f64 = 60_000_000.0;

/// A tempo in microseconds per quarter note, as beats per minute.
fn bpm(tempo_us: u32) -> String {
    if tempo_us == 0 { "-".into() } else { format!("{:.1}", MICROSECONDS_PER_MINUTE / f64::from(tempo_us)) }
}

/// The package with header field `part` of sequence `index` set from `text`.
fn with_header(payload: &[u8], index: usize, part: Part, text: &str) -> Result<Vec<u8>, String> {
    let mut package = Package::parse(payload).map_err(|error| error.to_string())?;
    let sequence = package.sequences.get_mut(index).ok_or("the package has no such sequence")?;
    part.set(sequence, text)?;
    Ok(package.encode())
}

/// The package with sequence `index` replaced by the format 0 Standard MIDI File `midi`. The sequence
/// keeps its id, which MIDI does not carry.
fn with_midi(payload: &[u8], index: usize, midi: &[u8]) -> Result<Vec<u8>, String> {
    let mut package = Package::parse(payload).map_err(|error| error.to_string())?;
    let sequence = package.sequences.get_mut(index).ok_or("the package has no such sequence")?;
    *sequence = Sequence::from_midi(midi, sequence.seq_id).map_err(|error| format!("The MIDI file: {error}"))?;
    Ok(package.encode())
}

/// Applies a changed header field of the shown package. Returns a status message when the text cannot be
/// written.
pub fn header_changed(editor: &mut Editor, index: usize, part: Part, text: &str) -> Option<String> {
    let entry = editor.current()?;
    match with_header(entry.payload(), index, part, text) {
        Ok(payload) => {
            editor.set_payload(payload);
            None
        }
        Err(error) => Some(error),
    }
}

/// Asks for a MIDI file and puts it in place of sequence `index` of the shown package.
fn import_midi(editor: &mut Editor, index: usize, cx: &mut Context<Editor>) {
    let Some(entry) = editor.current() else { return };
    let (archive, entry_index) = (entry.archive.path.clone(), entry.index);
    editor.open_file("MIDI file to import", cx, move |editor, midi| match editor.rewrite_entry(&archive, entry_index, |payload| with_midi(payload, index, &midi)) {
        Ok(()) => format!("Imported sequence {index} from MIDI."),
        Err(error) => format!("Import: {error}"),
    });
}

pub(super) fn show_sequences(editor: &Editor, entry: &Entry<'_>, cx: &mut Context<Editor>) -> AnyElement {
    let payload = entry.payload().to_vec();
    let package = match Package::parse(&payload) {
        Ok(package) => package,
        Err(error) => return muted(format!("The sequence package does not parse: {error}")).into_any_element(),
    };
    let title = format!("{}-{}", stem(entry), entry.index);

    let mut top = div().flex().items_center().gap(px(GAP)).child(strong(format!("{} sequences", package.sequences.len())));
    if editor.views.sound.player.is_playing() {
        top = top.child(stop_button(cx));
    }
    let mut headings = vec![strong("sequence").into_any_element(), strong("id").into_any_element()];
    headings.extend(Part::ALL.map(|part| strong(part.label()).into_any_element()));
    headings.push(strong("BPM").into_any_element());
    let mut list = div().flex().flex_col().gap(px(GAP_SMALL)).child(top).child(grid_row(headings, false));
    for (index, sequence) in package.sequences.iter().enumerate() {
        let (payload, name) = (payload.clone(), format!("{title}-{index}.mid"));
        let midi = button(("midi", index), "MIDI…", true).on_click(cx.listener(move |editor, _, _, cx| {
            let bytes = sequence_midi(&payload, index).map_err(|error| error.to_string());
            editor.save_file(name.clone(), bytes, cx);
        }));
        let id = sequence.seq_id;
        let play = button(("play-sequence", index), "▶ Play", sequence.has_notes()).on_click(cx.listener(move |editor, _, _, cx| {
            if let Err(error) = play_sequence(editor, id) {
                editor.status = format!("Play: {error}");
            }
            cx.notify();
        }));
        let import = button(("import-midi", index), "Import MIDI…", true).on_click(cx.listener(move |editor, _, _, cx| {
            import_midi(editor, index, cx);
            cx.notify();
        }));

        let mut cells = vec![text(index), text(id)];
        for part in Part::ALL {
            let which = Field::SequenceHeader { index, part };
            let id = ("sequence-header", index * Part::ALL.len() + part as usize);
            cells.push(input(editor, id, which, &part.text(sequence), "", Some(HEADER_FIELD_WIDTH), cx).into_any_element());
        }
        cells.extend([text(bpm(sequence.tempo_us)), text(if sequence.has_notes() { "notes" } else { "silent" }), play.into_any_element(), midi.into_any_element(), import.into_any_element()]);
        list = list.child(grid_row(cells, index % 2 == 1));
    }
    list.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bof3_formats::Format;
    use psx_formats::sep::Event;

    /// The end-of-track meta event.
    const END_OF_TRACK: u8 = 0x2F;
    /// The note-on status of channel 0.
    const NOTE_ON: u8 = 0x90;

    /// A package of one sequence: one note, then the end of the track, at 120 BPM in 4/4.
    fn package() -> Vec<u8> {
        let note = Event { status: NOTE_ON, data1: 60, data2: 100, status_byte: true, ..Event::default() };
        let end = Event { status: 0xFF, meta_type: END_OF_TRACK, status_byte: true, ..Event::default() };
        let sequence = Sequence { seq_id: 3, resolution: 48, tempo_us: 500_000, time_num: 4, time_den: 2, events: vec![note, end] };
        Package { sequences: vec![sequence] }.encode()
    }

    #[test]
    fn an_exported_sequence_imports_back_exactly() {
        let payload = package();
        let midi = Package::parse(&payload).unwrap().to_midi(0).unwrap();
        assert_eq!(with_midi(&payload, 0, &midi).unwrap(), payload);
        assert!(with_midi(&payload, 0, b"not a MIDI file").is_err());
    }

    /// Every sequence of every retail package exports to MIDI and imports back to the stored bytes. Point
    /// `BOF3_DISC_DIR` at an extracted disc; without it the test skips.
    #[test]
    fn every_retail_sequence_imports_back_from_its_midi() {
        let Some(disc) = crate::retail_support::retail_disc() else { return };
        let folder = std::env::temp_dir().join(format!("bof3-edit-midi-{}", std::process::id()));
        let mut project = crate::project::Project::open(disc.as_ref(), &folder).expect("project opens");

        let (mut sequences, mut failures) = (0, Vec::new());
        for path in project.archives.clone() {
            let archive = project.load(&path).expect("archive loads");
            for index in (0..archive.entries().len()).filter(|&index| archive.formats[index] == Format::SepPackage) {
                let payload = archive.original(index);
                let package = Package::parse(payload).expect("a retail package parses");
                for sequence in 0..package.sequences.len() {
                    sequences += 1;
                    let back = package.to_midi(sequence).map_err(|error| error.to_string()).and_then(|midi| with_midi(payload, sequence, &midi));
                    if back.as_deref() != Ok(payload) {
                        failures.push(format!("{}#{index} sequence {sequence}", path.0));
                    }
                }
            }
        }

        let _ = std::fs::remove_dir_all(&folder);
        eprintln!("midi: {} of {sequences} sequences do not import back", failures.len());
        assert!(sequences > 0 && failures.is_empty(), "{:?}", failures.iter().take(8).collect::<Vec<_>>());
    }
}
