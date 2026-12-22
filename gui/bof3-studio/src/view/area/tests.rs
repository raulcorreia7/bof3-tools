//! Unit tests for area edits, rendering, camera presets, and retail disc round-trips.
//! Point `BOF3_DISC_DIR` at an extracted disc to run the retail coverage tests; without it they skip.

use bof3_formats::Format;
use bof3_formats::encounter::{ENCOUNTER_ENEMIES, EncounterBlock};
use bof3_formats::field::AREAS;
use bof3_formats::map::draw::{GAME_CAMERA, TileField, actor_position};
use bof3_formats::map::{CELL_BYTES, Cell, MapBundle};
#[cfg(feature = "gpui-test")]
use gpui::TestAppContext;

use super::camera::{CameraPreset, View, follow};
use super::layers::{self, BACKGROUND, Hit, Layers};
use super::model::{Area, Sources};
use super::{Cache, Target, edit, gltf_io, read_area};
#[cfg(feature = "gpui-test")]
use crate::app::Editor;
use crate::project::{ArchivePath, Project};
#[cfg(feature = "gpui-test")]
use crate::view::Tab;

/// The frame each area renders at in the coverage pass.
const FRAME: (usize, usize) = (160, 120);

/// A 4 x 4 bundle whose inner cells hold descriptor 1.
fn sample_bundle() -> MapBundle {
    let mut grid = vec![0; 16];
    for cell in [5, 6, 9, 10] {
        grid[cell] = 1;
    }
    MapBundle { width: 4, height: 4, cells: vec![Cell { heights: [1; CELL_BYTES] }; 16], codes: vec![0; 16], grid, records: vec![0, 0x0080_0000], ..MapBundle::default() }
}

fn sample_area() -> Area {
    let bundle = sample_bundle().encode();
    let sources = Sources { bundle: &bundle, entries: Vec::new(), area: None, exe: None, game_code: None, vram: None };
    Area::read(&sources).expect("the area reads")
}

#[test]
fn edits_change_only_their_bytes() {
    let payload = sample_bundle().encode();
    assert_eq!(edit::with_corner(&payload, 5, 0, 1).unwrap(), payload, "an unchanged corner writes the same bytes");
    let raised = MapBundle::decode(&edit::with_raised(&payload, 5, 2).unwrap()).unwrap();
    assert_eq!(raised.cells[5].heights, [3; CELL_BYTES]);
    assert_eq!(raised.cells[6], sample_bundle().cells[6]);
    assert!(edit::with_raised(&payload, 5, 127).is_err(), "1 + 127 leaves the byte");

    let coded = edit::with_code(&payload, 6, 0xA7).unwrap();
    assert_eq!(coded.iter().zip(&payload).filter(|(new, old)| new != old).count(), 1);
    let tinted = MapBundle::decode(&edit::with_tile_field(&payload, 1, TileField::Clut, 2).unwrap()).unwrap();
    assert_eq!(tinted.records[1], 0x0280_0000);
    assert!(edit::with_tile_field(&payload, 1, TileField::Page, 9).is_err());

    assert_eq!(edit::with_battle(&[0x12], 1, 7).unwrap(), [0x17]);
    assert_eq!(edit::with_battle(&[0x12], 0, 7).unwrap(), [0x72]);
    assert!(edit::with_battle(&[0x12], 2, 7).is_err());
    assert!(edit::with_battle(&[0x12], 0, 16).is_err());
    assert_eq!((edit::parse_half("3.5"), edit::parse_half("4"), edit::parse_half("x")), (Some(7), Some(8), None));
}

#[test]
fn the_scene_draws_every_quad_and_picks_them() {
    let area = sample_area();
    assert_eq!(area.quads.len(), 4);
    assert!(area.actors.is_err() && area.zones.is_err(), "no executable, so no actors or zones");
    let camera = View::overview(&area).camera(&area);
    let scene = layers::scene(&area, Layers::default(), &camera, None);
    assert_eq!(scene.primitives.len(), 4);
    let frame = psx_render::software::draw(&scene, &camera, 160, 120);
    let drawn = frame.rgba.chunks(4).filter(|pixel| pixel[..3] != BACKGROUND[..3]).count();
    assert!(drawn > 100, "the terrain covers part of the frame ({drawn} pixels)");
    let centre = psx_render::pick(&scene, &camera, (160, 120), [80.0, 60.0]);
    assert!(matches!(centre.and_then(Hit::of_id), Some(Hit::Quad(_))), "{centre:?}");
}

