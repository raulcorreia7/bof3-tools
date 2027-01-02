// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Observed joins against the draw rules: where a rule and the game's own draws both name a
//! texture's depth and CLUT row, do they agree?
//!
//! The rules are the archive rule (`bof3_formats::joins::joined_rows`) and the scene rule
//! (`bof3_emi::texture::scene::joins` in the archive's home scene). Neither side is
//! preferred here: a disagreement is reported with both readings.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use bof3_emi::replay::scenes;
use bof3_emi::replay::{self, Vram};
use bof3_emi::texture::Code;
use bof3_emi::texture::scene::{self, ActorSheet};
use bof3_emi::{Archive, Entry};
use bof3_formats::joins::{joined_rows, scene_rules};
use bof3_formats::{Format, classify};
use psx_formats::gfx::texture::{Clut, Depth};

use crate::{Error, Observation};

/// What one rule says about one texture, and what the draws say.
#[derive(Clone, Debug, PartialEq)]
pub struct Comparison {
    /// The texture's archive.
    pub archive: String,
    /// The texture's slot.
    pub slot: usize,
    /// The rule's depth.
    pub depth: Depth,
    /// The rule's CLUT row.
    pub clut: Clut,
    /// The rule's evidence line.
    pub rule: String,
    /// What the draws say about it.
    pub verdict: Verdict,
}

/// How the draws compare with a rule.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Verdict {
    /// A draw used the rule's depth and CLUT row.
    Agrees,
    /// Draws used the rule's depth, never its row; these are the rows they used.
    OtherRows(Vec<[u16; 2]>),
    /// No draw used the rule's depth; these are the depths they used, in bits.
    OtherDepth(Vec<u32>),
}

/// Compares every observed texture that a rule also joins, reading the archives from `image`.
///
/// # Errors
///
/// [`Error::Disc`] when the image's file system does not read.
pub fn against_rules(observation: &Observation, image: &Path) -> Result<Vec<Comparison>, Error> {
    let mut disc = Disc::open(image)?;
    let mut comparisons = Vec::new();
    for archive in observation.coverage().into_keys() {
        let mut rules: Vec<(usize, Depth, Clut, String)> = Vec::new();
        if let Some(loaded) = disc.archive(archive) {
            let payloads: Vec<&[u8]> = (0..loaded.entries.len()).map(|slot| loaded.payload(slot)).collect();
            for (slot, rows) in joined_rows(archive, &loaded.entries, &payloads) {
                rules.extend(rows.into_iter().map(|row| (slot, row.depth, row.clut, row.evidence)));
            }
        }
        if let Some(scene) = scenes::home(archive) {
            let (vram, descriptors, actors) = disc.replay(&scene);
            for join in scene::joins(&scene, &vram, &descriptors, &actors, &disc.code(&scene)) {
                if let Some((owner, slot)) = join.texture.as_entry()
                    && owner == archive
                {
                    let evidence = format!("{}; scene {}", join.rule.evidence(), scene.name);
                    rules.push((slot, join.depth, join.clut, evidence));
                }
            }
        }
        for (slot, depth, clut, rule) in rules {
            let uses: Vec<_> = observation.of(archive, slot).collect();
            if uses.is_empty() {
                continue;
            }
            let same_depth: Vec<_> = uses.iter().filter(|used| used.depth() == Some(depth)).collect();
            let verdict = if same_depth.iter().any(|used| used.clut() == Some(clut)) {
                Verdict::Agrees
            } else if same_depth.is_empty() {
                let mut bits: Vec<u32> = uses.iter().map(|used| used.bits).collect();
                bits.sort_unstable();
                bits.dedup();
                Verdict::OtherDepth(bits)
            } else {
                Verdict::OtherRows(same_depth.iter().filter_map(|used| used.clut).collect())
            };
            comparisons.push(Comparison { archive: archive.to_string(), slot, depth, clut, rule, verdict });
        }
    }
    Ok(comparisons)
}

/// Outcome of attempting to join a type-3 upload to its depth and palette row.
#[derive(Clone, Debug, PartialEq)]
pub enum JoinOutcome {
    Joined(String),
    Unjoined(String),
}

/// How one type-3 upload of the disc is joined to its depth and palette row.
#[derive(Clone, Debug, PartialEq)]
pub struct Coverage {
    /// The upload's archive.
    pub archive: String,
    /// The upload's slot.
    pub slot: usize,
    /// What joins it, or why nothing does.
    pub join: JoinOutcome,
}

