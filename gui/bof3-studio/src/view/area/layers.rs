//! Area overlay layers, scene primitive generation, hit ids, and layer toggle controls.

use bof3_formats::field::Zone;
use bof3_formats::map::codes::{is_exit, meaning_of};
use bof3_formats::map::draw::{Face, Quad, Tile, actor_position};
use bof3_formats::map::terrain::HEIGHT_SCALE;
use gpui::{Context, Div, prelude::*};
use psx_formats::gfx::texture::Color;
use psx_render::math;
use psx_render::{Blend, Camera, Primitive, Scene, Texture};

use super::model::{Actor, Area};
use crate::app::Editor;
use crate::widgets::checkbox;

/// How far an overlay floats above the terrain, in renderer units, so it does not fight the tiles.
const OVERLAY_LIFT: f32 = 2.0;
/// An actor marker's width and height, and its facing arrow's length and half width, in renderer units.
const MARKER_WIDTH: f32 = 48.0;
const MARKER_HEIGHT: f32 = 96.0;
const ARROW_LENGTH: f32 = 80.0;
const ARROW_HALF: f32 = 16.0;
/// The alpha of a cell overlay and of an actor marker.
const OVERLAY_ALPHA: u8 = 110;
const MARKER_ALPHA: u8 = 220;
/// The colours the view adds: the frame's background, an exit, and what is picked.
pub const BACKGROUND: [u8; 4] = [0x16, 0x18, 0x1E, 0xFF];
const EXIT_COLOUR: [u8; 4] = [0xFF, 0x40, 0x40, 0xC0];
const PICKED_COLOUR: [u8; 4] = [0xFF, 0xE6, 0x50, 0x90];
/// What a pick id carries in its top byte, and the index below it.
const PICK_TERRAIN: u32 = 1 << 24;
const PICK_ACTOR: u32 = 2 << 24;
const PICK_INDEX: u32 = (1 << 24) - 1;
/// One cell of a 16.16 facing step.
const FIXED_ONE: f32 = 65536.0;

/// What the view shows over the terrain. The cell layers paint in the order below, and the first one
/// that has something to say about a cell colours it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct Layers {
    pub terrain: bool,
    pub exits: bool,
    pub codes: bool,
    pub battle: bool,
    pub zones: bool,
    pub actors: bool,
}

impl Default for Layers {
    fn default() -> Self {
        Self { terrain: true, exits: true, codes: false, battle: false, zones: false, actors: true }
    }
}

/// The switch of one layer in [`Layers`].
type LayerFlag = fn(&mut Layers) -> &mut bool;

const LAYER_TOGGLES: [(&str, &str, LayerFlag); 6] = [
    ("area-terrain", "Tiles", |layers| &mut layers.terrain),
    ("area-exits", "Exits", |layers| &mut layers.exits),
    ("area-codes", "Codes", |layers| &mut layers.codes),
    ("area-battle", "Battle grid", |layers| &mut layers.battle),
    ("area-zones", "Zones", |layers| &mut layers.zones),
    ("area-actors", "Actors", |layers| &mut layers.actors),
];

/// Appends the layer toggle checkboxes to the control bar.
pub(super) fn layer_controls(mut row: Div, layers: Layers, cx: &mut Context<Editor>) -> Div {
    for (id, label, flag) in LAYER_TOGGLES {
        let mut shown = layers;
        let checked = *flag(&mut shown);
        row = row.child(checkbox(id, label, checked).on_click(cx.listener(move |editor, _, _, cx| {
            let value = flag(&mut editor.views.area.layers);
            *value = !*value;
            cx.notify();
        })));
    }
    row
}

/// What a pick names.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Hit {
    /// A terrain quad, by its index in [`Area::quads`].
    Quad(usize),
    /// An actor, by its index in [`Area::actor_list`].
    Actor(usize),
}

