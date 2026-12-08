//! Shared canvas, palette bar and view-shell components for the GPUI pixel/grid views.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{AnyElement, Bounds, Context, Div, ElementId, IntoElement, Pixels, Point, SharedString, Stateful, Window, canvas, div, fill, point, prelude::*, px, rgba, size};

use crate::app::Editor;
use crate::theme::{BACKGROUND, MUTED, color};
use crate::widgets::{GAP, GAP_SMALL, mono, outline, separator, swatch, tip};

/// Alpha value of a transparent pixel (skipped when painting quads).
const TRANSPARENT: u8 = 0;
/// Outline stroke thickness, in screen pixels.
const OUTLINE: f32 = 1.0;
/// Half-arm length of an origin cross, in screen pixels.
const CROSS: f32 = 6.0;

/// Paints RGBA pixels at `zoom` screen pixels per texel, batching horizontal runs of equal pixels
/// and skipping rows outside the current clip mask.
pub fn paint_pixels(window: &mut Window, area: Bounds<Pixels>, pixels: &[[u8; 4]], width: usize, zoom: f32) {
    if width == 0 {
        return;
    }
    let visible = window.content_mask().bounds;
    let texel = px(zoom);
    let first = ((visible.origin.y - area.origin.y) / texel).floor().max(0.0) as usize;
    let last = ((visible.origin.y + visible.size.height - area.origin.y) / texel).ceil().max(0.0) as usize;

    for (y, row) in pixels.chunks(width).enumerate().take(last).skip(first) {
        let mut x = 0;
        while x < row.len() {
            let start = x;
            while x < row.len() && row[x] == row[start] {
                x += 1;
            }
            let [red, green, blue, alpha] = row[start];
            if alpha == TRANSPARENT {
                continue;
            }
            let origin = point(area.origin.x + texel * start as f32, area.origin.y + texel * y as f32);
            let run = size(texel * (x - start) as f32, texel);
            window.paint_quad(fill(Bounds::new(origin, run), rgba(u32::from_be_bytes([red, green, blue, alpha]))));
        }
    }
}

/// Draws a one-pixel outline around `[left, top, width, height]` in texel coordinates at `zoom`.
pub fn paint_outline(window: &mut Window, area: Bounds<Pixels>, [left, top, width, height]: [f32; 4], zoom: f32, line: u32) {
    let origin = point(area.origin.x + px(left * zoom), area.origin.y + px(top * zoom));
    let (width, height) = (px(width * zoom), px(height * zoom));
    let thin = px(OUTLINE);
    let colour = rgba(line);
    for (at, extent) in
        [(origin, size(width, thin)), (point(origin.x, origin.y + height - thin), size(width, thin)), (origin, size(thin, height)), (point(origin.x + width - thin, origin.y), size(thin, height))]
    {
        window.paint_quad(fill(Bounds::new(at, extent), colour));
    }
}

/// Draws a cross at `(x, y)` in texel coordinates at `zoom`.
pub fn paint_cross(window: &mut Window, area: Bounds<Pixels>, (x, y): (i32, i32), zoom: f32, line: u32) {
    let centre = point(area.origin.x + px(x as f32 * zoom), area.origin.y + px(y as f32 * zoom));
    let (arm, thin) = (px(CROSS), px(OUTLINE));
    window.paint_quad(fill(Bounds::new(point(centre.x - arm, centre.y), size(arm * 2.0, thin)), rgba(line)));
    window.paint_quad(fill(Bounds::new(point(centre.x, centre.y - arm), size(thin, arm * 2.0)), rgba(line)));
}

/// Maps a window pointer `position` onto a `(width, height)` grid painted inside `area` at `cell`
/// screen pixels per cell.
pub fn grid_hit(area: Bounds<Pixels>, position: Point<Pixels>, width: usize, height: usize, cell: f32) -> Option<(usize, usize)> {
    let (x, y) = (position.x - area.origin.x, position.y - area.origin.y);
    if x < Pixels::ZERO || y < Pixels::ZERO {
        return None;
    }
    let step = px(cell);
    let (x, y) = ((x / step) as usize, (y / step) as usize);
    (x < width && y < height).then_some((x, y))
}

type Overlay = Box<dyn Fn(&mut Window, Bounds<Pixels>)>;

