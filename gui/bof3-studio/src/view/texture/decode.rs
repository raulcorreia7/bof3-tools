//! Texture decoding, palette lookup, RGBA rendering, and TIM export/import.

use bof3_emi::texture::{ResidentClutBlock, clut_at};
use bof3_formats::clut::color_rgba;
use bof3_formats::vram as texture_vram;
use psx_formats::gfx::texture::{Depth, texel_indices};

use super::{Source, State};
use crate::app::Editor;
use crate::project::ArchivePath;
use crate::view::Entry;
use crate::view::palette::words as words_of;

/// The brightest level of a 5-bit color channel.
const CHANNEL_MAX: usize = 31;
const GREEN_SHIFT: u32 = 5;
const BLUE_SHIFT: u32 = 10;

/// The colors a texture is drawn with.
pub(super) fn palette(entry: &Entry<'_>, state: &State, depth: Depth) -> Vec<u16> {
    let colors = depth.colors();
    match &state.source {
        Source::Observed(at) => state.observed.get(*at).map(|row| row.words.clone()).unwrap_or_default(),
        Source::Joined(at) => state.joined.get(*at).map(|row| row.words.clone()).unwrap_or_default(),
        Source::Suggested(at) => state.suggested.get(*at).map(|row| row.words.clone()).unwrap_or_default(),
        Source::ClutBlock { block, row } => words_of(entry.sibling(*block)).chunks(colors).nth(*row).map(<[u16]>::to_vec).unwrap_or_default(),
        Source::Grey => (0..colors).map(|index| grey(index, colors)).collect(),
    }
}

/// A 15-bit grey word for palette index `index` of `colors`.
fn grey(index: usize, colors: usize) -> u16 {
    let level = (index * CHANNEL_MAX / (colors - 1)) as u16;
    level | level << GREEN_SHIFT | level << BLUE_SHIFT
}

/// The RGBA pixels of the texture, and the raw value (index or word) under each pixel.
pub(super) fn render(entry: &Entry<'_>, state: &State, words: &[u16]) -> (Vec<[u8; 4]>, Vec<u16>) {
    match state.bits.depth() {
        None => (words.iter().map(|&word| color_rgba(word)).collect(), words.to_vec()),
        Some(depth) => {
            let colors = palette(entry, state, depth);
            let indices = texel_indices(words, depth);
            let pixels = indices.iter().map(|&index| colors.get(usize::from(index)).map_or([0; 4], |&word| color_rgba(word))).collect();
            (pixels, indices.iter().map(|&index| u16::from(index)).collect())
        }
    }
}

/// The file name Export TIM offers: the archive's name and the slot.
pub(super) fn tim_name(entry: &Entry<'_>) -> String {
    let (_, file) = entry.archive.path.split();
    format!("{}-{}.tim", file.trim_end_matches(".EMI").trim_end_matches(".emi"), entry.index)
}

/// The TIM of the texture as the view shows it: 15-bit with no CLUT at 16 bits, else with the shown
/// palette row at its VRAM place. The grey ramp and a bank row outside the palette arena have no
/// place, so they are refused instead of placed at a made-up one.
pub(super) fn tim(entry: &Entry<'_>, state: &State) -> Result<Vec<u8>, String> {
    let Some(depth) = state.bits.depth() else {
        return texture_vram::texture_tim_direct(entry.load_arg(), entry.payload()).map_err(|error| error.to_string());
    };
    let clut = match &state.source {
        Source::Observed(at) => state.observed.get(*at).map(|row| row.clut),
        Source::Joined(at) => state.joined.get(*at).map(|row| row.clut),
        Source::Suggested(at) => state.suggested.get(*at).map(|row| row.clut),
        Source::ClutBlock { block, row } => {
            let load_arg = entry.project.load_arg(entry.archive, *block);
            ResidentClutBlock::new("", *block, load_arg, entry.sibling(*block)).map(|resident| clut_at(resident.block.arena_word + row * depth.colors()))
        }
        Source::Grey => {
            return Err("The grey ramp is no palette row of the game; pick a row or export at 16 bits.".into());
        }
    }
    .ok_or("This palette row has no place in VRAM; pick another row or export at 16 bits.")?;
    let words = palette(entry, state, depth);
    texture_vram::texture_tim_of(entry.load_arg(), entry.payload(), texture_vram::ClutRow { bits: depth.bits(), words: &words, x: clut.x, y: clut.y }).map_err(|error| error.to_string())
}

/// Reads a TIM into entry `key`: its image words become the payload and its image place the load
/// argument, as one undo step. The CLUT block stays in the file: the palette lives in its bank.
pub(super) fn import_tim(editor: &mut Editor, key: &(ArchivePath, usize), bytes: &[u8]) -> Result<String, String> {
    let texture = texture_vram::import_tim(bytes).map_err(|error| error.to_string())?;
    let (archive, index) = key;
    let project = editor.project.as_mut().ok_or("no project is open")?;
    let loaded = project.load(archive)?;
    let current = project.load_arg(&loaded, *index);
    let load_arg = bof3_emi::upload::load_argument(texture.placement, current);
    editor.begin_step();
    let written = editor.rewrite_entry(archive, *index, |_| Ok(texture.payload.clone()));
    if written.is_ok()
        && load_arg != current
        && let Some(project) = editor.project.as_mut()
    {
        project.set_load_arg(&loaded, *index, load_arg);
    }
    editor.end_step();
    written?;
    editor.views.texture.key = None;
    let depth = texture.depth.map_or("15-bit".to_string(), |depth| format!("{}-bit", depth.bits()));
    let clut = if texture.clut.is_some() { "; its CLUT block is not imported, edit the CLUT block" } else { "" };
    Ok(format!(
        "Imported a {depth} TIM: {}×{} words at ({}, {}){clut}.",
        texture.placement.chunks_per_row as usize * psx_formats::gfx::vram::RECTANGLE_SIDE,
        texture.height,
        texture.placement.x(),
        texture.placement.y()
    ))
}
