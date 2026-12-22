//! A texture upload as a paintable image.
//!
//! The upload's VRAM words read at 4, 8 or 16 bits per texel. A 4- or 8-bit texture is drawn with a
//! palette row. The view opens with the strongest evidence it has, in this order: the depth and row
//! the game itself drew the entry with on a route (`bof3_observe`, cached per disc and route under
//! the project's `build/cache/observe/`), a row a rule joins to it in the scene that loads it
//! (`bof3_emi::texture::scene`) or in its archive (`bof3_formats::joins`), and otherwise 16 bits
//! with the reason shown. A suggested row of the scene (`bof3_emi::texture::suggest`), a row of a
//! CLUT block in the same archive and a grey ramp can be picked; a suggestion is listed, never
//! chosen for the user. A route runs in the background and can be cancelled. Painting writes texel
//! indices (or 16-bit colors) back into the words and the words back into the upload's rectangles;
//! Export TIM and Import TIM move the words through a standard TIM file.

mod decode;
mod evidence;
mod paint;

use std::cell::Cell;
use std::rc::Rc;

use bof3_emi::replay::Writer;
use bof3_emi::replay::scenes;
use bof3_emi::texture::suggest;
use bof3_formats::Format;
use bof3_formats::clut::color_rgba;
use bof3_formats::joins::joined_rows;
use bof3_formats::vram::{TextureWords, texture_words};
use bof3_observe::Palette;
use gpui::{AnyElement, Bounds, Context, Div, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, anchored, deferred, div, prelude::*, px};
use psx_formats::gfx::texture::{Clut, Depth};

use self::evidence::Observations;
use super::canvas::{PaletteBar, PixelCanvas, Swatch, View, scroll_surface};
use super::palette::{SWATCH, SWATCH_GAP};
use super::{Entry, Menu, editing_menu};
use crate::app::{Editor, Menu as WindowMenu};
use crate::widgets::{GAP, button, menu_item, menu_panel, mono, muted, separator, slider, tab, tip};

const ZOOM_MIN: u32 = 1;
const ZOOM_MAX: u32 = 16;
const ZOOM_DEFAULT: u32 = 2;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Bits {
    Four,
    Eight,
    Sixteen,
}

impl Bits {
    pub(super) const ALL: [(Bits, &'static str); 3] = [(Bits::Four, "4-bit"), (Bits::Eight, "8-bit"), (Bits::Sixteen, "16-bit")];

    pub(super) fn depth(self) -> Option<Depth> {
        match self {
            Bits::Four => Some(Depth::Four),
            Bits::Eight => Some(Depth::Eight),
            Bits::Sixteen => None,
        }
    }
}

/// A palette row read from the texture's scene: where it is and which entry wrote it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub clut: Clut,
    pub depth: Depth,
    pub words: Vec<u16>,
    /// The entry that wrote the row.
    pub palette: String,
    /// Why the row is listed: the joining rule, or the suggestion's score.
    pub evidence: String,
}

/// Where the colors of a 4- or 8-bit texture come from.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Source {
    /// A palette row the game drew the texture with on a route.
    Observed(usize),
    /// A palette row a rule joins to the texture.
    Joined(usize),
    /// A row the suggestion ranks, which no rule names.
    Suggested(usize),
    /// Row `row` of the CLUT block in entry `block`.
    ClutBlock {
        block: usize,
        row: usize,
    },
    Grey,
}