#[test]
fn the_game_camera_centres_its_point_at_the_view_distance() {
    let area = sample_area();
    let camera = View::Game { x2: 4, y2: 4 }.camera(&area);
    let target = actor_position(&area.bundle, 4, 4).map(|value| value as f32);
    let view = camera.view(target);
    assert!(view[0].abs() < 1e-2 && view[1].abs() < 1e-2, "the point is on the axis: {view:?}");
    assert!((view[2] - GAME_CAMERA.distance as f32).abs() < 1e-2);
    let above = camera.view([target[0], target[1] + 100.0, target[2]]);
    assert!(above[1] < view[1], "a higher point is higher on the screen: {above:?}");
}

#[test]
fn camera_presets_produce_distinct_valid_views() {
    let area = sample_area();
    let target = area.centre();
    let free = CameraPreset::Free.view(&area, None);
    let iso = CameraPreset::Isometric.view(&area, None);
    let top = CameraPreset::TopDown.view(&area, None);
    let elev = CameraPreset::Elevation.view(&area, None);
    let game = CameraPreset::Game.view(&area, None);

    assert_eq!(free, View::overview(&area));
    assert_eq!(game, View::game(&area));
    assert_eq!(CameraPreset::Game.view(&area, Some(Target::Face { cell: 5, face: area.quads[0].face })), follow(&area, Some(Target::Face { cell: 5, face: area.quads[0].face })));

    let pitch_of = |view: View| match view {
        View::Orbit { pitch, .. } => pitch,
        View::Game { .. } => panic!("expected orbit view"),
    };
    assert!(pitch_of(top) > pitch_of(free));
    assert!(pitch_of(free) > pitch_of(iso));
    assert!(pitch_of(iso) > pitch_of(elev));
    assert!(pitch_of(elev) > 0.0);

    for preset in CameraPreset::ALL {
        let view = preset.view(&area, None);
        let cam = view.camera(&area);
        let projected = cam.view(target);
        assert!(projected.iter().all(|v| v.is_finite()), "{preset:?} produced non-finite view: {projected:?}");
        assert!(projected[2] > 0.0, "{preset:?} should place centre in front of camera: {projected:?}");
    }
}

/// What the coverage pass counts.
#[derive(Debug, Default, PartialEq)]
struct Coverage {
    areas: usize,
    textured: usize,
    rendered: usize,
    with_actors: usize,
    actors: usize,
    zone_rows: usize,
    with_battle: usize,
    with_encounters: usize,
    exit_cells: usize,
    round_trips: usize,
    gltf_round_trips: usize,
}

fn scratch(name: &str) -> std::path::PathBuf {
    crate::retail_support::scratch("area", name)
}

/// The first map bundle of an archive.
fn bundle_index(project: &mut Project, archive: &ArchivePath) -> Option<usize> {
    project.load(archive).ok()?.formats.iter().position(|format| *format == Format::AreaMapBundle)
}

