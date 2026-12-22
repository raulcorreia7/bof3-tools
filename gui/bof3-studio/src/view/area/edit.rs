//! Pure payload edit helpers and interactive drag, stroke, and field-change handlers for areas.

use bof3_formats::encounter::{ENCOUNTER_BYTES, ENCOUNTER_ENEMIES, EncounterBlock, put_encounter};
use bof3_formats::field::FACINGS;
use bof3_formats::field::setup;
use bof3_formats::map::MapBundle;
use bof3_formats::map::draw::TileField;
use gpui::{MouseButton, MouseMoveEvent, Pixels, Point};

use super::camera;
use super::layers::Hit;
use super::model::{Actor, Area};
use super::{Part, Target, Tool, hit_at, keep_replay, revision, shown_area, target_of};
use crate::app::Editor;

/// How far the pointer moves before a press becomes a drag, in pixels.
const DRAG_SLOP: f32 = 3.0;
/// The empty slot of an encounter row.
pub const EMPTY_SLOT: u8 = 0xFF;

/// A press in progress.
#[derive(Clone, Copy, Debug)]
pub(super) struct Drag {
    button: MouseButton,
    start: Point<Pixels>,
    last: Point<Pixels>,
    moved: bool,
    /// The cell the drag last edited, so a stroke edits each cell once.
    cell: Option<usize>,
    /// The actor a move drags.
    actor: Option<usize>,
    /// Whether the drag opened an undo step.
    step: bool,
}

pub(super) fn press(editor: &mut Editor, button: MouseButton, position: Point<Pixels>) {
    editor.stop_editing();
    let hit = hit_at(editor, position);
    let mut drag = Drag { button, start: position, last: position, moved: false, cell: None, actor: None, step: false };
    if button == MouseButton::Left {
        match editor.views.area.tool {
            Tool::Select => {}
            Tool::Move => {
                if let Some(Hit::Actor(index)) = hit {
                    editor.views.area.picked = Some(Target::Actor(index));
                    drag.actor = Some(index);
                    drag.step = true;
                    editor.begin_step();
                }
            }
            _ => {
                drag.step = true;
                editor.begin_step();
                editor.views.area.drag = Some(drag);
                stroke(editor, hit);
                return;
            }
        }
    }
    editor.views.area.drag = Some(drag);
}

pub(super) fn moved(editor: &mut Editor, event: &MouseMoveEvent) {
    let hit = hit_at(editor, event.position);
    editor.views.area.hover = hit;
    let Some(mut drag) = editor.views.area.drag else { return };
    if event.pressed_button != Some(drag.button) {
        finish(editor);
        return;
    }
    let (dx, dy) = (f32::from(event.position.x - drag.last.x), f32::from(event.position.y - drag.last.y));
    let travelled = event.position - drag.start;
    drag.moved |= f32::from(travelled.x).abs() + f32::from(travelled.y).abs() > DRAG_SLOP;
    drag.last = event.position;
    editor.views.area.drag = Some(drag);
    if !drag.moved {
        return;
    }
    match (drag.button, editor.views.area.tool) {
        (MouseButton::Left, Tool::Select) => camera::turn(editor, dx, dy),
        (MouseButton::Left, Tool::Move) if drag.actor.is_some() => stroke(editor, hit),
        (MouseButton::Left, Tool::Move) => camera::turn(editor, dx, dy),
        (MouseButton::Left, _) => stroke(editor, hit),
        _ => camera::pan(editor, dx, dy),
    }
}

pub(super) fn release(editor: &mut Editor, position: Point<Pixels>) {
    let Some(drag) = editor.views.area.drag else { return };
    if drag.button == MouseButton::Left && !drag.moved && editor.views.area.tool == Tool::Select {
        let area = shown_area(editor);
        editor.views.area.picked = hit_at(editor, position).zip(area).and_then(|(hit, area)| target_of(&area, hit));
    }
    finish(editor);
}

fn finish(editor: &mut Editor) {
    if editor.views.area.drag.take().is_some_and(|drag| drag.step) {
        editor.end_step();
    }
}

