//! The VRAM layout of a scene, in the manner of a texture-packing tool: every texture and palette
//! placement as a labelled rectangle, the collisions between them, and each entry's depth.
//!
//! A studio laid textures and CLUTs out in VRAM by hand and wrote the coordinates into TIM headers.
//! This game states them in two places. A type-3 entry's load argument names its column, row and
//! width; a type-0 CLUT block's load address names where it sits in the palette arena, and the
//! arena reaches VRAM in one upload at (0, 480). Moving either rewrites that one table field, which
//! the project keeps as a placement edit and rebuilds byte for byte when it is set back. Everything
//! else the replay writes (palette words of a compressed block, uploads by named code) is placed by
//! code and cannot move here. The draw sites in the executable and overlays name pages and rows as
//! literals, so a moved texture is no longer found by them; the detail lists those sites.
//!
//! The placements come from the replay's archives with the project's placements applied, not from
//! the VRAM the replay ends with, so an upload a later one overwrites still shows, and the overlap shows.

mod edit;
mod rects;

use std::rc::Rc;

use bof3_emi::replay::Writer;
use bof3_emi::texture::ARENA_ROW_WORDS;
use bof3_emi::texture::ARENA_VRAM_ROW;
use gpui::{AnyElement, Context, Div, Hsla, ParentElement, Styled, div, prelude::*, px, rgba};

#[cfg(not(test))]
pub use self::edit::Step;
#[cfg(test)]
pub use self::edit::{Step, moved};
pub use self::rects::{Collision, Placed, PlacedType, Rect, collisions, placements};
use super::Entry;
use super::canvas::{View, scroll_surface};
use super::scene::Replayed;
use super::vram as frame;
use crate::app::Editor;
use crate::theme::{ACCENT, BACKGROUND, BORDER, MUTED, TEXT, color};
use crate::widgets::{GAP, GAP_SMALL, button, mono, muted, selectable, separator, strong};

/// Words of the frame buffer a row holds, and its rows.
pub(super) const VRAM_WIDTH: u16 = 1024;
pub(super) const VRAM_HEIGHT: u16 = 512;
/// Words between the faint guide lines: a 4-bit texture page is 64 words wide.
const GUIDE_STEP: u16 = 64;
/// Screen size of the label text and the least rectangle width that fits one, in pixels.
const LABEL_SIZE: f32 = 10.0;
const LABEL_MIN: f32 = 28.0;
/// The tallest the placement list grows before it scrolls, in pixels.
const LIST_HEIGHT: f32 = 170.0;
/// Fills, as `0xRRGGBBAA`: a texture, a CLUT block, a placement set in code, a collision.
const TEXTURE_FILL: u32 = 0x4FC3_F750;
const PALETTE_FILL: u32 = 0xFFB7_4D60;
const CODE_FILL: u32 = 0x9696_A050;
const COLLISION_FILL: u32 = 0xFF3B_3BB0;
const SELECTED_LINE: u32 = 0xFFFF_FFFF;

/// The replay, and the placements and collisions read from it.
pub(super) type Cache = (Rc<Replayed>, Rc<Vec<Placed>>, Rc<Vec<Collision>>);

#[derive(Default)]
pub struct State {
    /// The scene replay the placements were read from, and the placements.
    pub(super) cache: Option<Cache>,
    selected: Option<Writer>,
}

/// Replays the shown scene, as the VRAM view does, and reads its placements when the replay changed.
pub fn prepare(editor: &mut Editor) {
    frame::prepare(editor);
    let Some(project) = editor.project.as_ref() else { return };
    let Some(replayed) = editor.views.vram.replayed() else { return };
    let current = editor.views.layout.cache.as_ref().is_some_and(|(seen, _, _)| Rc::ptr_eq(seen, &replayed));
    if current {
        return;
    }
    let placed = placements(project, &replayed);
    let found = collisions(&placed);
    let selected = editor.views.layout.selected.clone();
    // Start on the shown entry's own placement.
    let own = editor.archive.as_ref().zip(editor.entry).map(|(archive, slot)| Writer::entry(archive.path.0.clone(), slot)).filter(|writer| placed.iter().any(|placed| placed.writer == *writer));
    let selected = selected.filter(|writer| placed.iter().any(|placed| placed.writer == *writer)).or(own);
    editor.views.layout.selected = selected;
    editor.views.layout.cache = Some((replayed, Rc::new(placed), Rc::new(found)));
}