pub struct State {
    pub(super) key: Option<(String, usize)>,
    pub(super) bits: Bits,
    pub(super) source: Source,
    pub(super) zoom: u32,
    /// The palette index (4/8 bit) or color word (16 bit) the pencil paints.
    pub(super) ink: u16,
    /// The rows the routes drew the texture with, most-drawn first.
    pub(super) observed: Vec<Row>,
    /// The most-drawn way the routes drew the texture, and its evidence.
    pub(super) seen: Option<(Bits, String)>,
    pub(super) joined: Vec<Row>,
    pub(super) suggested: Vec<Row>,
    /// Why the texture opened at 16 bits, when nothing covers it.
    pub(super) reason: Option<String>,
    observations: Observations,
    /// The suggested depth and its score, when no rule joins the texture.
    pub(super) depth_hint: Option<(Bits, f64)>,
    /// The texel under the pointer and its value.
    pub(super) hover: Option<(usize, usize, u16)>,
    zoom_slider: Rc<Cell<Bounds<Pixels>>>,
    pub(super) image: Rc<Cell<Bounds<Pixels>>>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            key: None,
            bits: Bits::Four,
            source: Source::Grey,
            zoom: ZOOM_DEFAULT,
            ink: 0,
            observed: Vec::new(),
            seen: None,
            joined: Vec::new(),
            suggested: Vec::new(),
            reason: None,
            observations: Observations::default(),
            depth_hint: None,
            hover: None,
            zoom_slider: Rc::default(),
            image: Rc::default(),
        }
    }
}

/// Picks the depth and colors the first time an upload is shown: the most-drawn way a cached route
/// saw the game draw it, else a joined row when the scene that loads it or its archive has one.
/// Otherwise the texture stays at 16 bits, the reason is shown and a suggestion is only listed.
pub fn prepare(editor: &mut Editor) {
    let Some(entry) = editor.current() else { return };
    let key = (entry.archive.path.0.clone(), entry.index);
    if editor.views.texture.key.as_ref() == Some(&key) {
        return;
    }
    let (archive, index) = key.clone();
    let (observed, seen) = match editor.project.as_mut() {
        Some(project) => {
            let mut words = |palette: &Palette, clut: Clut, depth: Depth| evidence::live_row(project, palette, clut, depth);
            evidence::observed_rows(&editor.views.texture.observations.cached, &archive, index, &mut words)
        }
        None => (Vec::new(), None),
    };
    let replayed = match (scenes::home(&archive), editor.project.as_mut()) {
        (Some(scene), Some(project)) => Some(super::scene::replay(project, &scene)),
        _ => None,
    };
    let Some(entry) = editor.current() else { return };
    let (joined, suggested, depth_hint, rules) = match &replayed {
        Some(replayed) => {
            let joined = evidence::scene_rows(replayed, Writer::entry(archive.as_str(), index));
            let hint = if joined.is_empty() {
                texture_words(entry.load_arg(), entry.payload()).ok().map(|words| suggest::suggest(&replayed.vram, &words.words, words.width, words.height, &archive))
            } else {
                None
            };
            let rules = format!("no rule of scene {} names it", replayed.scene.name);
            match hint {
                Some(hint) => (joined, evidence::suggestion_rows(replayed, &hint), hint.depths.first().map(evidence::depth_choice), rules),
                None => (joined, Vec::new(), None, rules),
            }
        }
        None => {
            // No default scene loads the archive: the archive-only rule.
            let payloads: Vec<&[u8]> = (0..entry.archive.entries().len()).map(|at| entry.sibling(at)).collect();
            let rows = joined_rows(&archive, entry.archive.entries(), &payloads);
            (evidence::archive_rows(rows.get(&index).cloned().unwrap_or_default()), Vec::new(), None, "no scene loads its archive and no archive rule names it".to_string())
        }
    };
    let state = &mut editor.views.texture;
    state.zoom = ZOOM_DEFAULT;
    state.ink = 0;
    state.hover = None;
    state.reason = None;
    match (&seen, joined.first()) {
        (Some((bits, _)), _) => {
            state.bits = *bits;
            state.source = if *bits == Bits::Sixteen { Source::Grey } else { Source::Observed(0) };
        }
        (None, Some(row)) => {
            state.bits = if row.depth == Depth::Four { Bits::Four } else { Bits::Eight };
            state.source = Source::Joined(0);
        }
        (None, None) => {
            state.bits = Bits::Sixteen;
            state.source = Source::Grey;
            state.reason = Some(format!("Shown at 16 bits: {}, and {rules}.", state.observations.status()));
        }
    }
    state.observed = observed;
    state.seen = seen;
    state.joined = joined;
    state.suggested = suggested;
    state.depth_hint = depth_hint;
    state.key = Some(key);
}