/// Applies the tool to the cell under the pointer, once per cell a stroke passes.
fn stroke(editor: &mut Editor, hit: Option<Hit>) {
    let Some(area) = shown_area(editor) else { return };
    let Some(cell) = hit.and_then(|hit| match hit {
        Hit::Quad(index) => area.quads.get(index).map(|quad| quad.cell),
        Hit::Actor(_) => None,
    }) else {
        return;
    };
    let Some(mut drag) = editor.views.area.drag else { return };
    if drag.cell == Some(cell) {
        return;
    }
    drag.cell = Some(cell);
    editor.views.area.drag = Some(drag);
    let state = &editor.views.area;
    let result = match state.tool {
        Tool::PaintCode => {
            let ink = state.code_ink;
            rewrite_bundle(editor, |payload| with_code(payload, cell, ink))
        }
        Tool::PaintBattle => {
            let ink = state.battle_ink;
            rewrite_sibling(editor, area.battle.as_ref().map(|(index, _)| *index), "battle grid", |grid| with_battle(grid, cell, ink))
        }
        Tool::Raise => rewrite_bundle(editor, |payload| with_raised(payload, cell, 1)),
        Tool::Lower => rewrite_bundle(editor, |payload| with_raised(payload, cell, -1)),
        Tool::Move => match drag.actor {
            Some(actor) => {
                let (column, row) = area.column_row(cell);
                let (x2, y2) = ((2 * column) as u16, (2 * row) as u16);
                rewrite_program(editor, &area, |area| with_actor_position(area, actor, x2, y2))
            }
            None => Ok(()),
        },
        Tool::Select => Ok(()),
    };
    if let Err(error) = result {
        editor.status = error;
    }
}

fn rewrite_bundle(editor: &mut Editor, edit: impl FnOnce(&[u8]) -> Result<Vec<u8>, String>) -> Result<(), String> {
    let index = editor.entry.ok_or("no entry is shown")?;
    rewrite_sibling(editor, Some(index), "map bundle", edit)
}

fn rewrite_sibling(editor: &mut Editor, index: Option<usize>, what: &str, edit: impl FnOnce(&[u8]) -> Result<Vec<u8>, String>) -> Result<(), String> {
    let index = index.ok_or_else(|| format!("the area has no {what}"))?;
    let archive = editor.archive.as_ref().ok_or("no archive is open")?.path.clone();
    let before = revision(editor);
    editor.rewrite_entry(&archive, index, edit)?;
    keep_replay(editor, before);
    Ok(())
}

fn rewrite_program(editor: &mut Editor, area: &Area, edit: impl FnOnce(&Area) -> Result<Vec<u8>, String>) -> Result<(), String> {
    let index = area.program.as_ref().map(|(index, _)| *index);
    let payload = edit(area)?;
    rewrite_sibling(editor, index, "area program", |_| Ok(payload))
}

/// A number typed as decimal or as `0x` hex.
fn number(text: &str) -> Option<u32> {
    crate::view::parse_number(text).and_then(|value| u32::try_from(value).ok())
}