/// Each edit the view offers, at the value the data already holds, writes the same bytes; a changed
/// value changes only its own bytes. Returns the round trips made.
fn round_trips(area: &Area, bundle: &[u8]) -> usize {
    let mut trips = 0;
    let mut same = |name: &str, rebuilt: Result<Vec<u8>, String>, original: &[u8]| {
        assert_eq!(rebuilt.unwrap_or_else(|error| panic!("{name}: {error}")), original, "{name} rebuilds byte for byte");
        trips += 1;
    };

    let cell = area.quads.first().map_or(0, |quad| quad.cell);
    let corner = area.bundle.cells[cell].heights[1];
    same("corner", edit::with_corner(bundle, cell, 1, corner), bundle);
    same("code", edit::with_code(bundle, cell, area.bundle.codes[cell]), bundle);
    same("raise by 0", edit::with_raised(bundle, cell, 0), bundle);
    if let Some(tile) = area.quads.iter().find_map(|quad| quad.tile) {
        for field in TileField::ALL {
            same("tile field", edit::with_tile_field(bundle, tile.index, field, field.get(tile.descriptor)), bundle);
        }
        let shaded = edit::with_tile_field(bundle, tile.index, TileField::Shade, 0).expect("a shade");
        let differing = shaded.iter().zip(bundle).filter(|(new, old)| new != old).count();
        assert!(differing <= 1, "a shade edit touches one byte of the word, not {differing}");
    }
    let raised = edit::with_raised(bundle, cell, if corner < 0 { 1 } else { -1 }).expect("a step");
    assert_eq!(raised.iter().zip(bundle).filter(|(new, old)| new != old).count(), 4, "four corner bytes");

    if let Some((_, grid)) = &area.battle {
        let value = area.battle_value(cell).expect("a battle value");
        same("battle", edit::with_battle(grid, cell, value), grid);
    }
    if let Some((_, program)) = &area.program {
        for (index, actor) in area.actor_list().iter().enumerate() {
            let placement = actor.placement;
            if usize::from(placement.x2 / 2) < area.width() && usize::from(placement.y2 / 2) < area.height() {
                same("position", edit::with_actor_position(area, index, placement.x2, placement.y2), program);
            }
            if let Some(facing) = placement.facing.filter(|&facing| usize::from(facing) < bof3_formats::field::FACINGS) {
                same("facing", edit::with_actor_facing(area, index, facing), program);
            }
            if let Some(id) = placement.scene.filter(|_| actor.scene.is_some()) {
                same("scene", edit::with_actor_scene(area, index, id), program);
            }
        }
    }
    if let Some((_, block)) = &area.encounters
        && let Ok(parsed) = EncounterBlock::parse(block)
    {
        for (row, encounter) in parsed.encounters.iter().enumerate() {
            for (slot, &enemy) in encounter.enemies.iter().enumerate() {
                assert!(enemy == edit::EMPTY_SLOT || usize::from(enemy) < parsed.enemies.len(), "every retail slot names one of the block's enemy records or is empty");
                same("enemy", edit::with_encounter(block, row, slot, enemy), block);
            }
            same("rate", edit::with_encounter(block, row, ENCOUNTER_ENEMIES, encounter.appearance_rate), block);
        }
    }
    trips
}

#[test]
fn every_retail_area_reads_renders_and_round_trips() {
    let Some(disc) = crate::retail_support::retail_disc() else { return };
    let folder = scratch("coverage");
    let mut project = Project::open(&disc, &folder).expect("the disc opens");
    let archives: Vec<ArchivePath> = project.archives.iter().filter(|path| bof3_emi::replay::scenes::area_id(&path.0).is_some()).cloned().collect();
    let mut coverage = Coverage::default();
    for archive in &archives {
        let Some(index) = bundle_index(&mut project, archive) else { continue };
        let mut cache = Cache::default();
        let area = read_area(&mut project, archive, index, &mut cache).unwrap_or_else(|error| panic!("{}: {error}", archive.0));
        coverage.areas += 1;
        coverage.textured += usize::from(!area.vram.is_empty() && area.unwritten == 0);
        let actors = area.actors.as_ref().unwrap_or_else(|error| panic!("{}: {error}", archive.0));
        coverage.with_actors += usize::from(!actors.is_empty());
        coverage.actors += actors.len();
        coverage.zone_rows += area.zones.as_ref().map_or(0, Vec::len);
        coverage.with_battle += usize::from(area.battle.is_some());
        coverage.with_encounters += usize::from(area.encounter_block().is_some());
        coverage.exit_cells += area.quads.iter().filter(|quad| quad.face == bof3_formats::map::draw::Face::Top).filter(|quad| bof3_formats::map::codes::is_exit(area.bundle.codes[quad.cell])).count();

        let layers = Layers { codes: true, ..Layers::default() };
        let camera = View::overview(&area).camera(&area);
        let scene = layers::scene(&area, layers, &camera, None);
        let frame = psx_render::software::draw(&scene, &camera, FRAME.0, FRAME.1);
        let drawn = frame.rgba.chunks(4).filter(|pixel| pixel[..3] != BACKGROUND[..3]).count();
        coverage.rendered += usize::from(drawn > 0);

        let bundle = project.payload(project.loaded(archive).expect("loaded"), index).to_vec();
        coverage.round_trips += round_trips(&area, &bundle);

        let glb = gltf_io::export(&area, &archive.0).expect("a glb");
        let (rebuilt, program) = gltf_io::import(&area, &bundle, &glb).unwrap_or_else(|error| panic!("{}: {error}", archive.0));
        assert_eq!(rebuilt, bundle, "{}: the heights come back byte for byte", archive.0);
        assert!(program.is_none(), "{}: no actor moves", archive.0);
        coverage.gltf_round_trips += 1;
    }
    eprintln!("{coverage:?}");
    // Every setup stream walks; one places no actor, and the 7 type C records have no position, so
    // 5,280 of the 5,287 records are actors.
    let expected = Coverage {
        areas: AREAS,
        textured: AREAS,
        rendered: AREAS,
        with_actors: AREAS - 1,
        actors: 5280,
        zone_rows: bof3_formats::field::ZONE_ROWS,
        with_battle: AREAS,
        with_encounters: AREAS,
        exit_cells: 4894,
        round_trips: 32220,
        gltf_round_trips: AREAS,
    };
    assert_eq!(coverage, expected);
    let _ = std::fs::remove_dir_all(&folder);
}