pub fn show(editor: &Editor, entry: &Entry<'_>, cx: &mut Context<Editor>) -> AnyElement {
    evidence::look_up(editor, cx);
    let state = &editor.views.texture;
    let words = match texture_words(entry.load_arg(), entry.payload()) {
        Ok(words) => words,
        Err(error) => return muted(format!("The upload does not decode: {error}")).into_any_element(),
    };

    let texels_per_word = state.bits.depth().map_or(1, Depth::texels_per_word);
    let width = words.width * texels_per_word;
    let height = words.height;
    let pixels = decode::render(entry, state, &words.words).0;
    let zoom = state.zoom as f32;

    let image = PixelCanvas::new(pixels, width, height, zoom).measure(&state.image).build();

    let hover = match state.hover {
        Some((x, y, value)) => format!("x {x}  y {y}  value {value:#X}"),
        None => "Left-click or drag paints; right-click picks the ink.".into(),
    };

    let canvas_area = scroll_surface("texture", image)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|editor, event: &MouseDownEvent, _, cx| {
                paint::pointer(editor, event.position, true);
                cx.notify();
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|editor, event: &MouseDownEvent, _, cx| {
                if let Some((_, _, value)) = paint::texel_at(editor, event.position) {
                    editor.views.texture.ink = value;
                }
                cx.notify();
            }),
        )
        .on_mouse_move(cx.listener(|editor, event: &MouseMoveEvent, _, cx| {
            let paints = event.dragging() && event.pressed_button == Some(MouseButton::Left);
            paint::pointer(editor, event.position, paints);
            cx.notify();
        }));

    View::new().child(controls(editor, entry, &words, cx)).separator().status(hover).child(canvas_area).into_any_element()
}

fn controls(editor: &Editor, entry: &Entry<'_>, words: &TextureWords, cx: &mut Context<Editor>) -> Div {
    let state = &editor.views.texture;

    let mut depth_row =
        div().flex().flex_wrap().items_center().gap(px(GAP)).child(mono(format!("VRAM x {} y {}  {}×{} words", words.x, words.y, words.width, words.height))).child(separator(true)).child("Depth");
    for (bits, label) in Bits::ALL {
        depth_row = depth_row.child(tab(label, label, state.bits == bits).on_click(cx.listener(move |editor, _, _, cx| {
            editor.views.texture.bits = bits;
            cx.notify();
        })));
    }
    let zoom = slider("zoom", state.zoom, ZOOM_MIN..=ZOOM_MAX, &state.zoom_slider, cx, |editor, zoom| {
        editor.views.texture.zoom = zoom;
    });
    depth_row = depth_row.child(separator(true)).child("Zoom").child(zoom).child(mono(format!("{}×", state.zoom)));
    let key = (entry.archive.path.clone(), entry.index);
    depth_row = depth_row
        .child(separator(true))
        .child(button("export-tim", "Export TIM", true).on_click(cx.listener(|editor, _, _, cx| {
            let Some(entry) = editor.current() else { return };
            let (name, bytes) = (decode::tim_name(&entry), decode::tim(&entry, &editor.views.texture));
            editor.save_file(name, bytes, cx);
        })))
        .child(button("import-tim", "Import TIM", true).on_click(cx.listener(move |editor, _, _, cx| {
            let key = key.clone();
            editor.open_file("TIM file to import", cx, move |editor, bytes| decode::import_tim(editor, &key, &bytes).unwrap_or_else(|error| error));
        })));

    let mut column = div().flex().flex_col().flex_none().gap(px(GAP)).child(depth_row).child(evidence::routes(&state.observations, cx));
    if let Some(line) = evidence::evidence(state) {
        column = column.child(muted(line));
    }
    if let Some(hint) = evidence::suggestion(state) {
        let mut line = div().flex().flex_wrap().items_center().gap(px(GAP)).child(muted(hint));
        if let Some(row) = state.suggested.first() {
            let bits = if row.depth == Depth::Four { Bits::Four } else { Bits::Eight };
            line = line.child(button("use-suggestion", "Use", true).on_click(cx.listener(move |editor, _, _, cx| {
                editor.views.texture.bits = bits;
                editor.views.texture.source = Source::Suggested(0);
                cx.notify();
            })));
        }
        column = column.child(line);
    }
    let Some(depth) = state.bits.depth() else {
        return column.child(muted(format!("Ink: color word {:#06X} (right-click a texel to pick)", state.ink)));
    };

    let chooser = button("colors", format!("{} ▾", describe(&state.source, state)), true).on_click(cx.listener(|editor, _, _, cx| {
        editor.menu = Some(WindowMenu::View(Menu::Colors));
        cx.notify();
    }));
    let mut chooser_column = div().flex().flex_col().child(chooser);
    if editing_menu(editor, Menu::Colors) {
        chooser_column = chooser_column.child(deferred(anchored().snap_to_window().child(sources(editor, entry, depth, cx))));
    }
    column = column.child(div().flex().items_center().gap(px(GAP)).child("Colors").child(chooser_column));

    let swatches = decode::palette(entry, state, depth)
        .iter()
        .enumerate()
        .map(|(index, &word)| Swatch { rgba: color_rgba(word), tooltip: format!("index {index}  word {word:#06X}"), selected: usize::from(state.ink) == index, edited: false })
        .collect();
    let inks = PaletteBar::new("ink", div().mr(px(GAP)).child("Ink"), swatches, SWATCH, SWATCH_GAP).build(cx, |editor, index| {
        editor.views.texture.ink = index as u16;
    });
    column.child(inks)
}

