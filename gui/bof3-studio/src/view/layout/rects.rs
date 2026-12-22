//! Placement geometry, VRAM rectangle splitting, and collision detection for the layout view.

use std::collections::BTreeSet;

use bof3_emi::replay::{WriteType, Writer};
use bof3_emi::texture::{ARENA_ROW_WORDS, ARENA_VRAM_ROW, ClutBlock, clut_at, sheet};
use bof3_formats::{Format, classify};

use super::super::scene::Replayed;
use super::VRAM_HEIGHT;
use crate::project::{ArchivePath, Project};

/// A rectangle of VRAM, in words and rows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rect {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

impl Rect {
    /// The part both rectangles cover.
    fn intersection(self, other: Rect) -> Option<Rect> {
        let left = self.x.max(other.x);
        let top = self.y.max(other.y);
        let right = (self.x + self.width).min(other.x + other.width);
        let bottom = (self.y + self.height).min(other.y + other.height);
        (left < right && top < bottom).then_some(Rect { x: left, y: top, width: right - left, height: bottom - top })
    }
}

/// What places a rectangle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlacedType {
    /// A type-3 entry: its load argument names the place.
    Texture,
    /// A type-0 CLUT block: its load address names its place in the palette arena.
    Palette,
    /// Code: nothing in the data moves it.
    Code,
}

impl PlacedType {
    pub(super) fn label(self) -> &'static str {
        match self {
            PlacedType::Texture => "texture",
            PlacedType::Palette => "palette",
            PlacedType::Code => "code",
        }
    }
}

/// One placement of the scene.
#[derive(Clone, Debug)]
pub struct Placed {
    pub writer: Writer,
    pub placed_type: PlacedType,
    /// One rectangle, or up to three for a CLUT block that starts or ends inside an arena row.
    pub rects: Vec<Rect>,
    /// The depth, and whether a draw site names it.
    pub depth: String,
    /// The load argument the project has for the entry, and the disc's, for an entry placed by data.
    pub load_arg: Option<u32>,
    pub on_disc: Option<u32>,
    /// Why a placement cannot move, or what it needs to move.
    pub note: String,
    /// The draw sites that read the placement, one line each.
    pub sites: Vec<String>,
}

impl Placed {
    pub fn moved(&self) -> bool {
        self.load_arg != self.on_disc
    }
}

/// Two placements that cover the same words.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Collision {
    pub first: usize,
    pub second: usize,
    pub area: Rect,
}

/// The rectangles a CLUT block covers in VRAM: the arena row it starts in, the whole rows after it,
/// and the part of the row it ends in.
fn palette_rects(arena_word: usize, words: usize) -> Vec<Rect> {
    let row_words = usize::from(ARENA_ROW_WORDS);
    let words = words.min((usize::from(VRAM_HEIGHT - ARENA_VRAM_ROW) * row_words).saturating_sub(arena_word));
    let (mut at, mut left) = (arena_word, words);
    let mut rects = Vec::new();
    let mut push = |at: usize, width: usize, rows: usize| {
        let place = clut_at(at);
        rects.push(Rect { x: place.x, y: place.y, width: width as u16, height: rows as u16 });
    };
    if at % row_words != 0 && left > 0 {
        let head = (row_words - at % row_words).min(left);
        push(at, head, 1);
        at += head;
        left -= head;
    }
    if left >= row_words {
        let rows = left / row_words;
        push(at, row_words, rows);
        at += rows * row_words;
        left -= rows * row_words;
    }
    if left > 0 {
        push(at, left, 1);
    }
    rects
}

