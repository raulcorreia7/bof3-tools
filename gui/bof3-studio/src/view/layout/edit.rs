//! Moving and resetting VRAM placements in the layout view.

use bof3_emi::replay::Writer;
use bof3_emi::texture::{ARENA_BASE, ARENA_BYTES, ARENA_ROW_WORDS};

use super::rects::{Placed, PlacedType};
use super::short;
use crate::app::Editor;
use crate::project::{ArchivePath, Project};

/// Words one step moves a CLUT block sideways: one 4-bit row.
const PALETTE_STEP: usize = 16;

/// A direction a placement moves in.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Step {
    Left,
    Right,
    Up,
    Down,
}

impl Step {
    pub(super) const ALL: [(Step, &'static str); 4] = [(Step::Left, "◀"), (Step::Right, "▶"), (Step::Up, "▲"), (Step::Down, "▼")];
}

/// The load argument that moves `placed` one step, or why it cannot move.
pub fn moved(project: &Project, placed: &Placed, step: Step) -> Result<u32, String> {
    let (Writer::Entry { archive, slot }, Some(load_arg)) = (&placed.writer, placed.load_arg) else {
        return Err(placed.note.clone());
    };
    let loaded = project.loaded(&ArchivePath(archive.clone())).ok_or("the archive is not loaded")?;
    let payload_bytes = project.payload(loaded, *slot).len();
    match placed.placed_type {
        PlacedType::Code => Err(placed.note.clone()),
        PlacedType::Texture => {
            let place = bof3_emi::upload::descriptor(load_arg);
            let (dx, dy) = match step {
                Step::Left => (-1, 0),
                Step::Right => (1, 0),
                Step::Up => (0, -1),
                Step::Down => (0, 1),
            };
            let column = i16::from(place.column) + dx;
            let row = i16::from(place.row) + dy;
            let rectangles = payload_bytes / psx_formats::gfx::vram::RECTANGLE_BYTES;
            u8::try_from(column)
                .ok()
                .zip(u8::try_from(row).ok())
                .and_then(|(column, row)| place.moved(column, row, rectangles))
                .map(|place| bof3_emi::upload::load_argument(place, load_arg))
                .ok_or_else(|| "a step that way leaves the frame buffer".to_string())
        }
        PlacedType::Palette => {
            let word = (load_arg.wrapping_sub(ARENA_BASE) / 2) as usize;
            let delta = match step {
                Step::Left => -(PALETTE_STEP as isize),
                Step::Right => PALETTE_STEP as isize,
                Step::Up => -(usize::from(ARENA_ROW_WORDS) as isize),
                Step::Down => usize::from(ARENA_ROW_WORDS) as isize,
            };
            let next = word.checked_add_signed(delta).filter(|next| (next + payload_bytes / 2) * 2 <= ARENA_BYTES as usize);
            next.map(|next| ARENA_BASE + 2 * next as u32).ok_or_else(|| "a step that way leaves the palette arena".to_string())
        }
    }
}

/// Moves the placement of `writer` one step.
pub(super) fn move_by(editor: &mut Editor, writer: &Writer, step: Step) {
    let Some(project) = editor.project.as_mut() else { return };
    let Some(cache) = editor.views.layout.cache.clone() else { return };
    let Some(one) = cache.1.iter().find(|placed| placed.writer == *writer) else { return };
    let Writer::Entry { archive, slot } = writer else { return };
    let result = moved(project, one, step).and_then(|load_arg| {
        let loaded = project.load(&ArchivePath(archive.clone()))?;
        project.set_load_arg(&loaded, *slot, load_arg);
        Ok(load_arg)
    });
    editor.status = match result {
        Ok(load_arg) => format!("{} moved: load argument {load_arg:#010x}", short(writer)),
        Err(error) => error,
    };
}

/// Puts the placement of `writer` back to the disc's.
pub(super) fn reset(editor: &mut Editor, writer: &Writer) {
    let (Some(project), Writer::Entry { archive, slot }) = (editor.project.as_mut(), writer) else { return };
    if let Ok(loaded) = project.load(&ArchivePath(archive.clone()))
        && let Some(disc) = loaded.entries().get(*slot).map(|entry| entry.ram_ptr)
    {
        project.set_load_arg(&loaded, *slot, disc);
        editor.status = format!("{} is back where the disc has it", short(writer));
    }
}