/// The open chooser of palette rows: observed, joined, suggested, CLUT block rows, and the grey ramp.
fn sources(editor: &Editor, entry: &Entry<'_>, depth: Depth, cx: &mut Context<Editor>) -> gpui::Stateful<Div> {
    let state = &editor.views.texture;
    let mut choices: Vec<(Source, String, Option<String>)> = Vec::new();
    for (at, row) in state.observed.iter().enumerate().filter(|(_, row)| row.depth == depth) {
        choices.push((Source::Observed(at), label(row, "observed"), Some(row.evidence.clone())));
    }
    for (at, row) in state.joined.iter().enumerate() {
        choices.push((Source::Joined(at), label(row, "joined"), Some(row.evidence.clone())));
    }
    for (at, row) in state.suggested.iter().enumerate().filter(|(_, row)| row.depth == depth) {
        choices.push((Source::Suggested(at), label(row, "suggested"), Some(row.evidence.clone())));
    }
    for (block, format) in entry.archive.formats.iter().enumerate() {
        if *format != Format::ClutBlock {
            continue;
        }
        let rows = entry.sibling(block).len() / 2 / depth.colors();
        for row in 0..rows {
            choices.push((Source::ClutBlock { block, row }, format!("block {block} row {row}"), None));
        }
    }
    choices.push((Source::Grey, "grey ramp".into(), None));

    let mut panel = menu_panel("sources").on_mouse_down_out(cx.listener(|editor, _, _, cx| {
        editor.menu = None;
        cx.notify();
    }));
    for (at, (source, label, evidence)) in choices.into_iter().enumerate() {
        let selected = state.source == source;
        let mut item = menu_item(("source", at), &label, if selected { "●" } else { "" }, true);
        if let Some(evidence) = evidence {
            item = item.tooltip(tip(evidence));
        }
        panel = panel.child(item.on_click(cx.listener(move |editor, _, _, cx| {
            editor.views.texture.source = source.clone();
            editor.menu = None;
            cx.notify();
        })));
    }
    panel
}

/// A scene row's name in the chooser.
pub(super) fn label(row: &Row, what: &str) -> String {
    format!("{what}: {}-bit clut {},{} from {}", row.depth.bits(), row.clut.x, row.clut.y, row.palette)
}

fn describe(source: &Source, state: &State) -> String {
    match source {
        Source::Observed(at) => state.observed.get(*at).map_or("observed row".into(), |row| label(row, "observed")),
        Source::Joined(at) => state.joined.get(*at).map_or("joined row".into(), |row| label(row, "joined")),
        Source::Suggested(at) => state.suggested.get(*at).map_or("suggested row".into(), |row| label(row, "suggested")),
        Source::ClutBlock { block, row } => format!("block {block} row {row}"),
        Source::Grey => "grey ramp".into(),
    }
}
