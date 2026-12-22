//! Hover descriptions and the right-hand inspector panel for cells, actors, encounters, and zones.

use bof3_emi::text::codec::name_text;
use bof3_formats::encounter::ENCOUNTER_ENEMIES;
use bof3_formats::field::FACINGS;
use bof3_formats::map::codes::{battle_meaning, meaning_of};
use bof3_formats::map::draw::{Face, Quad, Tile, TileField};
use bof3_formats::map::terrain::HEIGHT_SCALE;
use gpui::{Context, Div, div, prelude::*, px};

use super::edit::{half, sharers};
use super::layers::Hit;
use super::model::{Actor, Area};
use super::{Part, Target};
use crate::app::Editor;
use crate::view::{Field, input};
use crate::widgets::{GAP, GAP_SMALL, mono, muted, separator, strong};

/// The width of the side panel and of a number field, in pixels.
const PANEL_WIDTH: f32 = 340.0;
pub(super) const NUMBER_WIDTH: f32 = 56.0;
const WIDE_WIDTH: f32 = 96.0;

/// What the hover line says about a hit: the decoded record and the code that reads it.
pub(super) fn describe(area: &Area, hit: Hit) -> Vec<String> {
    match hit {
        Hit::Quad(index) => area.quads.get(index).map_or_else(Vec::new, |quad| describe_quad(area, quad)),
        Hit::Actor(index) => area.actor_list().get(index).map_or_else(Vec::new, |actor| describe_actor(area, actor)),
    }
}

fn describe_quad(area: &Area, quad: &Quad) -> Vec<String> {
    let cell = quad.cell;
    let (column, row) = area.column_row(cell);
    let code = area.bundle.codes.get(cell).copied().unwrap_or(0);
    let mut lines = vec![format!(
        "Cell x {column} y {row}, {} face. Corners {:?}, a step {HEIGHT_SCALE} units (func_801530D0). Grid value {}.",
        quad.face.label(),
        area.bundle.cells[cell].heights,
        area.bundle.grid[cell],
    )];
    if let Some(tile) = quad.tile {
        let blend = tile.blend.map_or(String::new(), |blend| format!(", semi-transparent mode {}", blend.mode()));
        lines.push(format!(
            "Descriptor {} = {:#010X}: page ({}, {}), CLUT ({}, {}), {}, grey {:#04X}{blend}{}{} (func_80155560).",
            tile.index,
            tile.descriptor,
            tile.page[0],
            tile.page[1],
            tile.clut.x,
            tile.clut.y,
            depth_label(&tile),
            tile.shade,
            if tile.sorted { ", depth-sorted" } else { "" },
            if tile.front { ", front slot" } else { "" },
        ));
    }
    lines.push(match meaning_of(code) {
        Some(meaning) => format!("Code {code:#04X}: {} ({}{}).", meaning.name, meaning.reader, if meaning.matched { "" } else { ", draft C" }),
        None => format!("Code {code:#04X}: unknown, no reader of Area_GetCellCode tests it."),
    });
    if let Some(value) = area.battle_value(cell) {
        lines.push(format!("Battle grid {value}: {} (func_801C7518).", battle_meaning(value)));
    }
    if let Some((index, zone)) = area.zones_at(cell).first() {
        lines.push(format!(
            "Zone row {index} at {:#010X}: cells ({}, {}) to ({}, {}), rate {}, type {}, music {} {} (func_801B3C3C).",
            zone.address, zone.first[0], zone.first[1], zone.last[0], zone.last[1], zone.rate, zone.zone_type, zone.seed, zone.pick
        ));
    }
    lines
}

fn depth_label(tile: &Tile) -> &'static str {
    match tile.depth {
        psx_formats::gfx::texture::Depth::Four => "4-bit",
        psx_formats::gfx::texture::Depth::Eight => "8-bit",
    }
}