/// A short name for a writer: the archive's file and the slot.
pub(super) fn short(writer: &Writer) -> String {
    match writer {
        Writer::Entry { archive, slot } => {
            let name = archive.rsplit('/').next().unwrap_or(archive).trim_end_matches(".EMI");
            format!("{name} #{slot}")
        }
        Writer::Named(name) => name.clone(),
    }
}

fn fill(placed_type: PlacedType) -> Hsla {
    Hsla::from(rgba(match placed_type {
        PlacedType::Texture => TEXTURE_FILL,
        PlacedType::Palette => PALETTE_FILL,
        PlacedType::Code => CODE_FILL,
    }))
}

pub fn show(editor: &Editor, entry: &Entry<'_>, cx: &mut Context<Editor>) -> AnyElement {
    let state = &editor.views.layout;
    let (Some((replayed, placed, found)), Some(zoom)) = (state.cache.clone(), editor.views.vram.zoom()) else {
        return muted("The scene has not been replayed yet.").into_any_element();
    };
    let zoom = zoom as f32;
    let own = Writer::entry(entry.archive.path.0.clone(), entry.index);

    let mut surface = div().relative().flex_none().w(px(f32::from(VRAM_WIDTH) * zoom)).h(px(f32::from(VRAM_HEIGHT) * zoom));
    surface = surface.bg(color(BACKGROUND));
    for step in (GUIDE_STEP..VRAM_WIDTH).step_by(usize::from(GUIDE_STEP)) {
        surface = surface.child(guide(f32::from(step) * zoom, true));
    }
    for step in (GUIDE_STEP..VRAM_HEIGHT).step_by(usize::from(GUIDE_STEP)) {
        surface = surface.child(guide(f32::from(step) * zoom, false));
    }
    // The palette arena reaches VRAM in one upload; its rows are outlined faintly.
    surface = surface.child(
        div()
            .absolute()
            .left(px(0.0))
            .top(px(f32::from(ARENA_VRAM_ROW) * zoom))
            .w(px(f32::from(ARENA_ROW_WORDS) * zoom))
            .h(px(f32::from(VRAM_HEIGHT - ARENA_VRAM_ROW) * zoom))
            .border_1()
            .border_color(color(BORDER)),
    );
    for (at, one) in placed.iter().enumerate() {
        let selected = state.selected.as_ref() == Some(&one.writer);
        for (part, rect) in one.rects.iter().enumerate() {
            let width = f32::from(rect.width) * zoom;
            let mut block = div()
                .id(("layout-place", at * 4 + part))
                .absolute()
                .left(px(f32::from(rect.x) * zoom))
                .top(px(f32::from(rect.y) * zoom))
                .w(px(width))
                .h(px(f32::from(rect.height) * zoom))
                .bg(fill(one.placed_type))
                .border_1()
                .border_color(if selected {
                    Hsla::from(rgba(SELECTED_LINE))
                } else if one.writer == own {
                    color(ACCENT)
                } else {
                    color(BORDER)
                })
                .overflow_hidden()
                .text_size(px(LABEL_SIZE))
                .text_color(color(TEXT))
                .cursor_pointer();
            if part == 0 && width >= LABEL_MIN && f32::from(rect.height) * zoom >= LABEL_SIZE {
                block = block.child(short(&one.writer));
            }
            let writer = one.writer.clone();
            surface = surface.child(block.on_click(cx.listener(move |editor, _, _, cx| {
                editor.views.layout.selected = Some(writer.clone());
                cx.notify();
            })));
        }
    }
    for collision in found.iter() {
        let area = collision.area;
        surface = surface.child(
            div()
                .absolute()
                .left(px(f32::from(area.x) * zoom))
                .top(px(f32::from(area.y) * zoom))
                .w(px(f32::from(area.width) * zoom))
                .h(px(f32::from(area.height) * zoom))
                .bg(Hsla::from(rgba(COLLISION_FILL))),
        );
    }

    let mut view = View::new().child(frame::scene_controls(editor, &replayed, cx)).child(legend(placed.len(), found.len())).separator().child(scroll_surface("layout-surface", surface));
    if !replayed.vram.missing().is_empty() {
        view = view.child(muted(format!("Not on the disc, skipped: {}", replayed.vram.missing().join(", "))));
    }
    view = view.separator().child(list(editor, &placed, &found, cx));
    if let Some(one) = state.selected.as_ref().and_then(|writer| placed.iter().find(|placed| placed.writer == *writer)) {
        view = view.child(detail(editor, one, &placed, &found, cx));
    }
    view.into_any_element()
}