/// A sized GPUI pixel canvas with optional bounds measurement and custom overlay painting.
pub struct PixelCanvas {
    pixels: Vec<[u8; 4]>,
    width: usize,
    height: usize,
    zoom: f32,
    measure: Option<Rc<Cell<Bounds<Pixels>>>>,
    overlay: Option<Overlay>,
}

impl PixelCanvas {
    pub fn new(pixels: Vec<[u8; 4]>, width: usize, height: usize, zoom: f32) -> Self {
        Self { pixels, width, height, zoom, measure: None, overlay: None }
    }

    pub fn measure(mut self, bounds: &Rc<Cell<Bounds<Pixels>>>) -> Self {
        self.measure = Some(Rc::clone(bounds));
        self
    }

    pub fn overlay(mut self, paint: impl Fn(&mut Window, Bounds<Pixels>) + 'static) -> Self {
        self.overlay = Some(Box::new(paint));
        self
    }

    pub fn build(self) -> impl IntoElement {
        let Self { pixels, width, height, zoom, measure, overlay } = self;
        canvas(
            move |area, _, _| {
                if let Some(bounds) = &measure {
                    bounds.set(area);
                }
            },
            move |area, (), window, _| {
                paint_pixels(window, area, &pixels, width, zoom);
                if let Some(paint) = &overlay {
                    paint(window, area);
                }
            },
        )
        .w(px(width as f32 * zoom))
        .h(px(height as f32 * zoom))
        .flex_none()
    }
}

/// A scrollable viewport container on the view background.
pub fn scroll_surface(id: impl Into<ElementId>, child: impl IntoElement) -> Stateful<Div> {
    div().id(id).flex_1().min_h_0().overflow_scroll().bg(color(BACKGROUND)).child(child)
}

/// A tight background frame around a fixed-size canvas.
pub fn framed(child: impl IntoElement) -> Div {
    div().flex_none().p(px(GAP_SMALL)).bg(color(BACKGROUND)).child(child)
}

/// One swatch entry in a [`PaletteBar`].
pub struct Swatch {
    pub rgba: [u8; 4],
    pub tooltip: String,
    pub selected: bool,
    pub edited: bool,
}

/// A horizontal row of clickable colour swatches with selection and edit outlines.
pub struct PaletteBar {
    id: &'static str,
    label: Div,
    swatches: Vec<Swatch>,
    side: f32,
    gap: f32,
    wrap: bool,
    id_base: usize,
}

impl PaletteBar {
    pub fn new(id: &'static str, label: Div, swatches: Vec<Swatch>, side: f32, gap: f32) -> Self {
        Self { id, label, swatches, side, gap, wrap: true, id_base: 0 }
    }

    pub fn nowrap(mut self) -> Self {
        self.wrap = false;
        self
    }

    pub fn id_base(mut self, base: usize) -> Self {
        self.id_base = base;
        self
    }

    pub fn build(self, cx: &mut Context<Editor>, on_pick: impl Fn(&mut Editor, usize) + 'static) -> Div {
        let on_pick = Rc::new(on_pick);
        let mut row = div().flex().items_center().gap(px(self.gap)).child(self.label);
        if self.wrap {
            row = row.flex_wrap();
        }
        for (index, item) in self.swatches.into_iter().enumerate() {
            let pick = Rc::clone(&on_pick);
            row = row.child(swatch((self.id, self.id_base + index), item.rgba, self.side, outline(item.selected, item.edited)).tooltip(tip(item.tooltip)).on_click(cx.listener(
                move |editor, _, _, cx| {
                    pick(editor, index);
                    cx.notify();
                },
            )));
        }
        row
    }
}

/// The standard vertical flex shell shared by the editor's views.
pub struct View {
    root: Div,
}

impl View {
    pub fn new() -> Self {
        Self { root: div().flex().flex_col().flex_1().min_h_0().gap(px(GAP)) }
    }

    pub fn child(mut self, element: impl IntoElement) -> Self {
        self.root = self.root.child(element);
        self
    }

    pub fn separator(self) -> Self {
        self.child(separator(false))
    }

    pub fn status(self, text: impl Into<SharedString>) -> Self {
        self.child(mono(text).text_color(color(MUTED)))
    }

    pub fn into_any_element(self) -> AnyElement {
        self.root.into_any_element()
    }
}