fn describe_actor(area: &Area, actor: &Actor) -> Vec<String> {
    let program = area.program.as_ref().map_or(&[][..], |(_, bytes)| bytes.as_slice());
    let bytes: Vec<String> = actor.record.bytes(program).iter().map(|byte| format!("{byte:02X}")).collect();
    let mut lines = vec![
        format!("Type {:X} record at program +{:#06X}, run by {}: {}.", actor.record.record_type, actor.record.at, actor.record.layout().handler, bytes.join(" ")),
        format!(
            "Cell ({}, {}), facing {}, scene id {}.",
            half(actor.placement.x2),
            half(actor.placement.y2),
            actor.placement.facing.map_or("none".into(), |facing| facing.to_string()),
            actor.placement.scene.map_or("none".into(), |id| format!("{id:#06X}")),
        ),
    ];
    match (actor.scene, actor.placement.scene) {
        (Some(scene), _) => lines.push(format!(
            "Scene record: page {}, row {}, CLUT select {:#06X}, mode {}, script section {} (Area_FindSceneRecord).",
            scene.texture_page, scene.texture_v, scene.clut_select, scene.texture_mode, scene.script_section
        )),
        (None, Some(_)) => lines.push("Scene record: unknown, the area's scene table has no row with this id.".into()),
        (None, None) => {}
    }
    if let (Some(facing), Some(scripts)) = (actor.placement.facing, area.facing_scripts.as_ref())
        && let Some([script, flip]) = scripts.get(usize::from(facing))
    {
        lines.push(format!("Facing {facing} starts script {script}, flip {flip} (D_801C839C, func_8015BAC4)."));
    }
    if !actor.record.guards.is_empty() {
        let guards: Vec<String> = actor.record.guards.iter().map(|guard| guard.label()).collect();
        lines.push(format!("Runs under {}.", guards.join(", then ")));
    }
    lines.push("Drawn as a marker: the field sprite draw (Area_DrawObjectSprite) is not decoded yet.".into());
    lines
}

/// The picked record's fields and the area's encounter rows.
pub(super) fn panel(editor: &Editor, area: &Area, cx: &mut Context<Editor>) -> impl IntoElement {
    let mut panel = div().id("area-panel").flex().flex_col().flex_none().w(px(PANEL_WIDTH)).gap(px(GAP_SMALL)).overflow_y_scroll();
    panel = match editor.views.area.picked {
        Some(Target::Face { cell, face }) if cell < area.bundle.cells.len() => panel.child(cell_fields(editor, area, cell, face, cx)),
        Some(Target::Actor(index)) if index < area.actor_list().len() => panel.child(actor_fields(editor, area, index, cx)),
        _ => panel.child(muted("Nothing picked. Click a cell or an actor.")),
    };
    panel.child(separator(false)).child(encounter_fields(editor, area, cx)).child(separator(false)).child(zone_list(area))
}

/// A label and a field on one line.
fn labelled(label: impl Into<gpui::SharedString>, field: impl IntoElement) -> Div {
    div().flex().items_center().gap(px(GAP)).child(div().w(px(WIDE_WIDTH)).child(label.into())).child(field)
}

fn cell_fields(editor: &Editor, area: &Area, cell: usize, face: Face, cx: &mut Context<Editor>) -> Div {
    let (column, row) = area.column_row(cell);
    let mut fields = div().flex().flex_col().gap(px(GAP_SMALL)).child(strong(format!("Cell x {column} y {row}, {} face", face.label())));
    for (corner, height) in area.bundle.cells[cell].heights.iter().enumerate() {
        let text = height.to_string();
        let field = input(editor, ("area-corner", corner), Field::Area(Part::Corner(corner)), &text, "", Some(NUMBER_WIDTH), cx);
        fields = fields.child(labelled(format!("Corner {corner}"), field));
    }
    let code = area.bundle.codes.get(cell).copied().unwrap_or(0);
    fields = fields.child(labelled("Code", input(editor, "area-code", Field::Area(Part::Code), &format!("{code:#04X}"), "", Some(NUMBER_WIDTH), cx)));
    if let Some(value) = area.battle_value(cell) {
        fields = fields.child(labelled("Battle grid", input(editor, "area-battle", Field::Area(Part::Battle), &value.to_string(), "", Some(NUMBER_WIDTH), cx)));
    }

    let Some(quad) = area.quads.iter().find(|quad| quad.cell == cell && quad.face == face) else {
        return fields.child(muted("The face is not drawn, so it has no descriptor."));
    };
    let Some(tile) = quad.tile else {
        return fields.child(muted("The face's descriptor is past the bundle's table."));
    };
    fields = fields
        .child(strong(format!("Descriptor {} = {:#010X}", tile.index, tile.descriptor)))
        .child(muted(format!("{} drawn quads share it; an edit changes them all (func_80155560).", sharers(area, tile.index))));
    for field in TileField::ALL {
        let text = field.get(tile.descriptor).to_string();
        let id = ("area-tile", field as usize);
        fields = fields.child(labelled(field.label(), input(editor, id, Field::Area(Part::Tile(field)), &text, "", Some(NUMBER_WIDTH), cx)));
    }
    fields
}