/// Every type-3 upload on the disc image with what joins it, in disc order: a draw on one of
/// `observations`, else a rule of the scene that loads its archive (`scenes::home`), else, when no
/// scene loads it, the archive rule. These are the sources the editor's Texture view opens with.
///
/// # Errors
///
/// [`Error::Disc`] when the image's file system does not read.
pub fn coverage(observations: &[Observation], image: &Path) -> Result<Vec<Coverage>, Error> {
    let mut disc = Disc::open(image)?;
    let mut paths: Vec<String> = disc.files.keys().filter(|path| path.ends_with(".EMI")).cloned().collect();
    paths.sort();
    let mut found = Vec::new();
    for archive in paths {
        let Some(loaded) = disc.archive(&archive) else { continue };
        let uploads: Vec<usize> = (0..loaded.entries.len()).filter(|&slot| classify(&loaded.entries[slot], loaded.payload(slot)) == Format::VramUpload).collect();
        if uploads.is_empty() {
            continue;
        }
        let payloads: Vec<&[u8]> = (0..loaded.entries.len()).map(|slot| loaded.payload(slot)).collect();
        let archive_rule: HashMap<usize, String> = joined_rows(&archive, &loaded.entries, &payloads).into_iter().filter_map(|(slot, rows)| Some((slot, rows.into_iter().next()?.evidence))).collect();
        let scene = scenes::home(&archive);
        let scene_joins = scene.as_ref().map(|scene| {
            let (vram, descriptors, actors) = disc.replay(scene);
            scene::joins(scene, &vram, &descriptors, &actors, &disc.code(scene))
                .into_iter()
                .filter_map(|join| join.texture.as_entry().filter(|(owner, _)| *owner == archive).map(|(_, slot)| (slot, join.rule.evidence())))
                .collect::<Vec<_>>()
        });
        let read_by: Vec<&str> = observations.iter().filter(|observation| observation.files.contains(&archive)).map(|observation| observation.route.as_str()).collect();
        for slot in uploads {
            let drawn = observations.iter().find_map(|observation| observation.of(&archive, slot).next().map(|used| used.evidence(&observation.route)));
            let join = if let Some(drawn) = drawn {
                JoinOutcome::Joined(drawn)
            } else if let Some(joins) = &scene_joins {
                let scene = scene.as_ref().map_or("", |scene| scene.name.as_str());
                joins
                    .iter()
                    .find(|(owner, _)| *owner == slot)
                    .map(|(_, rule)| JoinOutcome::Joined(format!("{rule}; scene {scene}")))
                    .unwrap_or_else(|| JoinOutcome::Unjoined(unjoined(&read_by, &format!("no rule of scene {scene} names it"))))
            } else {
                archive_rule.get(&slot).cloned().map(JoinOutcome::Joined).unwrap_or_else(|| JoinOutcome::Unjoined(unjoined(&read_by, "no scene loads its archive and no archive rule names it")))
            };
            found.push(Coverage { archive: archive.clone(), slot, join });
        }
    }
    Ok(found)
}

/// Why an upload is not joined: what the routes did and what the rules say.
fn unjoined(read_by: &[&str], rules: &str) -> String {
    if read_by.is_empty() { format!("no route reads its archive, and {rules}") } else { format!("route {} reads its archive but draws no texel of it alone, and {rules}", read_by.join(", ")) }
}

/// An archive read from the disc image.
struct Loaded {
    bytes: Vec<u8>,
    archive: Archive,
    entries: Vec<Entry>,
}

impl Loaded {
    fn payload(&self, slot: usize) -> &[u8] {
        self.archive.payload(&self.bytes, slot).unwrap_or(&[])
    }
}

/// The disc image's archives, each read once.
struct Disc {
    image: psx_cd::Image,
    files: HashMap<String, psx_cd::Entry>,
    loaded: BTreeMap<String, Option<Loaded>>,
}

impl Disc {
    fn open(path: &Path) -> Result<Self, Error> {
        let mut image = psx_cd::Image::open(path).map_err(|error| Error::Disc(error.to_string()))?;
        let files = image.entries().map_err(|error| Error::Disc(error.to_string()))?.into_iter().map(|entry| (entry.path.to_string_lossy().replace('\\', "/"), entry)).collect();
        Ok(Self { image, files, loaded: BTreeMap::new() })
    }

    fn archive(&mut self, path: &str) -> Option<&Loaded> {
        if !self.loaded.contains_key(path) {
            let loaded = self.files.get(path).and_then(|entry| {
                let bytes = self.image.read_file(entry).ok()?;
                let archive = Archive::parse(&bytes).ok()?;
                let entries = archive.entries().to_vec();
                Some(Loaded { bytes, archive, entries })
            });
            self.loaded.insert(path.to_string(), loaded);
        }
        self.loaded.get(path)?.as_ref()
    }

    /// Every entry of the scene's archives, as the table sites read them.
    fn code<'a>(&'a self, scene: &'a scenes::Scene) -> Vec<Code<'a>> {
        let mut code = Vec::new();
        for (path, archive) in scene.archives().filter_map(|path| Some((path, self.loaded.get(path)?.as_ref()?))) {
            code.extend(archive.entries.iter().enumerate().map(|(slot, entry)| Code { archive: path, slot, ram: entry.ram_ptr, bytes: archive.payload(slot) }));
        }
        code
    }

    /// The scene's replayed VRAM, the tile descriptors of its area map bundles and the actor sheets
    /// of its area scene tables.
    fn replay<'s>(&mut self, scene: &'s scenes::Scene) -> (Vram, Vec<u32>, Vec<ActorSheet<'s>>) {
        for path in scene.archives() {
            self.archive(path);
        }
        let loaded = &self.loaded;
        let vram = Vram::replay(&scene.steps, &mut |path| {
            let archive = loaded.get(path)?.as_ref()?;
            let payloads = (0..archive.entries.len()).map(|slot| archive.payload(slot)).collect();
            Some(replay::Archive { entries: &archive.entries, payloads })
        });
        let (mut descriptors, mut actors) = (Vec::new(), Vec::new());
        for path in scene.archives() {
            let Some(Some(archive)) = loaded.get(path) else { continue };
            for (slot, entry) in archive.entries.iter().enumerate() {
                scene_rules(path, entry, archive.payload(slot), &mut descriptors, &mut actors);
            }
        }
        (vram, descriptors, actors)
    }
}
