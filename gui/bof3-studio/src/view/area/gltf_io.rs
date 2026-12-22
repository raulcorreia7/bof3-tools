//! Binary glTF export and import for an area's terrain heights, cells, actors, zones, and encounters.

use bof3_formats::field::setup::{self, Placement};
use bof3_formats::gltf::{self, Node};
use bof3_formats::map::draw::ground;
use bof3_formats::map::terrain;
use serde_json::json;

use super::model::Area;
use super::{keep_replay, revision, shown_area};
use crate::app::Editor;

/// The name of actor `index`'s node in the glTF.
fn actor_node(index: usize) -> String {
    format!("actor {index}")
}

/// The area as a binary glTF: the terrain mesh with its grey levels as vertex colours
/// ([`terrain::glb_of_bundle`]), then named nodes. `cells` holds the byte codes and the battle grid;
/// `actors` holds one `actor N` node per actor, at its place on the ground; `encounters` holds the
/// formations and one `zone N` node per zone row, at the rectangle's centre. The mesh's units are a
/// cell across and a height step of `HEIGHT_SCALE` up.
pub fn export(area: &Area, name: &str) -> Option<Vec<u8>> {
    let bundle = &area.bundle;
    let mut cells = terrain::cells_node(bundle);
    if area.battle.is_some() {
        let values: Vec<u8> = (0..bundle.cells.len()).filter_map(|cell| area.battle_value(cell)).collect();
        cells.extras["battle"] = json!(values);
        cells.extras["battle_reader"] = json!("func_801C6FD4, func_801C7518");
    }

    let program = area.program.as_ref().map_or(&[][..], |(_, bytes)| bytes.as_slice());
    let actors = area
        .actor_list()
        .iter()
        .enumerate()
        .map(|(index, actor)| {
            let Placement { x2, y2, facing, scene } = actor.placement;
            Node {
                name: actor_node(index),
                translation: Some([(f32::from(x2) + 1.0) / 2.0, ground(bundle, x2, y2) as f32, (f32::from(y2) + 1.0) / 2.0]),
                extras: json!({
                    "type": actor.record.record_type,
                    "record": actor.record.at,
                    "bytes": actor.record.bytes(program),
                    "handler": actor.record.layout().handler,
                    "x2": x2,
                    "y2": y2,
                    "facing": facing,
                    "scene": scene,
                }),
                children: Vec::new(),
            }
        })
        .collect();

    let zones = area.zones.as_ref().map_or(Vec::new(), |zones| {
        zones
            .iter()
            .enumerate()
            .map(|(index, zone)| Node {
                name: format!("zone {index}"),
                translation: Some([(f32::from(zone.first[0]) + f32::from(zone.last[0]) + 1.0) / 2.0, 0.0, (f32::from(zone.first[1]) + f32::from(zone.last[1]) + 1.0) / 2.0]),
                extras: json!({
                    "first": zone.first, "last": zone.last, "rate": zone.rate, "type": zone.zone_type,
                    "seed": zone.seed, "pick": zone.pick, "address": zone.address,
                }),
                children: Vec::new(),
            })
            .collect()
    });
    let formations = area
        .encounter_block()
        .map_or(json!(null), |block| json!(block.encounters.iter().map(|encounter| json!({"enemies": encounter.enemies, "rate": encounter.appearance_rate})).collect::<Vec<_>>()));
    let nodes = [
        cells,
        Node { name: "actors".into(), extras: json!({"reader": "Area_RunSetupStream (emi/etc/game/00@0x801A3E50)"}), children: actors, ..Node::default() },
        Node {
            name: "encounters".into(),
            extras: json!({
                "formations": formations,
                "zones_reader": "func_801B3C3C (emi/etc/game/00@0x801B3C3C)",
                "formations_reader": "Area_PickEncounter (emi/etc/game/00@0x801C6A7C)",
            }),
            children: zones,
            ..Node::default()
        },
    ];
    terrain::glb_of_bundle(bundle, name, &nodes)
}

/// What a glTF carries back: the bundle with the mesh's corner heights ([`terrain::import`]), and the
/// area program with each actor at its `actor N` node. A node's height is not read: the ground gives
/// it. A node off the half-cell grid or outside the map is refused. The program is `None` when no
/// actor moved.
pub fn import(area: &Area, bundle: &[u8], glb: &[u8]) -> Result<(Vec<u8>, Option<Vec<u8>>), String> {
    let rebuilt = terrain::import(glb, bundle).map_err(|error| error.to_string())?;
    let Some((_, original)) = &area.program else { return Ok((rebuilt, None)) };
    let mut program = original.clone();
    for (name, translation) in gltf::read_nodes(glb)? {
        let Some(index) = name.strip_prefix("actor ").and_then(|index| index.parse::<usize>().ok()) else { continue };
        let actor = area.actor_list().get(index).ok_or_else(|| format!("{name}: the area has no such actor"))?;
        let [x, _, z] = translation.ok_or_else(|| format!("{name} has no translation"))?;
        let half = |value: f32| {
            let steps = value * 2.0 - 1.0;
            (steps.fract() == 0.0 && (0.0..=f32::from(u16::MAX)).contains(&steps)).then_some(steps as u16)
        };
        let (Some(x2), Some(y2)) = (half(x), half(z)) else {
            return Err(format!("{name} at ({x}, {z}) is not on the half-cell grid"));
        };
        if actor.placement.x2 == x2 && actor.placement.y2 == y2 {
            continue;
        }
        if usize::from(x2 / 2) >= area.width() || usize::from(y2 / 2) >= area.height() {
            return Err(format!("{name} at ({x}, {z}) is outside the map"));
        }
        program = setup::with_position(&program, &actor.record, x2, y2).map_err(|error| error.to_string())?;
    }
    Ok((rebuilt, (program != *original).then_some(program)))
}

/// Writes back what a glTF carries: the corner heights and the actors' places, as one undo step.
pub(super) fn import_into_editor(editor: &mut Editor, glb: &[u8]) -> Result<String, String> {
    let area = shown_area(editor).ok_or("the area is not read")?;
    let bundle_index = editor.entry.ok_or("no entry is shown")?;
    let archive = editor.archive.as_ref().ok_or("no archive is open")?.path.clone();
    let bundle = editor.current().ok_or("no entry is shown")?.payload().to_vec();
    let (rebuilt, program) = import(&area, &bundle, glb)?;
    let before = revision(editor);
    let written = match (program, area.program.as_ref().map(|(index, _)| *index)) {
        (Some(program), Some(program_index)) => {
            editor.rewrite_entries(&archive, &[bundle_index, program_index], |_| Ok(vec![rebuilt, program]))?;
            Ok("Imported the heights and the actors' places.".into())
        }
        _ => {
            editor.rewrite_entry(&archive, bundle_index, |_| Ok(rebuilt))?;
            Ok("Imported the heights; no actor moved.".into())
        }
    };
    keep_replay(editor, before);
    written
}