fn actor_fields(editor: &Editor, area: &Area, index: usize, cx: &mut Context<Editor>) -> Div {
    let actor = &area.actor_list()[index];
    let mut fields = div().flex().flex_col().gap(px(GAP_SMALL)).child(strong(format!("Actor {index}: type {:X} at program +{:#06X}", actor.record.record_type, actor.record.at)));
    for line in describe(area, Hit::Actor(index)) {
        fields = fields.child(muted(line));
    }
    let placement = actor.placement;
    fields = fields
        .child(labelled("Cell x", input(editor, "area-actor-x", Field::Area(Part::ActorX), &half(placement.x2), "", Some(NUMBER_WIDTH), cx)))
        .child(labelled("Cell y", input(editor, "area-actor-y", Field::Area(Part::ActorY), &half(placement.y2), "", Some(NUMBER_WIDTH), cx)));
    if let Some(facing) = placement.facing {
        let hint = format!("0 to {}", FACINGS - 1);
        fields = fields.child(labelled("Facing", input(editor, "area-facing", Field::Area(Part::Facing), &facing.to_string(), &hint, Some(NUMBER_WIDTH), cx)));
    }
    if let Some(scene) = placement.scene {
        fields = fields.child(labelled("Scene id", input(editor, "area-scene", Field::Area(Part::Scene), &format!("{scene:#06X}"), "", Some(WIDE_WIDTH), cx)));
        let ids: Vec<String> = area.scenes.iter().map(|scene| format!("{:#06X}", scene.id)).collect();
        fields = fields.child(muted(format!("The scene table holds {}.", ids.join(", "))));
    }
    fields
}

fn encounter_fields(editor: &Editor, area: &Area, cx: &mut Context<Editor>) -> Div {
    let mut fields = div().flex().flex_col().gap(px(GAP_SMALL)).child(strong("Encounters (Area_PickEncounter)"));
    let Some(block) = area.encounter_block() else {
        return fields.child(muted("The archive has no encounter block at 0x800E4000."));
    };
    let names: Vec<String> = block.enemies.iter().enumerate().map(|(index, enemy)| format!("{index} {}", name_text(&enemy.name))).collect();
    fields = fields.child(muted(format!("Enemies: {}. 255 is an empty slot.", names.join(", "))));
    for (row, encounter) in block.encounters.iter().enumerate() {
        let mut line = div().flex().flex_wrap().items_center().gap(px(GAP_SMALL)).child(div().w(px(GAP * 2.0)).child(row.to_string()));
        for slot in 0..=ENCOUNTER_ENEMIES {
            let value = if slot < ENCOUNTER_ENEMIES { encounter.enemies[slot] } else { encounter.appearance_rate };
            let id = ("area-encounter", row * (ENCOUNTER_ENEMIES + 1) + slot);
            line = line.child(input(editor, id, Field::Area(Part::Encounter { row, slot }), &value.to_string(), "", Some(px_width(slot)), cx));
        }
        fields = fields.child(line);
    }
    fields.child(muted("Eight enemy slots, then the appearance rate."))
}

/// The width of an encounter field: the rate is set apart.
fn px_width(slot: usize) -> f32 {
    if slot == ENCOUNTER_ENEMIES { NUMBER_WIDTH } else { NUMBER_WIDTH / 1.5 }
}

fn zone_list(area: &Area) -> Div {
    let mut list = div().flex().flex_col().gap(px(GAP_SMALL)).child(strong("Encounter zones (func_801B3C3C)"));
    match &area.zones {
        Ok(zones) => {
            for (index, zone) in zones.iter().enumerate() {
                list = list.child(mono(format!(
                    "{index}: ({}, {})-({}, {}) rate {} type {} music {} {}",
                    zone.first[0], zone.first[1], zone.last[0], zone.last[1], zone.rate, zone.zone_type, zone.seed, zone.pick
                )));
            }
            list.child(muted("The zones live in SLUS_004.22, which the project does not rebuild, so they are read only."))
        }
        Err(error) => list.child(muted(format!("Unknown: {error}."))),
    }
}