impl Hit {
    /// The hit a pick id names.
    pub fn of_id(id: u32) -> Option<Self> {
        let index = (id & PICK_INDEX) as usize;
        match id & !PICK_INDEX {
            PICK_TERRAIN => Some(Hit::Quad(index)),
            PICK_ACTOR => Some(Hit::Actor(index)),
            _ => None,
        }
    }
}

/// The render scene of an area: the terrain, the shown cell layers and the actor markers. The picked
/// quad or actor draws highlighted.
pub fn scene(area: &Area, layers: Layers, camera: &Camera, picked: Option<Hit>) -> Scene {
    let mut primitives = Vec::with_capacity(area.quads.len() * 2);
    for (index, quad) in area.quads.iter().enumerate() {
        let tile = quad.tile.filter(|_| layers.terrain && !area.vram.is_empty());
        primitives.push(terrain(quad, tile, PICK_TERRAIN | index as u32));
    }

    for quad in area.quads.iter().filter(|quad| quad.face == Face::Top) {
        if let Some(colour) = cell_colour(area, layers, quad.cell) {
            primitives.push(overlay(quad, colour));
        }
    }

    if layers.actors {
        for (index, actor) in area.actor_list().iter().enumerate() {
            primitives.extend(marker(area, actor, camera, index, picked == Some(Hit::Actor(index))));
        }
    }

    if let Some(Hit::Quad(index)) = picked
        && let Some(quad) = area.quads.get(index)
    {
        primitives.push(Primitive { depth_test: false, ..overlay(quad, PICKED_COLOUR) });
    }
    Scene { vram: area.vram.clone(), images: Vec::new(), primitives, background: BACKGROUND }
}

/// A terrain quad: textured with its tile, or flat grey when the tile is not drawn.
fn terrain(quad: &Quad, tile: Option<Tile>, id: u32) -> Primitive {
    let corners = quad.corners.map(|corner| corner.map(|value| value as f32));
    match tile {
        Some(tile) => Primitive {
            corners,
            texture: Texture::Vram { page: tile.page, clut: tile.clut, depth: Color::Indexed(tile.depth), uvs: tile.uvs },
            colour: [tile.shade, tile.shade, tile.shade, 0xFF],
            blend: tile.blend.map_or(Blend::Opaque, |blend| Blend::Psx(blend.mode())),
            depth_test: true,
            id: Some(id),
        },
        None => Primitive { corners, texture: Texture::None, colour: untextured(quad), blend: Blend::Opaque, depth_test: true, id: Some(id) },
    }
}

/// The colour the shown layers give a cell, when one of them has something to say about it.
fn cell_colour(area: &Area, layers: Layers, cell: usize) -> Option<[u8; 4]> {
    let code = area.bundle.codes.get(cell).copied().unwrap_or(0);
    if layers.exits && is_exit(code) {
        return Some(EXIT_COLOUR);
    }
    if layers.codes && code != 0 {
        return Some(code_colour(code));
    }
    if layers.battle
        && let Some(value) = area.battle_value(cell).filter(|&value| value != 0)
    {
        return Some(battle_colour(value));
    }
    if layers.zones {
        return area.zones_at(cell).first().map(|(index, zone)| zone_colour(*index, zone));
    }
    None
}

/// The grey of a quad drawn without its texture: by face, lighter for a higher cell.
fn untextured(quad: &Quad) -> [u8; 4] {
    let height = quad.corners.iter().map(|corner| corner[1]).sum::<i32>() / quad.corners.len() as i32;
    let base: i32 = match quad.face {
        Face::Top => 150,
        Face::East => 90,
        Face::South => 110,
    };
    let value = (base + height / HEIGHT_SCALE).clamp(30, 230) as u8;
    [value, value, value, 0xFF]
}

/// A top quad lifted a little and filled with `colour`.
fn overlay(quad: &Quad, colour: [u8; 4]) -> Primitive {
    Primitive { corners: quad.corners.map(|[x, y, z]| [x as f32, y as f32 + OVERLAY_LIFT, z as f32]), texture: Texture::None, colour, blend: Blend::Alpha, depth_test: true, id: None }
}

