// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! The field readers over the retail disc: every area's setup stream walks to its end, its records'
//! scene ids name rows of the area's own scene table, the record lengths are the game's own table, and
//! every area has an encounter zone list.

mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

use bof3_emi::replay::scenes::area_id;
use bof3_formats::field::setup::{RECORD_TYPES, walk};
use bof3_formats::field::{AREAS, Executable, GAME_CODE, PROGRAM_ADDRESS, facing_scripts};

use support::{collect_archives, retail_disc};

/// `s_ScriptOpcodeLengths` (`emi/etc/game/00@0x801C8444`) inside `ETC/GAME.EMI`'s code image.
const LENGTHS_ADDRESS: u32 = 0x801C_8444;
/// The scene table's load address and the size of its records.
const SCENE_TABLE: u32 = 0x800E_3800;
const SCENE_RECORD: usize = 8;

/// Each entry's load address and payload.
fn entries(path: &PathBuf) -> Vec<(u32, Vec<u8>)> {
    let bytes = fs::read(path).expect("an archive");
    let archive = bof3_emi::Archive::open(path).expect("an archive");
    archive
        .entries()
        .iter()
        .map(|entry| {
            let start = entry.offset as usize;
            (entry.ram_ptr, bytes[start..start + entry.size as usize].to_vec())
        })
        .collect()
}

#[test]
fn every_setup_stream_walks_and_names_its_scene_rows() {
    let Some(disc) = retail_disc() else { return };
    let exe_bytes = fs::read(disc.join("SLUS_004.22")).expect("the executable");
    let exe = Executable::new(&exe_bytes).expect("a PS-X EXE");
    let mut archives = Vec::new();
    collect_archives(&disc.join("BIN"), &mut archives);

    let game = archives.iter().find(|path| path.ends_with("ETC/GAME.EMI")).expect("ETC/GAME.EMI");
    let code = entries(game).into_iter().find(|(ram, _)| *ram == GAME_CODE).expect("the game code image").1;
    let at = (LENGTHS_ADDRESS - GAME_CODE) as usize;
    let lengths: Vec<usize> = RECORD_TYPES.iter().map(|layout| layout.length).collect();
    let stored: Vec<usize> = code[at..at + RECORD_TYPES.len()].iter().map(|&length| usize::from(length)).collect();
    assert_eq!(lengths, stored, "the record lengths are s_ScriptOpcodeLengths");
    let scripts = facing_scripts(&code).expect("D_801C839C");
    assert_eq!(scripts, [[4, 0], [3, 0], [2, 0], [1, 0], [0, 0], [1, 1], [2, 1], [3, 1]], "one script per facing, mirrored");

    let mut types: BTreeMap<u8, usize> = BTreeMap::new();
    let (mut walked, mut unmatched, mut zones) = (0, 0, 0);
    for path in &archives {
        let Some(area) = path.to_str().and_then(|text| area_id(&text.replace('\\', "/"))) else { continue };
        let area = usize::from(area);
        assert!(area < AREAS);
        let entries = entries(path);
        let program = &entries.iter().find(|(ram, _)| *ram == PROGRAM_ADDRESS).expect("an area program").1;
        let load = (exe.area_load(area).expect("an AreaLoad") - PROGRAM_ADDRESS) as usize;
        let start = u32::from_le_bytes(program[load..load + 4].try_into().unwrap()) - PROGRAM_ADDRESS;
        let stream = walk(program, start as usize).unwrap_or_else(|error| panic!("area {area}: {error}"));
        walked += 1;

        let table = &entries.iter().find(|(ram, _)| *ram == SCENE_TABLE).expect("a scene table").1;
        let count = u32::from_le_bytes(table[..4].try_into().unwrap()) as usize;
        let ids: BTreeSet<u16> = (0..count).map(|row| u16::from_le_bytes([table[4 + row * SCENE_RECORD], table[5 + row * SCENE_RECORD]])).collect();
        for record in &stream.records {
            *types.entry(record.record_type).or_default() += 1;
            if let Some(scene) = record.placement(program).and_then(|placement| placement.scene)
                && !ids.contains(&scene)
            {
                unmatched += 1;
            }
        }
        zones += exe.zones(area).expect("a zone list").len();
    }
    eprintln!("walked {walked}, types {types:?}, unmatched scene ids {unmatched}, zone rows {zones}");
    assert_eq!(walked, AREAS);
    let expected = [(0x0, 1687), (0x1, 2251), (0x2, 39), (0x3, 84), (0x4, 5), (0x5, 168), (0x6, 49), (0x7, 94), (0x8, 39), (0x9, 252), (0xA, 25), (0xB, 181), (0xC, 7), (0xE, 406)];
    assert_eq!(types.into_iter().collect::<Vec<_>>(), expected);
    assert_eq!(zones, bof3_formats::field::ZONE_ROWS, "the 200 lists tile the zone table");
    assert_eq!(unmatched, 1, "one type 0 record names a scene id its area's table lacks");
}

#[test]
fn terrain_counts_only_the_cells_on_each_map() {
    use bof3_formats::cells::{Grid, LOAD_ADDRESS};
    use bof3_formats::field::coverage::Terrain;
    use bof3_formats::map::Bundle;

    let Some(root) = support::retail_root() else { return };
    let mut terrain = Terrain::default();
    let mut areas = BTreeSet::new();
    for path in bof3_emi::archives_under(&root) {
        let Some(area) = path.to_str().and_then(|text| area_id(&text.replace('\\', "/"))) else { continue };
        assert!(areas.insert(area));
        let entries = entries(&path);
        let at = |address| &entries.iter().find(|(ram, _)| *ram == address).expect("an area entry").1;
        let map = Bundle::decode(at(0x8010_4000)).unwrap();
        let grid = Grid::decode(at(LOAD_ADDRESS)).unwrap();
        assert_eq!(&map.encode(), at(0x8010_4000));
        assert_eq!(&grid.encode(), at(LOAD_ADDRESS));
        terrain.add(&map, &grid).unwrap();
    }
    eprintln!("{}", serde_json::to_string(&terrain).unwrap());
    assert_eq!(terrain.areas, AREAS);
    assert_eq!(terrain.cells, 1_263_531);
    assert_eq!(terrain.adjustments, 96_755);
    assert_eq!(terrain.codes.known.values().sum::<usize>(), 22_806);
    assert_eq!(terrain.codes.draft.values().sum::<usize>(), 1_039_162);
    assert_eq!(terrain.codes.unknown.values().sum::<usize>(), 201_563);
    assert_eq!(terrain.battle.known.values().sum::<usize>(), 1_181_623);
    assert_eq!(terrain.battle.unknown, BTreeMap::from([(13, 81_908)]));
}
