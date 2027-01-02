// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! The join of a texture to the palette rows it is drawn with.
//!
//! A join reads a whole archive: the texture uploads, the CLUT blocks and the map bundles beside
//! them. It is not a format; it composes the `vram`, `clut` and `map` modules through the registry,
//! and no format module imports it.

use std::collections::HashMap;

use bof3_emi::texture as draw;

use crate::clut;
use crate::formation;
use crate::map::Bundle;
use crate::registry::{Format, classify};
use crate::scene::Table;
use crate::vram::RowUse;

/// The palette rows each texture of one archive is drawn with, keyed by texture slot.
///
/// The rules are `bof3_emi::texture::joins` (literal draw sites) and
/// `bof3_emi::texture::terrain_joins` (the world-map tile descriptors). A join needs exactly one
/// sheet over its page and exactly one distinct block over its CLUT row. `source` is the archive's
/// disc path, which selects the draw sites and owns the sheets. Each row carries its rule as
/// evidence.
pub fn joined_rows(source: &str, entries: &[bof3_emi::Entry], payloads: &[&[u8]]) -> HashMap<usize, Vec<RowUse>> {
    joined_rows_in(source, entries, payloads, &[])
}

/// [`joined_rows`], with a resident set of CLUT blocks available as a fallback.
///
/// `resident` holds the blocks the caller loaded from other archives. A row uses this archive's
/// own block when it has one; otherwise a resident block may serve it, provided every block at that
/// arena position agrees on the words. Blocks of `source` itself are ignored here because
/// [`joined_rows_in`] builds them from `entries`.
pub fn joined_rows_in(source: &str, entries: &[bof3_emi::Entry], payloads: &[&[u8]], resident: &[draw::ResidentClutBlock]) -> HashMap<usize, Vec<RowUse>> {
    let mut sheets = Vec::new();
    let mut own = Vec::new();
    let mut bundles = Vec::new();
    for (slot, (entry, payload)) in entries.iter().zip(payloads).enumerate() {
        match classify(entry, payload) {
            Format::VramUpload => sheets.extend(draw::sheet(slot, entry.ram_ptr, payload.len())),
            Format::Block => own.extend(draw::ResidentClutBlock::new(source, slot, entry.ram_ptr, payload)),
            Format::AreaMapBundle => {
                if let Ok(bundle) = Bundle::decode(payload) {
                    bundles.push(bundle);
                }
            }
            _ => {}
        }
    }
    let mut blocks: Vec<&draw::ResidentClutBlock> = own.iter().collect();
    blocks.extend(resident.iter().filter(|block| block.archive != source));

    let mut rows: HashMap<usize, Vec<RowUse>> = HashMap::new();
    let code: Vec<draw::Code> = entries.iter().zip(payloads).enumerate().map(|(slot, (entry, bytes))| draw::Code { archive: source, slot, ram: entry.ram_ptr, bytes }).collect();
    for join in draw::joins(source, &sheets, &blocks, &code) {
        push_row(&mut rows, source, join);
    }
    for bundle in &bundles {
        for join in draw::terrain_joins(source, &bundle.descriptors(), &sheets, &blocks) {
            push_row(&mut rows, source, join);
        }
    }
    rows
}

/// Records one join as a palette row of its texture, unless the same row is already there.
fn push_row(rows: &mut HashMap<usize, Vec<RowUse>>, source: &str, join: draw::Join<'_>) {
    let Some(words) = join.palette.row(join.clut, join.depth) else {
        return;
    };
    let texture = join.texture;
    let repeated = rows.get(&texture).is_some_and(|rows| rows.iter().any(|row| row.clut == join.clut && row.depth == join.depth && row.palette_archive == join.palette.archive));
    if repeated {
        return;
    }
    let colors = words.iter().map(|&word| clut::color_rgba(word)).collect();
    let mut evidence = match join.rule {
        draw::Rule::Site(site) => {
            format!("{} overlay {} function {:#010x} ({}): tpage {:#06x}, clut {}, sheet slot {}", site.archive, site.overlay, site.function, site.source, site.tpage, site.clut, texture)
        }
        draw::Rule::Terrain { page_x, page_y } => format!(
            "world-map terrain rule (func_80155560): page ({page_x}, {page_y}), depth {}bpp, \
             clut ({}, {}), sheet slot {texture}",
            join.depth.bits(),
            join.clut.x,
            join.clut.y,
        ),
    };
    if join.palette.archive != source {
        evidence.push_str(&format!("; CLUT block {}#{}", join.palette.archive, join.palette.block.slot));
    }
    rows.entry(texture).or_default().push(RowUse {
        palette: join.palette.block.slot,
        palette_archive: join.palette.archive.clone(),
        clut: join.clut,
        depth: join.depth,
        colors,
        words: words.to_vec(),
        evidence,
    });
}

/// The rule inputs one entry of `archive` gives a replayed scene: an area map bundle's tile
/// descriptors, and an area scene table's actor sprite sheets. Actors start from cleared work flags
/// (`Actor_ResetMotion`), so their CLUT is the one `formation::placement` gives an enemy.
pub fn scene_rules<'a>(archive: &'a str, entry: &bof3_emi::Entry, payload: &[u8], descriptors: &mut Vec<u32>, actors: &mut Vec<draw::scene::ActorSheet<'a>>) {
    match classify(entry, payload) {
        Format::AreaMapBundle => {
            if let Ok(bundle) = Bundle::decode(payload) {
                descriptors.extend(bundle.descriptors());
            }
        }
        Format::AreaActorDefsTable => {
            let Ok(table) = Table::decode(payload) else { return };
            for record in table.records() {
                let placement = formation::placement(record);
                let (column, row) = placement.texture_page();
                let (Ok(column), Ok(row)) = (u16::try_from(column), u16::try_from(row)) else { continue };
                actors.push(draw::scene::ActorSheet { archive, id: record.id, page: (column, row), row: row + u16::from(placement.row), clut: placement.clut(), depth: placement.depth() });
            }
        }
        _ => {}
    }
}