/// The 3D tab of a retail area reads its field data and draws a frame.
#[cfg(feature = "gpui-test")]
#[gpui::test]
fn a_retail_area_draws_in_3d(cx: &mut TestAppContext) {
    let Some(disc) = crate::retail_support::retail_disc() else { return };
    let folder = scratch("view");
    let project = folder.clone();
    let (editor, cx) = cx.add_window_view(|_, cx| Editor::new(Some(disc), Some(project), cx));
    editor.update(cx, |editor, _| {
        editor.select_archive(&ArchivePath("BIN/WORLD00/AREA001.EMI".into()));
        let index = editor.archive.as_ref().expect("the area loads").formats.iter().position(|format| *format == Format::AreaMapBundle);
        editor.select_entry(index.expect("the area has a map bundle"));
        editor.tab = Tab::Area;
    });
    cx.update(|window, cx| window.draw(cx).clear());
    let (summary, drawn) = editor.update(cx, |editor, _| (editor.views.area.summary(), editor.views.area.drawn()));
    let summary = summary.expect("the area reads");
    assert!(summary.contains("textured from Field: AREA001, 0 quads") && summary.contains(" actors;"), "{summary}");
    assert!(drawn.is_some(), "a frame is drawn");

    // A code edit and an actor facing edit change their own bytes, and undo restores them.
    let (before, after, undone) = editor.update(cx, |editor, _| {
        let area = super::shown_area(editor).expect("the area");
        let cell = area.quads[0].cell;
        let program = area.program.as_ref().expect("a program").0;
        let bundle = editor.current().expect("an entry").index;
        let payloads = |editor: &Editor| {
            let entry = editor.current().expect("an entry");
            (entry.sibling(bundle).to_vec(), entry.sibling(program).to_vec())
        };
        let before = payloads(editor);
        editor.views.area.picked = Some(Target::Face { cell, face: area.quads[0].face });
        let code = area.bundle.codes[cell] ^ 1;
        assert_eq!(super::field_changed(editor, super::Part::Code, &code.to_string()), None);
        let actor = area.actor_list().iter().position(|actor| actor.placement.facing.is_some()).expect("a facing actor");
        let facing = (area.actor_list()[actor].placement.facing.unwrap() + 1) % bof3_formats::field::FACINGS as u8;
        editor.views.area.picked = Some(Target::Actor(actor));
        assert_eq!(super::field_changed(editor, super::Part::Facing, &facing.to_string()), None);
        let after = payloads(editor);
        editor.undo();
        editor.undo();
        (before, after, payloads(editor))
    });
    let changed = |old: &[u8], new: &[u8]| old.iter().zip(new).filter(|(a, b)| a != b).count();
    assert_eq!(changed(&before.0, &after.0), 1, "one code byte");
    assert_eq!(changed(&before.1, &after.1), 1, "one facing byte");
    assert_eq!(undone, before, "undo restores both entries");
    let _ = std::fs::remove_dir_all(&folder);
}
