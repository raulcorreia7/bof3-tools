// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Texture joins resolved in a replayed VRAM.
//!
//! A rule names a texture page and a CLUT row; the replay says which entries wrote them. The
//! texture is the upload that wrote the page's first word, and the palette is the one entry that
//! wrote the whole row, `depth.colors()` words. A row with words from two entries, or none, does
//! not join. Because the replay keeps load order, a block another archive loaded serves a row only
//! when it is the one the scene left there.
//!
//! The rules are the ones in [`crate::texture`]: the literal draw sites ([`super::SITES`]) of the
//! archives the scene loads, the world-map tile descriptors (`func_80155560`) the caller reads
//! from the scene's area map bundles, and the actor sprite sheets ([`ActorSheet`]) the caller reads
//! from the scene's area scene tables.

use psx_formats::gfx::texture::{Clut, Color, Depth, Tpage};

use super::{Code, SITES, Site, terrain_descriptor};
use crate::replay::scenes::Scene;
use crate::replay::{Vram, WriteType, Writer};

/// What named a join.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Rule {
    /// A draw site with a literal page and CLUT.
    Site(&'static Site),
    /// A world-map tile descriptor word.
    Terrain(u32),
    /// An area scene record, by id.
    Actor(u16),
}

impl Rule {
    /// One line of evidence for the join.
    pub fn evidence(&self) -> String {
        match self {
            Rule::Site(site) => format!("{} overlay {} function {:#010x} ({}): tpage {:#06x}, clut {}", site.archive, site.overlay, site.function, site.source, site.tpage, site.clut),
            Rule::Terrain(descriptor) => {
                format!("world-map tile descriptor {descriptor:#010x} (func_80155560)")
            }
            Rule::Actor(id) => format!("scene record {id:#06x} (Area_SceneSelectRecord, Area_DrawObjectSprite)"),
        }
    }
}

/// The sprite sheet an area scene record gives every actor that selects it: `Area_SceneSelectRecord`
/// copies the page, sheet row, CLUT selector and palette type into the actor, and
/// `Area_DrawObjectSprite` draws its cells from that page with the CLUT `Area_BuildClut` makes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ActorSheet<'a> {
    /// The archive whose scene table holds the record.
    pub archive: &'a str,
    /// The record's id.
    pub id: u16,
    /// The texture page's origin in VRAM words and rows.
    pub page: (u16, u16),
    /// The sheet's first row: the page row plus the record's sheet row.
    pub row: u16,
    /// The CLUT row.
    pub clut: Clut,
    /// The texel depth.
    pub depth: Depth,
}

/// A texture page and CLUT row that a rule names, resolved to the entries that wrote them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Join {
    /// The upload that wrote the page.
    pub texture: Writer,
    /// The entry that wrote the whole CLUT row.
    pub palette: Writer,
    /// The page's origin in VRAM words and rows.
    pub page: (u16, u16),
    /// The CLUT row's VRAM position.
    pub clut: Clut,
    /// The texel depth.
    pub depth: Depth,
    /// The rule that names the page and the row.
    pub rule: Rule,
}

/// The upload and palette that the page at `page_x`, `page_y` and the CLUT row `clut` resolve to.
pub fn resolve(vram: &Vram, page_x: u16, page_y: u16, clut: Clut, depth: Depth) -> Option<(Writer, Writer)> {
    let (x, y) = (usize::from(page_x), usize::from(page_y));
    let texture = vram.writer(x, y).filter(|_| vram.write_type(x, y) == Some(WriteType::Upload))?;
    let palette = vram.clut_writer(clut, depth)?;
    Some((texture.clone(), palette.clone()))
}