/// Writes a value the user typed. Returns a status message when it cannot be written.
pub fn field_changed(editor: &mut Editor, part: Part, text: &str) -> Option<String> {
    let byte = || number(text).and_then(|value| u8::try_from(value).ok());
    match part {
        Part::CodeInk => {
            editor.views.area.code_ink = byte()?;
            return None;
        }
        Part::BattleInk => {
            editor.views.area.battle_ink = byte().filter(|&value| value <= 0x0F)?;
            return None;
        }
        _ => {}
    }
    let area = shown_area(editor)?;
    let result = match (part, editor.views.area.picked) {
        (Part::Corner(corner), Some(Target::Face { cell, .. })) => match text.trim().parse::<i8>() {
            Ok(height) => rewrite_bundle(editor, |payload| with_corner(payload, cell, corner, height)),
            Err(_) => Err("A corner height is a number from -128 to 127.".into()),
        },
        (Part::Code, Some(Target::Face { cell, .. })) => match byte() {
            Some(code) => rewrite_bundle(editor, |payload| with_code(payload, cell, code)),
            None => Err("A code is a byte, 0 to 0xFF.".into()),
        },
        (Part::Battle, Some(Target::Face { cell, .. })) => match byte() {
            Some(value) => rewrite_sibling(editor, area.battle.as_ref().map(|(index, _)| *index), "battle grid", |grid| with_battle(grid, cell, value)),
            None => Err("A battle grid value is a nibble, 0 to 15.".into()),
        },
        (Part::Tile(field), Some(Target::Face { cell, face })) => {
            let tile = area.quads.iter().find(|quad| quad.cell == cell && quad.face == face).and_then(|quad| quad.tile);
            match (tile, number(text)) {
                (Some(tile), Some(value)) => rewrite_bundle(editor, |payload| with_tile_field(payload, tile.index, field, value)),
                (None, _) => Err("The face has no descriptor.".into()),
                (_, None) => Err(format!("{} is a number.", field.label())),
            }
        }
        (Part::ActorX | Part::ActorY, Some(Target::Actor(index))) => match parse_half(text) {
            Some(value) => match area.actor_list().get(index).map(|actor| actor.placement) {
                Some(placement) => {
                    let (x2, y2) = if part == Part::ActorX { (value, placement.y2) } else { (placement.x2, value) };
                    rewrite_program(editor, &area, |area| with_actor_position(area, index, x2, y2))
                }
                None => Err("no such actor".into()),
            },
            None => Err("A cell is a whole number, or one ending in .5 for half a cell on.".into()),
        },
        (Part::Facing, Some(Target::Actor(index))) => match byte() {
            Some(facing) => rewrite_program(editor, &area, |area| with_actor_facing(area, index, facing)),
            None => Err(format!("A facing is 0 to {}.", FACINGS - 1)),
        },
        (Part::Scene, Some(Target::Actor(index))) => match number(text).and_then(|value| u16::try_from(value).ok()) {
            Some(scene) => rewrite_program(editor, &area, |area| with_actor_scene(area, index, scene)),
            None => Err("A scene id is a 16-bit number.".into()),
        },
        (Part::Encounter { row, slot }, _) => match byte() {
            Some(value) => rewrite_sibling(editor, area.encounters.as_ref().map(|(index, _)| *index), "encounter block", |block| with_encounter(block, row, slot, value)),
            None => Err("An encounter slot is a byte, 0 to 255.".into()),
        },
        _ => Ok(()),
    };
    result.err()
}

/// A half-cell coordinate as text: `7` is `3.5`.
pub fn half(value: u16) -> String {
    if value & 1 == 1 { format!("{}.5", value / 2) } else { (value / 2).to_string() }
}

/// A half-cell coordinate from text: a whole number or one ending in `.5`.
pub fn parse_half(text: &str) -> Option<u16> {
    let text = text.trim();
    match text.strip_suffix(".5") {
        Some(whole) => whole.parse::<u16>().ok()?.checked_mul(2)?.checked_add(1),
        None => text.parse::<u16>().ok()?.checked_mul(2),
    }
}

/// The bundle with corner `corner` of `cell` set to `height`.
pub fn with_corner(payload: &[u8], cell: usize, corner: usize, height: i8) -> Result<Vec<u8>, String> {
    edit_bundle(payload, |bundle| {
        let record = bundle.cells.get_mut(cell).ok_or("no such cell")?;
        *record.heights.get_mut(corner).ok_or("no such corner")? = height;
        Ok(())
    })
}

/// The bundle with every corner of `cell` moved by `steps`. A corner is a signed byte, so a move that
/// would leave it is refused.
pub fn with_raised(payload: &[u8], cell: usize, steps: i8) -> Result<Vec<u8>, String> {
    edit_bundle(payload, |bundle| {
        let record = bundle.cells.get_mut(cell).ok_or("no such cell")?;
        for height in &mut record.heights {
            *height = height.checked_add(steps).ok_or("a corner height is a signed byte, -128 to 127")?;
        }
        Ok(())
    })
}

/// The bundle with byte code `code` at `cell`.
pub fn with_code(payload: &[u8], cell: usize, code: u8) -> Result<Vec<u8>, String> {
    edit_bundle(payload, |bundle| {
        let cells = bundle.cells.len();
        *bundle.codes.get_mut(cell).filter(|_| cell < cells).ok_or("no such cell")? = code;
        Ok(())
    })
}

/// The bundle with `field` of descriptor `index` set to `value`. Every quad that names the
/// descriptor changes with it.
pub fn with_tile_field(payload: &[u8], index: usize, field: TileField, value: u32) -> Result<Vec<u8>, String> {
    let mut bundle = MapBundle::decode(payload).map_err(|error| error.to_string())?;
    let word = bundle.records.get_mut(index).ok_or("no such descriptor")?;
    *word = field.set(*word, value).ok_or_else(|| {
        let (_, width) = field.bits();
        format!("{} takes 0 to {}", field.label(), (1u32 << width) - 1)
    })?;
    Ok(bundle.encode())
}

