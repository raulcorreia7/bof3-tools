// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! The textured top-down view over the retail area maps: every map bundle is drawn from its own
//! area's replayed VRAM (`bof3_emi::replay::scenes::field`).
//!
//! Point `BOF3_DISC_DIR` at an extracted disc (the folder that holds `BIN/`); without it the test
//! skips. Nothing it reads is written out.

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use bof3_emi::Archive;
use bof3_emi::replay::{self, Vram, scenes};
use bof3_formats::map::Bundle;
use bof3_formats::map::terrain::top_down;
use bof3_formats::{Format, classify};

fn read(root: &Path, path: &str) -> Option<(Vec<u8>, Archive)> {
    let bytes = fs::read(root.join(path)).ok()?;
    let archive = Archive::parse(&bytes).ok()?;
    Some((bytes, archive))
}

#[test]
fn retail_area_maps_draw_from_their_replayed_vram() {
    let Some(root) = support::retail_disc() else {
        return;
    };
    let paths: Vec<String> =
        bof3_emi::files_under(&root.join("BIN")).into_iter().filter_map(|path| path.strip_prefix(&root).ok().map(|relative| relative.to_string_lossy().replace('\\', "/"))).collect();

    let mut archives: BTreeMap<String, (Vec<u8>, Archive)> = BTreeMap::new();
    let (mut bundles, mut textured, mut unwritten, mut pixels, mut clear) = (0, 0, 0, 0usize, 0usize);
    for path in paths.iter().filter(|path| scenes::area_id(path).is_some()) {
        let scene = scenes::field(path);
        for archive in scene.archives() {
            if !archives.contains_key(archive)
                && let Some(read) = read(&root, archive)
            {
                archives.insert(archive.to_string(), read);
            }
        }
        let vram = Vram::replay(&scene.steps, &mut |archive| {
            let (bytes, archive) = archives.get(archive)?;
            let payloads = (0..archive.entries().len()).map(|slot| archive.payload(bytes, slot).unwrap_or(&[])).collect();
            Some(replay::Archive { entries: archive.entries(), payloads })
        });
        let Some((bytes, archive)) = archives.get(path.as_str()) else { continue };
        for (slot, entry) in archive.entries().iter().enumerate() {
            let Ok(payload) = archive.payload(bytes, slot) else { continue };
            if classify(entry, payload) != Format::AreaMapBundle {
                continue;
            }
            let Ok(bundle) = Bundle::decode(payload) else { continue };
            let view = top_down(&bundle, &vram);
            bundles += 1;
            textured += view.textured;
            unwritten += view.unwritten;
            let drawn: Vec<u16> = view.words.iter().flatten().copied().collect();
            pixels += drawn.len();
            clear += drawn.iter().filter(|&&word| word == 0).count();
        }
    }
    eprintln!(
        "{bundles} bundles; {textured} cells textured, {unwritten} with an unwritten page or CLUT row; \
         {clear} of {pixels} drawn pixels are the transparent colour"
    );
    assert_eq!(bundles, 200, "every map bundle decodes and draws");
    // Every cell with a non-empty descriptor finds its page uploaded and its CLUT row written in
    // its own area's scene.
    assert_eq!((textured, unwritten), (688_118, 0));
}
