// SPDX-License-Identifier: MIT
//! Content-based grouping for playable items.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use emi::{Archive as EmiArchive, TYPE_SEP, TYPE_VAB_BODY, TYPE_VAB_HEADER};
use psx_formats::sep::Package;
use psx_formats::vab::Bank;
use sha2::{Digest, Sha256};

use crate::catalog::{Item, MediaType};
use crate::error::Result;
use crate::source::Source;
use crate::{emi_error, emi_find};

#[derive(Debug, Clone)]
/// A group of duplicate items sharing the same content fingerprint.
pub struct Group {
    /// The content fingerprint key.
    pub key: String,
    /// The canonical item id.
    pub canonical_id: String,
    /// All member item ids in the group.
    pub member_ids: Vec<String>,
    /// Number of members.
    pub count: usize,
}

#[derive(Debug, Clone, Default)]
/// Collection of content-based duplicate groups.
pub struct Groups {
    map: BTreeMap<String, Vec<String>>,
    canonical: BTreeMap<String, String>,
}

impl Groups {
    /// Create a new empty grouping.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add an item to grouping with its content key.
    pub fn add(&mut self, key: String, item_id: String) {
        let entry = self.map.entry(key.clone()).or_default();
        if entry.is_empty() {
            self.canonical.insert(key.clone(), item_id.clone());
        }
        entry.push(item_id);
    }

    /// All duplicate groups with more than one member.
    #[must_use]
    pub fn groups(&self) -> Vec<Group> {
        let mut result = Vec::new();
        for (key, members) in &self.map {
            if members.len() <= 1 {
                continue;
            }
            let canonical = self.canonical.get(key).cloned().unwrap_or_else(|| members[0].clone());
            result.push(Group { key: key.clone(), canonical_id: canonical, member_ids: members.clone(), count: members.len() });
        }
        result
    }

    /// The canonical item id for the group containing this item.
    #[must_use]
    pub fn canonical_of(&self, item_id: &str) -> Option<String> {
        for (key, members) in &self.map {
            if members.contains(&item_id.to_string()) && members.len() > 1 {
                return self.canonical.get(key).cloned();
            }
        }
        None
    }

    /// Whether the item repeats a copy already listed; `seen` records each group's canonical copy.
    pub fn is_repeat(&self, item_id: &str, seen: &mut BTreeSet<String>) -> bool {
        self.canonical_of(item_id).is_some_and(|canon| canon != item_id || !seen.insert(canon))
    }

    /// All members of the duplicate group containing this item.
    #[must_use]
    pub fn group_members(&self, item_id: &str) -> Option<Vec<String>> {
        for members in self.map.values() {
            if members.contains(&item_id.to_string()) && members.len() > 1 {
                return Some(members.clone());
            }
        }
        None
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use core::fmt::Write;
        let _ = write!(s, "{b:02x}");
    }
    s
}

/// Compute the content-based grouping key for an item.
pub fn group_key(item: &Item, source: &dyn Source) -> Result<Option<String>> {
    match item.media_type {
        MediaType::Music => music_key(item, source),
        MediaType::Sample => sample_key(item, source),
        _ => Ok(None),
    }
}

fn music_key(item: &Item, source: &dyn Source) -> Result<Option<String>> {
    let blob = source.open(&item.path)?;
    let bytes = blob.bytes()?;
    let emi = EmiArchive::parse(&bytes).map_err(emi_error)?;
    let seq_bytes = emi_find(&emi, &bytes, TYPE_SEP, 0)?;
    let sep = Package::parse(seq_bytes)?;
    let Some(selected) = sep.sequences.get(item.index as usize) else { return Ok(None) };
    if !selected.has_notes() {
        return Ok(None);
    }
    let used = selected.programs_used();
    if used == 0 {
        return Ok(None);
    }
    let header = emi_find(&emi, &bytes, TYPE_VAB_HEADER, item.bank as usize)?;
    let body = emi_find(&emi, &bytes, TYPE_VAB_BODY, item.bank as usize)?;
    let bank = Bank::parse(header, body)?;

    let mut hasher = Sha256::new();
    hasher.update(selected.encode());

    let mut used_programs = Vec::new();
    for i in 0..128 {
        if ((used >> (i as u32)) & 1) == 1 {
            used_programs.push(i);
        }
    }
    if used_programs.is_empty() {
        return Ok(None);
    }
    used_programs.sort_unstable();
    for prog in &used_programs {
        hasher.update([*prog as u8]);
    }

    let mut relevant_tones: Vec<_> = bank
        .tones
        .iter()
        .filter(|t| t.is_usable(bank.vag_count))
        .filter(|t| {
            let p = ((t.program as u32) & 0x7f) as usize;
            p < 128 && ((used >> (p as u32)) & 1) == 1
        })
        .collect();
    relevant_tones.sort_by_key(|t| (t.storage_block, t.tone_slot, t.vag));
    for tone in &relevant_tones {
        hasher.update([tone.vag as u8]);
        hasher.update(tone.program.to_le_bytes());
        hasher.update([tone.vol, tone.pan, tone.center_note, tone.shift, tone.min_note, tone.max_note]);
        hasher.update(tone.adsr1.to_le_bytes());
        hasher.update(tone.adsr2.to_le_bytes());
        hasher.update([tone.mode, tone.priority]);
        if tone.vag >= 1
            && let Ok(vag_bytes) = bank.vag_bytes(body, tone.vag as u32)
        {
            hasher.update(vag_bytes);
        }
    }
    let result = hasher.finalize();
    Ok(Some(format!("m:{}", hex(&result))))
}

fn sample_key(item: &Item, source: &dyn Source) -> Result<Option<String>> {
    if item.media_type != MediaType::Sample {
        return Ok(None);
    }
    let blob = source.open(&item.path)?;
    let bytes = blob.bytes()?;
    let emi = EmiArchive::parse(&bytes).map_err(emi_error)?;
    let body = emi_find(&emi, &bytes, TYPE_VAB_BODY, item.bank as usize)?;
    let header = emi_find(&emi, &bytes, TYPE_VAB_HEADER, item.bank as usize)?;
    let bank = Bank::parse(header, body)?;
    let mut hasher = Sha256::new();
    if let Ok(vag_bytes) = bank.vag_bytes(body, item.sub_index) {
        hasher.update(vag_bytes);
    }
    for tone in &bank.tones {
        if tone.vag as u32 == item.sub_index && tone.is_usable(bank.vag_count) {
            hasher.update([tone.vol, tone.pan, tone.center_note, tone.shift]);
            hasher.update(tone.adsr1.to_le_bytes());
            hasher.update(tone.adsr2.to_le_bytes());
            break;
        }
    }
    let result = hasher.finalize();
    Ok(Some(format!("s:{}", hex(&result))))
}