/// Decodes the bundle, edits it, and encodes it. The encoder writes the decoded sections back in
/// place, and an edit changes no section's length, so every other byte stays.
fn edit_bundle(payload: &[u8], edit: impl FnOnce(&mut MapBundle) -> Result<(), &'static str>) -> Result<Vec<u8>, String> {
    let mut bundle = MapBundle::decode(payload).map_err(|error| error.to_string())?;
    edit(&mut bundle).map_err(str::to_string)?;
    Ok(bundle.encode())
}

/// How many drawn quads name descriptor `index`.
pub fn sharers(area: &Area, index: usize) -> usize {
    area.quads.iter().filter(|quad| quad.tile.is_some_and(|tile| tile.index == index)).count()
}

/// The battle grid with `cell` set to `value` (`0` to `15`, a nibble).
pub fn with_battle(grid: &[u8], cell: usize, value: u8) -> Result<Vec<u8>, String> {
    if value > 0x0F {
        return Err("a battle grid value is a nibble, 0 to 15".into());
    }
    let mut grid = grid.to_vec();
    let byte = grid.get_mut(cell >> 1).ok_or("the cell is past the battle grid")?;
    *byte = if cell & 1 == 1 { (*byte & 0xF0) | value } else { (*byte & 0x0F) | (value << 4) };
    Ok(grid)
}

/// The area program with actor `actor` at `x2`, `y2` half cells, inside the map.
pub fn with_actor_position(area: &Area, actor: usize, x2: u16, y2: u16) -> Result<Vec<u8>, String> {
    let (actor, program) = actor_and_program(area, actor)?;
    if usize::from(x2 / 2) >= area.width() || usize::from(y2 / 2) >= area.height() {
        return Err(format!("({}, {}) is outside the {} x {} map", half(x2), half(y2), area.width(), area.height()));
    }
    setup::with_position(program, &actor.record, x2, y2).map_err(|error| error.to_string())
}

/// The area program with actor `actor` facing `facing`.
pub fn with_actor_facing(area: &Area, actor: usize, facing: u8) -> Result<Vec<u8>, String> {
    let (actor, program) = actor_and_program(area, actor)?;
    setup::with_facing(program, &actor.record, facing).map_err(|error| error.to_string())
}

/// The area program with actor `actor` naming scene id `scene`, which must be a row of the area's
/// scene table: the id selects the sprite page, CLUT row and script section.
pub fn with_actor_scene(area: &Area, actor: usize, scene: u16) -> Result<Vec<u8>, String> {
    let (actor, program) = actor_and_program(area, actor)?;
    if !area.scenes.iter().any(|record| record.id == scene) {
        return Err(format!("the area's scene table has no row with id {scene:#06X}"));
    }
    setup::with_scene(program, &actor.record, scene).map_err(|error| error.to_string())
}

fn actor_and_program(area: &Area, actor: usize) -> Result<(&Actor, &[u8]), String> {
    let actor = area.actor_list().get(actor).ok_or("no such actor")?;
    let (_, program) = area.program.as_ref().ok_or("the area has no program")?;
    Ok((actor, program))
}

/// The encounter block with slot `slot` of row `row` set: slots `0` to `7` are enemy indexes
/// ([`EMPTY_SLOT`] for none), slot `8` the appearance rate. An index past the block's enemy records
/// is refused.
pub fn with_encounter(block: &[u8], row: usize, slot: usize, value: u8) -> Result<Vec<u8>, String> {
    let parsed = EncounterBlock::parse(block).map_err(|error| error.to_string())?;
    let mut encounter = *parsed.encounters.get(row).ok_or("no such encounter row")?;
    if slot < ENCOUNTER_ENEMIES {
        if value != EMPTY_SLOT && usize::from(value) >= parsed.enemies.len() {
            return Err(format!("enemy {value} is past the block's {} enemy records; {EMPTY_SLOT} empties the slot", parsed.enemies.len()));
        }
        encounter.enemies[slot] = value;
    } else if slot == ENCOUNTER_ENEMIES {
        encounter.appearance_rate = value;
    } else {
        return Err("no such slot".into());
    }
    let mut block = block.to_vec();
    put_encounter(&mut block[row * ENCOUNTER_BYTES..(row + 1) * ENCOUNTER_BYTES], &encounter)?;
    Ok(block)
}
