// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! The new-game route on the retail disc: what the game's own draws prove about its textures, and
//! how that compares with the draw rules. Needs `BOF3_DISC_IMAGE`; skips without it.

mod support;

use bof3_observe::compare::{self, Verdict, against_rules};
use bof3_observe::{ObserveInput, Route, disc_sha, run};

/// EMI files the route reads.
const FILES_READ: usize = 14;
/// Entries whose depth a draw proves.
const ENTRIES_OBSERVED: usize = 14;
/// Distinct depth and CLUT rows the draws use over those entries.
const WAYS_DRAWN: usize = 53;
/// Of the indexed ways, those whose CLUT row an entry of a file read holds.
const ROWS_NAMED: usize = 41;
/// Rule rows that a draw also names, and of those the ones the draws agree with.
const RULE_ROWS: usize = 32;
const RULE_ROWS_AGREEING: usize = 18;
/// Type-3 uploads on the disc, and those a rule or the route's draws join.
const UPLOADS: usize = 593;
const UPLOADS_JOINED: usize = 452;

#[test]
fn the_new_game_route_proves_texture_depths_and_rows() {
    let Some(image) = support::retail_image() else { return };
    let route = Route::built_in("new-game").expect("the built-in route parses");
    let sha = disc_sha(&image).expect("the disc image hashes");
    let observation = run(ObserveInput { image: &image, route: &route, disc_sha: &sha }, |_| true).expect("the route runs without a halt");
    eprintln!(
        "{} frames in {:.1} s: {} uploads, {} from an entry, {} textured draws",
        observation.frames, observation.seconds, observation.uploads, observation.attributed_uploads, observation.textured_draws
    );

    assert_eq!(observation.files.len(), FILES_READ, "files read: {:#?}", observation.files);
    // The first battle is the boss battle `BOSS/BOSS001`, which runs its own overlay. Only the
    // battle overlay 15 streams `BATL_DRA` (`Battle_LoadDraArchive`), so this route never loads it.
    assert!(observation.files.iter().all(|file| !file.ends_with("BATL_DRA.EMI")));
    assert!(observation.files.iter().any(|file| file == "BIN/BOSS/BOSS001.EMI"));

    let coverage = observation.coverage();
    assert_eq!(coverage.values().sum::<usize>(), ENTRIES_OBSERVED, "entries by archive: {coverage:#?}");
    assert_eq!(observation.textures.len(), WAYS_DRAWN);
    let named = observation.textures.iter().filter(|texture| texture.palette.is_some()).count();
    assert_eq!(named, ROWS_NAMED);

    // The area's terrain sheet: drawn most at 8 bits with CLUT row (0, 484), which the area's own
    // arena bank (slot 8) holds.
    let terrain = observation.of("BIN/WORLD00/AREA024.EMI", 7).next().expect("the terrain sheet is drawn");
    assert_eq!((terrain.bits, terrain.clut), (8, Some([0, 484])));
    let palette = terrain.palette.as_ref().expect("the row is named");
    assert_eq!((palette.archive.as_str(), palette.slot, palette.via.as_str()), ("BIN/WORLD00/AREA024.EMI", 8, "arena"));
    // The battle sound-effect sheet borrows the boss archive's bank: a row another archive loads.
    let effect = observation.of("BIN/BATTLE/BATL_SE.EMI", 3).next().expect("the battle effect is drawn");
    assert_eq!((effect.bits, effect.clut), (4, Some([0, 507])));
    let palette = effect.palette.as_ref().expect("the row is named");
    assert_eq!((palette.archive.as_str(), palette.slot), ("BIN/BOSS/BOSS001.EMI", 3));

    let comparisons = against_rules(&observation, &image).expect("the archives read");
    for comparison in comparisons.iter().filter(|comparison| comparison.verdict != Verdict::Agrees) {
        eprintln!(
            "disagrees: {} #{} rule {}-bit CLUT {},{} ({}): {:?}",
            comparison.archive,
            comparison.slot,
            comparison.depth.bits(),
            comparison.clut.x,
            comparison.clut.y,
            comparison.rule,
            comparison.verdict
        );
    }
    assert_eq!(comparisons.len(), RULE_ROWS);
    let agreeing = comparisons.iter().filter(|comparison| comparison.verdict == Verdict::Agrees).count();
    assert_eq!(agreeing, RULE_ROWS_AGREEING);
    // Every rule's depth agrees. Of the rows that do not: four are the terrain rule's rows 485 and 487 of the
    // area's sheet, which the draws of page (448, 256) use as rows 486 and 488; ten are portrait rows the
    // route never draws (it shows one portrait).
    assert!(comparisons.iter().all(|comparison| !matches!(comparison.verdict, Verdict::OtherDepth(_))));

    let uploads = compare::coverage(std::slice::from_ref(&observation), &image).expect("the archives read");
    assert_eq!(uploads.len(), UPLOADS);
    assert_eq!(uploads.iter().filter(|upload| matches!(upload.join, compare::JoinOutcome::Joined(_))).count(), UPLOADS_JOINED);
    let drawn = uploads.iter().find(|upload| upload.archive == "BIN/WORLD00/AREA024.EMI" && upload.slot == 7).expect("the terrain sheet is listed");
    assert!(matches!(&drawn.join, compare::JoinOutcome::Joined(join) if join.starts_with("observed: route new-game")), "{:?}", drawn.join);
    // An area's actor sheet that no route draws is joined by its scene table.
    let actors = uploads.iter().find(|upload| upload.archive == "BIN/WORLD00/AREA003.EMI" && upload.slot == 5).expect("the actor sheet is listed");
    assert!(matches!(&actors.join, compare::JoinOutcome::Joined(join) if join.starts_with("scene record")), "{:?}", actors.join);
    let unread = uploads.iter().find(|upload| upload.archive == "BIN/ETC/STATUS.EMI" && upload.slot == 1).expect("the status menu sheet is listed");
    assert!(matches!(&unread.join, compare::JoinOutcome::Unjoined(reason) if reason.starts_with("no route reads its archive")), "{:?}", unread.join);
}