/// Every placement the scene's archives make, with the project's placements applied, then the
/// writes the replay shows that no entry's data places.
pub fn placements(project: &Project, replayed: &Replayed) -> Vec<Placed> {
    let mut placed = Vec::new();
    let mut seen = BTreeSet::new();
    for path in replayed.scene.archives() {
        let Some(loaded) = project.loaded(&ArchivePath(path.to_string())) else { continue };
        for (slot, entry) in project.entries_of(loaded).iter().enumerate() {
            let writer = Writer::entry(path, slot);
            if seen.contains(&writer) {
                continue;
            }
            let payload = project.payload(loaded, slot);
            let on_disc = loaded.entries().get(slot).map(|entry| entry.ram_ptr);
            let joins = replayed.joins.iter();
            let (placed_type, rects, depth, sites) = match classify(entry, payload) {
                Format::VramUpload => {
                    let Some(sheet) = sheet(slot, entry.ram_ptr, payload.len()) else { continue };
                    let joined = joins.filter(|join| join.texture == writer);
                    let (depths, sites): (BTreeSet<u32>, Vec<String>) = joined.map(|join| (join.depth.bits(), join.rule.evidence())).unzip();
                    (PlacedType::Texture, vec![Rect { x: sheet.x, y: sheet.y, width: sheet.width, height: sheet.height }], depth_text(&depths), sites)
                }
                Format::ClutBlock => {
                    let Some(block) = ClutBlock::new(slot, entry.ram_ptr, payload.len()) else { continue };
                    let joined = joins.filter(|join| join.palette == writer);
                    let (depths, sites): (BTreeSet<u32>, Vec<String>) = joined.map(|join| (join.depth.bits(), join.rule.evidence())).unzip();
                    let mut depth = format!("{} colours", block.words);
                    if !depths.is_empty() {
                        depth = format!("{depth}; {}", depth_text(&depths));
                    }
                    (PlacedType::Palette, palette_rects(block.arena_word, block.words), depth, sites)
                }
                _ => continue,
            };
            seen.insert(writer.clone());
            let mut sites = sites;
            sites.sort();
            sites.dedup();
            let note = match placed_type {
                PlacedType::Texture => "Moves by its load argument's column and row.".to_string(),
                _ => "Moves by its load address in the palette arena.".to_string(),
            };
            placed.push(Placed { writer, placed_type, rects, depth, load_arg: Some(entry.ram_ptr), on_disc, note, sites });
        }
    }
    for region in &replayed.regions {
        if seen.contains(&region.writer) {
            continue;
        }
        let (depth, note) = match (&region.writer, region.write_type) {
            (Writer::Named(name), _) => ("unknown".to_string(), format!("Uploaded by code ({name}); no data places it.")),
            (_, WriteType::Palette) => ("palette words".to_string(), "Palette words of a compressed block, copied by the loader to the arena; this view does not move them.".to_string()),
            _ => ("unknown".to_string(), "Not a whole number of upload rectangles, so the loader places it itself.".to_string()),
        };
        let rect = Rect { x: region.x, y: region.y, width: region.width, height: region.height };
        placed.push(Placed { writer: region.writer.clone(), placed_type: PlacedType::Code, rects: vec![rect], depth, load_arg: None, on_disc: None, note, sites: Vec::new() });
    }
    placed
}

fn depth_text(depths: &BTreeSet<u32>) -> String {
    match depths.len() {
        0 => "depth unknown: no draw site joins it".to_string(),
        _ => {
            let names: Vec<String> = depths.iter().map(|bits| format!("{bits} bpp")).collect();
            format!("{} (a draw site joins it)", names.join(" and "))
        }
    }
}

/// The overlaps between placements. Placements set in code are not compared: the palette arena upload
/// alone covers every block.
pub fn collisions(placed: &[Placed]) -> Vec<Collision> {
    let mut found = Vec::new();
    for (first, one) in placed.iter().enumerate().filter(|(_, placed)| placed.placed_type != PlacedType::Code) {
        for (second, other) in placed.iter().enumerate().skip(first + 1).filter(|(_, placed)| placed.placed_type != PlacedType::Code) {
            for (left, right) in one.rects.iter().flat_map(|left| other.rects.iter().map(move |right| (left, right))) {
                if let Some(area) = left.intersection(*right) {
                    found.push(Collision { first, second, area });
                }
            }
        }
    }
    found
}
