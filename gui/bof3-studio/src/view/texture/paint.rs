//! Pointer hit-testing and texel painting for the texture view.

use bof3_formats::vram::texture_words;
use gpui::{Pixels, Point};
use psx_formats::gfx::texture::{Depth, texel_indices, texel_words};
use psx_formats::gfx::vram;

use super::State;
use super::decode::render;
use crate::app::Editor;
use crate::view::canvas::grid_hit;

/// The texel under `position`, and its value.
pub(super) fn texel_at(editor: &Editor, position: Point<Pixels>) -> Option<(usize, usize, u16)> {
    let state = &editor.views.texture;
    let entry = editor.current()?;
    let words = texture_words(entry.load_arg(), entry.payload()).ok()?;
    let width = words.width * state.bits.depth().map_or(1, Depth::texels_per_word);
    let (x, y) = grid_hit(state.image.get(), position, width, words.height, state.zoom as f32)?;
    let values = render(&entry, state, &words.words).1;
    Some((x, y, values[y * width + x]))
}

/// Tracks the pointer, and paints the ink at it when `paints`.
pub(super) fn pointer(editor: &mut Editor, position: Point<Pixels>, paints: bool) {
    let hover = texel_at(editor, position);
    editor.views.texture.hover = hover;
    let Some((x, y, _)) = hover.filter(|_| paints) else { return };
    let Some(entry) = editor.current() else { return };
    let Ok(words) = texture_words(entry.load_arg(), entry.payload()) else { return };

    let round_trips = vram::payload_from_grid(words.width, words.height, &words.words).is_ok_and(|bytes| bytes == entry.payload());
    if !round_trips {
        editor.status = "This upload does not round-trip through the rectangle writer; painting is off.".into();
        return;
    }
    if let Some(bytes) = paint(&editor.views.texture, &words.words, words.width, words.height, x, y) {
        editor.set_payload(bytes);
    }
}

/// Writes the ink at texel (`x`, `y`) and returns the new payload, or `None` when nothing changed.
fn paint(state: &State, words: &[u16], width: usize, height: usize, x: usize, y: usize) -> Option<Vec<u8>> {
    let mut words = words.to_vec();
    match state.bits.depth() {
        None => {
            let at = y * width + x;
            if words[at] == state.ink {
                return None;
            }
            words[at] = state.ink;
        }
        Some(depth) => {
            let mut indices = texel_indices(&words, depth);
            let at = y * width * depth.texels_per_word() + x;
            let ink = state.ink.min(depth.colors() as u16 - 1) as u8;
            if indices[at] == ink {
                return None;
            }
            indices[at] = ink;
            words = texel_words(&indices, depth);
        }
    }
    vram::payload_from_grid(width, height, &words).ok()
}