/// A hue per high nibble of a byte code; a code no reader tests is fainter.
fn code_colour(code: u8) -> [u8; 4] {
    let [red, green, blue] = hue(f32::from(code >> 4) / 16.0);
    let alpha = if meaning_of(code).is_some() { OVERLAY_ALPHA + 60 } else { OVERLAY_ALPHA / 2 };
    [red, green, blue, alpha]
}

/// A hue per battle reach class (`1`-`4`, `5`-`8`, `9`-`12`, and above).
fn battle_colour(value: u8) -> [u8; 4] {
    let [red, green, blue] = hue(f32::from((value - 1) / 4) / 4.0 + 0.1);
    [red, green, blue, OVERLAY_ALPHA]
}

/// A hue per zone row, fainter for a zone of rate 0.
fn zone_colour(index: usize, zone: &Zone) -> [u8; 4] {
    let [red, green, blue] = hue((index as f32 * 0.17).fract());
    let alpha = if zone.rate == 0 { OVERLAY_ALPHA / 2 } else { OVERLAY_ALPHA };
    [red, green, blue, alpha]
}

/// A saturated colour at hue `turn` (0 to 1).
fn hue(turn: f32) -> [u8; 3] {
    let sector = turn.fract() * 6.0;
    let rising = (sector.fract() * 255.0) as u8;
    let falling = 255 - rising;
    match sector as u32 {
        0 => [255, rising, 0],
        1 => [falling, 255, 0],
        2 => [0, 255, rising],
        3 => [0, falling, 255],
        4 => [rising, 0, 255],
        _ => [255, 0, falling],
    }
}

/// An actor's marker: a board that faces the camera, and an arrow on the ground along its facing.
fn marker(area: &Area, actor: &Actor, camera: &Camera, index: usize, picked: bool) -> Vec<Primitive> {
    let base = actor_position(&area.bundle, actor.placement.x2, actor.placement.y2).map(|value| value as f32);
    // The camera's rows are its right and down axes in model space.
    let right = math::scale(camera.rotation[0], MARKER_WIDTH / 2.0);
    let up = math::scale(camera.rotation[1], -MARKER_HEIGHT);
    let corners = [math::add(math::sub(base, right), up), math::add(math::add(base, right), up), math::sub(base, right), math::add(base, right)];
    let [red, green, blue] = hue(f32::from(actor.record.record_type) / 15.0);
    let colour = if picked { [PICKED_COLOUR[0], PICKED_COLOUR[1], PICKED_COLOUR[2], 0xFF] } else { [red, green, blue, MARKER_ALPHA] };
    let mut primitives = vec![Primitive { corners, texture: Texture::None, colour, blend: Blend::Alpha, depth_test: true, id: Some(PICK_ACTOR | index as u32) }];
    if let (Some(facing), Some(steps)) = (actor.placement.facing, area.facings.as_ref())
        && let Some(&[step_x, step_y]) = steps.get(usize::from(facing))
        && (step_x, step_y) != (0, 0)
    {
        let direction = math::normalize([step_x as f32 / FIXED_ONE, 0.0, step_y as f32 / FIXED_ONE]);
        let side = [-direction[2] * ARROW_HALF, 0.0, direction[0] * ARROW_HALF];
        let root = math::add(base, [0.0, 2.0 * OVERLAY_LIFT, 0.0]);
        let tip = math::add(root, math::scale(direction, ARROW_LENGTH));
        primitives.push(Primitive {
            corners: [math::sub(root, side), math::add(root, side), tip, tip],
            texture: Texture::None,
            colour: [colour[0], colour[1], colour[2], 0xFF],
            blend: Blend::Alpha,
            depth_test: false,
            id: None,
        });
    }
    primitives
}