/// Every join the rules prove in a replayed scene: the sites of the archives it loads, with the
/// tables they read from `code`, the tile `descriptors` of its area map bundles and the `actors` of
/// its area scene tables. An actor sheet joins only an upload of its own archive. Repeated joins of
/// one texture, row and depth are kept once.
pub fn joins(scene: &Scene, vram: &Vram, descriptors: &[u32], actors: &[ActorSheet], code: &[Code]) -> Vec<Join> {
    let mut joins: Vec<Join> = Vec::new();
    let mut push = |join: Join| {
        let seen = joins.iter().any(|old| old.texture == join.texture && old.clut == join.clut && old.depth == join.depth);
        if !seen {
            joins.push(join);
        }
    };
    for path in scene.archives() {
        for site in SITES.iter().filter(|site| path.ends_with(&format!("/{}", site.archive))) {
            let Some(tpage) = Tpage::from_word(site.tpage) else { continue };
            let Color::Indexed(depth) = tpage.color else { continue };
            for clut in site.cluts(code) {
                let Some((texture, palette)) = resolve(vram, tpage.x, tpage.y, clut, depth) else { continue };
                if texture.as_entry().is_some_and(|(archive, _)| site.reads_page_of(archive)) {
                    push(Join { texture, palette, page: (tpage.x, tpage.y), clut, depth, rule: Rule::Site(site) });
                }
            }
        }
    }
    for &descriptor in descriptors {
        let Some((page_x, page_y, clut, depth)) = terrain_descriptor(descriptor) else { continue };
        if let Some((texture, palette)) = resolve(vram, page_x, page_y, clut, depth) {
            push(Join { texture, palette, page: (page_x, page_y), clut, depth, rule: Rule::Terrain(descriptor) });
        }
    }
    for actor in actors {
        let Some((texture, palette)) = resolve(vram, actor.page.0, actor.row, actor.clut, actor.depth) else { continue };
        if texture.as_entry().is_some_and(|(archive, _)| archive == actor.archive) {
            push(Join { texture, palette, page: actor.page, clut: actor.clut, depth: actor.depth, rule: Rule::Actor(actor.id) });
        }
    }
    joins
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Entry;
    use crate::replay::scenes;
    use crate::texture::ARENA_BASE;

    const AREA: &str = "BIN/WORLD00/AREA001.EMI";

    #[test]
    fn an_actor_sheet_joins_only_its_own_archives_upload() {
        // One 32×32 rectangle at page 7 (448, 0) and the arena bank that fills CLUT row 496.
        let sheet: Vec<u8> = (0..1024u16).flat_map(|_| 0x0101u16.to_le_bytes()).collect();
        let bank: Vec<u8> = (0..256u16).flat_map(|word| (word | 0x8000).to_le_bytes()).collect();
        let entries = [
            Entry { size: sheet.len() as u32, offset: 0, ram_ptr: 14 << 24 | 1 << 8, first4: 0, file_type: 3 },
            Entry { size: bank.len() as u32, offset: 0, ram_ptr: ARENA_BASE + 16 * 256 * 2, first4: 0, file_type: 0 },
        ];
        let mut vram = Vram::new();
        vram.load(AREA, &entries, &[&sheet, &bank]);
        vram.reset_palette();
        vram.upload_palette();
        let scene = scenes::field(AREA);
        let clut = Clut { x: 0, y: 496 };
        let own = ActorSheet { archive: AREA, id: 0x10, page: (448, 0), row: 0, clut, depth: Depth::Eight };

        let joins = joins(&scene, &vram, &[], std::slice::from_ref(&own), &[]);
        assert_eq!(joins.len(), 1);
        assert_eq!((&joins[0].texture, &joins[0].palette), (&Writer::entry(AREA, 0), &Writer::entry(AREA, 1)));
        assert_eq!((joins[0].page, joins[0].clut, joins[0].depth, joins[0].rule), ((448, 0), clut, Depth::Eight, Rule::Actor(0x10)));

        let other = ActorSheet { archive: "BIN/WORLD00/AREA002.EMI", ..own };
        assert!(self::joins(&scene, &vram, &[], &[other], &[]).is_empty(), "another area's record names no upload of this one");
    }
}