fn guide(at: f32, vertical: bool) -> Div {
    let line = div().absolute().bg(color(BORDER));
    if vertical { line.left(px(at)).top(px(0.0)).w(px(1.0)).h_full() } else { line.top(px(at)).left(px(0.0)).h(px(1.0)).w_full() }
}

fn legend(placements: usize, collisions: usize) -> Div {
    let key = |fill_color: u32, text: &'static str| div().flex().items_center().gap(px(GAP_SMALL)).child(div().w(px(12.0)).h(px(12.0)).bg(Hsla::from(rgba(fill_color)))).child(text);
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(GAP))
        .child(key(TEXTURE_FILL, "texture (load argument)"))
        .child(key(PALETTE_FILL, "CLUT block (load address)"))
        .child(key(CODE_FILL, "set in code, cannot move"))
        .child(key(COLLISION_FILL, "collision"))
        .child(mono(format!("{placements} placements, {collisions} collisions")).text_color(color(MUTED)))
}

/// One line per placement, collisions first named in the line of each side.
fn list(editor: &Editor, placed: &[Placed], found: &[Collision], cx: &mut Context<Editor>) -> impl IntoElement {
    let state = &editor.views.layout;
    let mut rows = div().id("layout-list").flex().flex_col().max_h(px(LIST_HEIGHT)).overflow_y_scroll();
    for (at, one) in placed.iter().enumerate() {
        let hits = found.iter().filter(|collision| collision.first == at || collision.second == at).count();
        let rect = one.rects.first().copied().unwrap_or(Rect { x: 0, y: 0, width: 0, height: 0 });
        let line = format!(
            "{:<22} {:<8} x {:>4} y {:>3}  {:>4}×{:<3} words  {}{}{}",
            short(&one.writer),
            one.placed_type.label(),
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            one.depth,
            if hits > 0 { format!("  COLLIDES x{hits}") } else { String::new() },
            if one.moved() { "  MOVED" } else { "" },
        );
        let writer = one.writer.clone();
        rows = rows.child(selectable(("layout-row", at), state.selected.as_ref() == Some(&one.writer)).child(mono(line)).on_click(cx.listener(move |editor, _, _, cx| {
            editor.views.layout.selected = Some(writer.clone());
            cx.notify();
        })));
    }
    rows
}

