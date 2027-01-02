// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! The palette joins over the retail archives: 240 textures and 972 rows.
//!
//! The test skips when no retail archive directory is present. Set `BOF3_DISC_DIR` to an
//! extracted disc. The counts
//! are the world-map terrain rule plus the draw sites (`bof3_emi::texture::SITES`).
//!
//! Every joined row is written to the test artifacts as its palette-applied PNG and its TIM, so
//! the result can be inspected by eye (`target/tmp/retail_textures_join_their_proven_palette_rows`).

mod support;

use std::fs;
use std::path::Path;

use bof3_emi::Archive;
use bof3_formats::joins::joined_rows;
use bof3_formats::vram::{indexed_rows, texture_view_png};

/// The proven palette joins: 240 textures and 972 rows.
const TEXTURES: usize = 240;
const ROWS: usize = 972;

/// The archive's payloads, or the slots that failed to read.
fn payloads(archive: &Archive, bytes: &[u8]) -> Vec<Vec<u8>> {
    (0..archive.entries().len()).filter_map(|slot| archive.payload(bytes, slot).ok().map(<[u8]>::to_vec)).collect()
}

/// Writes the texture view and one palette-applied PNG and TIM per joined row, plus the
/// evidence, for inspection.
fn write_artifacts(out: &Path, source: &str, archive: &Archive, payloads: &[Vec<u8>], rows: &std::collections::HashMap<usize, Vec<bof3_formats::vram::RowUse>>, summary: &mut Vec<serde_json::Value>) {
    // The output folder is flat, so the archive's folder joins its file name.
    let stem = source.replace('/', "-");
    let mut slots: Vec<usize> = rows.keys().copied().collect();
    slots.sort_unstable();
    for slot in slots {
        let rows = &rows[&slot];
        let entry = &archive.entries()[slot];
        let payload = &payloads[slot];
        let view = texture_view_png(entry.ram_ptr, payload).expect("the texture view");
        support::write(out, &format!("{stem}-{slot}.view.png"), view);
        support::write(out, &format!("{stem}-{slot}.img"), payload);
        for row in rows {
            summary.push(serde_json::json!({
                "archive": source,
                "texture_slot": slot,
                "palette_slot": row.palette,
                "palette_archive": row.palette_archive,
                "clut_x": row.clut.x,
                "clut_y": row.clut.y,
                "depth": row.depth.bits(),
                "evidence": row.evidence,
            }));
        }
        let files = indexed_rows(entry.ram_ptr, payload, rows).expect("the palette-applied rows");
        for file in files {
            let name = format!("{stem}-{slot}{}", file.tag);
            support::write(out, &format!("{name}.png"), file.data);
            if let Some(tim) = file.tim {
                support::write(out, &format!("{name}.tim"), &tim);
            }
        }
    }
}

#[test]
fn retail_textures_join_their_proven_palette_rows() {
    let Some(root) = support::retail_root() else {
        return;
    };
    let mut archives = bof3_formats::coverage::archives_under(&root);
    archives.sort();
    assert!(!archives.is_empty(), "no .EMI containers under {}", root.display());

    let out = support::out_dir("retail_textures_join_their_proven_palette_rows");
    let mut summary = Vec::new();
    let mut textures = 0;
    let mut rows = 0;
    let mut area024 = None;
    let mut magic218 = None;
    for path in &archives {
        let archive = match Archive::open(path) {
            Ok(archive) => archive,
            Err(error) => panic!("{}: {error}", path.display()),
        };
        let bytes = fs::read(path).expect("read the retail archive");
        let payloads = payloads(&archive, &bytes);
        assert_eq!(payloads.len(), archive.entries().len(), "{}: unreadable slot", path.display());
        let slices: Vec<&[u8]> = payloads.iter().map(Vec::as_slice).collect();
        // The site table matches on the archive's disc path, and its evidence reads that way.
        let relative = path.strip_prefix(&root).unwrap_or(path).to_string_lossy().replace('\\', "/");
        let joined = joined_rows(&relative, archive.entries(), &slices);
        write_artifacts(&out, &relative, &archive, &payloads, &joined, &mut summary);
        textures += joined.len();
        rows += joined.values().map(Vec::len).sum::<usize>();
        match relative.as_str() {
            "WORLD00/AREA024.EMI" => area024 = Some(joined),
            "BMAGIC/MAGIC218.EMI" => magic218 = Some(joined),
            _ => {}
        }
    }
    let document = serde_json::json!({
        "textures": textures,
        "rows": rows,
        "resolved": summary,
    });
    support::write(&out, "joins.json", document.to_string());

    assert_eq!((textures, rows), (TEXTURES, ROWS), "textures with a proven palette row and their rows");

    let area024 = area024.expect("AREA024.EMI");
    assert_eq!(area024.len(), 1, "AREA024 joins one texture");
    let rows = area024.values().next().expect("the texture's rows");
    assert_eq!(rows.len(), 7, "six terrain rows and one literal row");
    let literal = rows.iter().find(|row| (row.clut.x, row.clut.y) == (160, 483)).expect("the literal site's row");
    assert_eq!(literal.palette, 8);
    assert_eq!(literal.depth.bits(), 4);
    assert!(literal.evidence.contains("sheet slot 7"), "{}", literal.evidence);
    assert!(rows.iter().any(|row| row.evidence.contains("terrain rule")), "the terrain rows");

    let magic218 = magic218.expect("MAGIC218.EMI");
    assert_eq!(magic218.len(), 1, "MAGIC218 joins one texture");
    let rows = magic218.values().next().expect("the texture's rows");
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].clut.x, rows[0].clut.y), (0, 506));
    assert_eq!(rows[0].palette, 5);
    assert_eq!(rows[0].depth.bits(), 8);
}