/// The selected placement: where it is, what reads it, and the moves.
fn detail(editor: &Editor, one: &Placed, placed: &[Placed], found: &[Collision], cx: &mut Context<Editor>) -> Div {
    let mut column = div().flex().flex_col().flex_none().gap(px(GAP_SMALL)).child(strong(short(&one.writer)));
    for rect in &one.rects {
        column = column.child(mono(format!("VRAM x {} y {}, {}×{} words", rect.x, rect.y, rect.width, rect.height)));
    }
    column = column.child(mono(format!("Depth: {}", one.depth)));
    if let (Some(now), Some(disc)) = (one.load_arg, one.on_disc) {
        let moved = if now == disc { String::new() } else { format!(" (the disc stores {disc:#010x})") };
        column = column.child(mono(format!("Load argument: {now:#010x}{moved}")));
    }
    column = column.child(muted(one.note.clone()));
    for site in &one.sites {
        column = column.child(mono(format!("Read by: {site}")).text_color(color(MUTED)));
    }
    if one.placed_type != PlacedType::Code && !one.sites.is_empty() {
        column = column.child(muted("These sites name the page and row as literals in code. A move changes the data only; patch them to follow it."));
    }
    let at = placed.iter().position(|other| other.writer == one.writer);
    for collision in found.iter().filter(|collision| Some(collision.first) == at || Some(collision.second) == at) {
        let other = &placed[if Some(collision.first) == at { collision.second } else { collision.first }];
        let area = collision.area;
        column = column.child(mono(format!("Collides with {} at x {} y {}, {}×{} words", short(&other.writer), area.x, area.y, area.width, area.height)).text_color(Hsla::from(rgba(COLLISION_FILL))));
    }
    if one.placed_type == PlacedType::Code {
        return column;
    }
    let mut moves = div().flex().items_center().gap(px(GAP_SMALL)).child("Move");
    for (step, label) in Step::ALL {
        let writer = one.writer.clone();
        let allowed = editor.project.as_ref().is_some_and(|project| edit::moved(project, one, step).is_ok());
        let mut control = button(("layout-move", step as usize), label, allowed);
        if allowed {
            control = control.on_click(cx.listener(move |editor, _, _, cx| {
                edit::move_by(editor, &writer, step);
                cx.notify();
            }));
        }
        moves = moves.child(control);
    }
    let writer = one.writer.clone();
    moves = moves.child(separator(true)).child(button("layout-reset", "Back to the disc", one.moved()).on_click(cx.listener(move |editor, _, _, cx| {
        edit::reset(editor, &writer);
        cx.notify();
    })));
    column.child(moves)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{ArchivePath, Project};

    /// AREA024's scene: its texture and block are placed from the type-3 entry and the arena, a move
    /// there and back leaves the project unedited, and the archive rebuilds as it was.
    /// Point `BOF3_DISC_DIR` at an extracted disc; without it the test skips.
    #[test]
    fn a_retail_scene_lays_out_and_moves_back() {
        let Some(disc) = crate::retail_support::retail_disc() else { return };
        let folder = std::env::temp_dir().join(format!("bof3-edit-layout-{}", std::process::id()));
        let mut project = Project::open(disc.as_ref(), &folder).expect("project opens");
        let area = "BIN/WORLD00/AREA024.EMI";
        let scene = bof3_emi::replay::scenes::home(area).expect("the area has a home scene");
        let replayed = super::super::scene::replay(&mut project, &scene);
        let placed = placements(&project, &replayed);

        let texture = placed.iter().find(|placed| placed.writer == Writer::entry(area, 7)).expect("entry 7");
        assert_eq!(texture.placed_type, PlacedType::Texture);
        let rect = texture.rects[0];
        assert!((rect.x..rect.x + rect.width).contains(&704) && (rect.y..rect.y + rect.height).contains(&256));
        assert!(texture.depth.contains("bpp"), "{}", texture.depth);
        let block = placed.iter().find(|placed| placed.writer == Writer::entry(area, 8)).expect("entry 8");
        assert_eq!(block.placed_type, PlacedType::Palette);
        assert!(block.rects.iter().any(|rect| rect.y >= 480));

        let loaded = project.load(&ArchivePath(area.into())).expect("loads");
        let before = project.current_archive(&loaded).expect("rebuilds");
        let right = moved(&project, texture, Step::Right).expect("a step right");
        project.set_load_arg(&loaded, 7, right);
        let again = super::super::scene::replay(&mut project, &scene);
        let now = placements(&project, &again);
        let shifted = now.iter().find(|placed| placed.writer == Writer::entry(area, 7)).expect("entry 7");
        assert_eq!(shifted.rects[0].x, texture.rects[0].x + 32);
        assert!(shifted.moved());
        let back = moved(&project, shifted, Step::Left).expect("a step left");
        project.set_load_arg(&loaded, 7, back);
        assert!(!project.is_dirty() || !project.is_edited(&(loaded.path.clone(), 7)));
        assert_eq!(project.current_archive(&loaded).expect("rebuilds"), before);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
