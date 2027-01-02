// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Memory card saves: the slots of a 128 KiB card image, the party in a save, and a level change with every field
//! that depends on it recomputed.
//!
//! A save is one card block, `BASLUS-00422BOF3NN`: a 0x200-byte file header, then `SaveData` (0x10B0 bytes), whose
//! 16-bit byte sum is stored in it at +0x70 (decomp `menu/save_data.h`, `Checksum.md`). The level rules follow
//! `Char_ApplyLevelUps` and the new-game records of `Party_InitDefaults`; the tables come from the user's disc.

use crate::error::{Error, Result};

pub const CARD_BYTES: usize = 0x20000;
pub const BLOCK_BYTES: usize = 0x2000;
/// The first `SaveData` byte in a save block.
pub const PAYLOAD_OFFSET: usize = 0x200;
pub const PAYLOAD_BYTES: usize = 0x10B0;
/// The card file name of every save, followed by the two-digit slot number.
pub const FILE_PREFIX: &[u8] = b"BASLUS-00422BOF3";
pub const RECORD_BYTES: usize = 0xA4;
pub const CHARACTERS: usize = 8;
/// Characters with a level-growth table; Whelp has none.
pub const GROWTH_CHARACTERS: usize = 7;
pub const LEVELS: usize = 99;
pub const STAT_MAX: u16 = 999;
pub const NO_MASTER: u8 = 0xFF;

const CHECKSUM: usize = 0x70;
const RECORDS: usize = 0x90;
const SUMMARY_LEVEL: usize = 0xCA8;
const SUMMARY_EXP: usize = 0xCB0;
const DIRECTORY_FRAME: usize = 0x80;
const FILE_IN_USE: u8 = 0x51;
const FILE_NAME: usize = 0x0A;
const ABILITY_LISTS: usize = 4;
const ABILITY_SLOTS: usize = 10;

/// Offsets in a character record (`Character`).
const NAME: usize = 0x00;
const LEVEL: usize = 0x06;
const EXP: usize = 0x08;
const HP: usize = 0x14;
const AP: usize = 0x16;
const FATIGUE: usize = 0x1A;
const MASTER: usize = 0x1B;
const LIVE: usize = 0x1C;
const BASE: usize = 0x3C;
const ABILITIES: usize = 0x5C;
const MASTER_LEVEL: usize = 0x84;
const MODIFIERS: usize = 0x85;

/// The six stats a level raises, in `Stats` order: max HP, max AP, power, defense, agility, intelligence.
pub const STAT_NAMES: [&str; 6] = ["max_hp", "max_ap", "power", "defense", "agility", "intelligence"];

/// One level of one character's growth (`LevelGrowth`): the experience for the next level, the six stat gains in
/// [`STAT_NAMES`] order and the two abilities learnt.
#[derive(Clone, Copy, Debug, Default)]
pub struct LevelUp {
    pub exp: u16,
    pub gains: [u8; 6],
    pub abilities: [u8; 2],
}

/// The disc tables a level change needs.
pub struct Rules {
    /// `GAME.EMI` entry 0 level growth: [`LEVELS`] rows per character.
    pub growth: Vec<LevelUp>,
    /// `START.EMI` entry 8: the new-game character records.
    pub new_game: Vec<[u8; RECORD_BYTES]>,
    /// The type byte of each ability, by ability id; its low two bits pick the list.
    pub ability_types: Vec<u8>,
}

/// A save on a card: its block number and file name.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Slot {
    pub block: usize,
    pub name: String,
}

/// A level change and what it cost.
#[derive(Debug, Default)]
pub struct Change {
    /// What the new record cannot know and was rebuilt instead; empty when the change is exact.
    pub lossy: Vec<String>,
    /// The abilities a lower drops, because the game grants them again on the way back up.
    pub removed: Vec<String>,
}

/// The game's saves on a card image, in directory order.
pub fn slots(card: &[u8]) -> Result<Vec<Slot>> {
    if card.len() != CARD_BYTES || &card[..2] != b"MC" {
        return Err(save(format!("a card image is {CARD_BYTES} bytes starting with \"MC\"; this one is {} bytes", card.len())));
    }
    Ok((1..CARD_BYTES / BLOCK_BYTES)
        .filter_map(|block| {
            let frame = &card[block * DIRECTORY_FRAME..(block + 1) * DIRECTORY_FRAME];
            let name = &frame[FILE_NAME..FILE_NAME + 20];
            let name = &name[..name.iter().position(|&b| b == 0).unwrap_or(name.len())];
            (frame[0] == FILE_IN_USE && name.starts_with(FILE_PREFIX)).then(|| Slot { block, name: String::from_utf8_lossy(name).into_owned() })
        })
        .collect())
}

/// The `SaveData` of the save in `block`.
pub fn payload(card: &[u8], block: usize) -> &[u8] {
    &card[block * BLOCK_BYTES + PAYLOAD_OFFSET..][..PAYLOAD_BYTES]
}

pub fn payload_mut(card: &mut [u8], block: usize) -> &mut [u8] {
    &mut card[block * BLOCK_BYTES + PAYLOAD_OFFSET..][..PAYLOAD_BYTES]
}

/// The 16-bit sum of the payload with its stored checksum read as zero.
pub fn checksum(payload: &[u8]) -> u16 {
    let sum: u32 = payload.iter().map(|&b| u32::from(b)).sum::<u32>() - u32::from(payload[CHECKSUM]) - u32::from(payload[CHECKSUM + 1]);
    sum as u16
}

pub fn stored_checksum(payload: &[u8]) -> u16 {
    u16_at(payload, CHECKSUM)
}

/// Every named field of the party and the summary, as (name, value) text, for showing and diffing.
pub fn fields(payload: &[u8]) -> Vec<(String, String)> {
    let mut out = vec![("summary.level".into(), payload[SUMMARY_LEVEL].to_string()), ("summary.exp".into(), u32_at(payload, SUMMARY_EXP).to_string())];
    for index in 0..CHARACTERS {
        let r = record(payload, index);
        let who = name(r);
        if r[LEVEL] == 0 || who.is_empty() {
            continue;
        }
        let mut put = |field: &str, value: String| out.push((format!("{who}.{field}"), value));
        put("level", r[LEVEL].to_string());
        put("exp", u32_at(r, EXP).to_string());
        put("hp", u16_at(r, HP).to_string());
        put("ap", u16_at(r, AP).to_string());
        put("fatigue", r[FATIGUE].to_string());
        for (stat, label) in STAT_NAMES.iter().enumerate() {
            put(&format!("base.{label}"), u16_at(r, BASE + stat * 2).to_string());
            put(&format!("live.{label}"), u16_at(r, LIVE + stat * 2).to_string());
        }
        put("master", if r[MASTER] == NO_MASTER { "none".into() } else { r[MASTER].to_string() });
        put("master_level", r[MASTER_LEVEL].to_string());
        put("level_up_modifiers", format!("{:?}", modifiers(r)));
        for (list, label) in ["healing", "assist", "attack", "skill"].iter().enumerate() {
            put(&format!("abilities.{label}"), format!("{:?}", abilities(r)[list].iter().filter(|&&id| id != 0).collect::<Vec<_>>()));
        }
    }
    out.push(("checksum".into(), format!("{:#06x}", stored_checksum(payload))));
    out
}

/// The name in each character record, in record order.
pub fn names(payload: &[u8]) -> Vec<String> {
    (0..CHARACTERS).map(|index| name(record(payload, index))).collect()
}

/// The level a character with `exp` reaches, as `Char_ApplyLevelUps` counts it.
pub fn level_for_exp(rules: &Rules, index: usize, exp: u32) -> u8 {
    let mut need = 0u32;
    let mut level = 1;
    while level < LEVELS {
        need += u32::from(row(rules, index, level).exp);
        if exp < need {
            break;
        }
        level += 1;
    }
    level as u8
}

/// The experience a character needs for `level`.
pub fn exp_for_level(rules: &Rules, index: usize, level: u8) -> u32 {
    (1..usize::from(level)).map(|lvl| u32::from(row(rules, index, lvl).exp)).sum()
}

/// Sets character `index` to `target` and recomputes its experience, stats, abilities, the summary and the checksum.
///
/// A raise replays `Char_ApplyLevelUps` from the stored record and is exact. A lower cannot be undone from the record:
/// it rebuilds from the new-game record with the current master's modifiers from its `master_level` on, and says so
/// in [`Change::lossy`]. Nothing is written unless every check passes.
pub fn set_level(payload: &mut [u8], index: usize, target: u8, rules: &Rules) -> Result<Change> {
    if payload.len() != PAYLOAD_BYTES || stored_checksum(payload) != checksum(payload) {
        return Err(save("the save's checksum does not match its bytes".into()));
    }
    if index >= GROWTH_CHARACTERS {
        return Err(save(format!("character {index} has no level-growth table")));
    }
    if !(1..=LEVELS as u8).contains(&target) {
        return Err(save(format!("level {target} is outside 1..={LEVELS}")));
    }
    let mut r: [u8; RECORD_BYTES] = record(payload, index).try_into().expect("a record");
    let level = r[LEVEL];
    let implied = level_for_exp(rules, index, u32_at(&r, EXP));
    if level == 0 || name(&r).is_empty() {
        return Err(save(format!("character {index} has not joined")));
    }
    if implied != level {
        return Err(save(format!("{} is level {level} but its experience means level {implied}", name(&r))));
    }
    // Nothing to recompute: the payload stays byte for byte.
    if target == level {
        return Ok(Change::default());
    }
    let old_base = stats(&r, BASE);
    let old_live = stats(&r, LIVE);
    let mut change = Change::default();
    let mut base = old_base;
    if target > level {
        for lvl in level..target {
            grow(&mut base, row(rules, index, usize::from(lvl)), modifiers(&r));
            for id in row(rules, index, usize::from(lvl)).abilities {
                add_ability(&mut r, id, rules);
            }
        }
    } else {
        let start = &rules.new_game[index];
        base = stats(start, BASE);
        for lvl in 1..usize::from(start[LEVEL]).clamp(1, LEVELS) {
            for (stat, gain) in base.iter_mut().zip(row(rules, index, lvl).gains) {
                *stat = stat.saturating_sub(u16::from(gain));
            }
        }
        let with_master = r[MASTER] != NO_MASTER;
        if with_master {
            r[MASTER_LEVEL] = r[MASTER_LEVEL].clamp(1, target);
        }
        for lvl in 1..usize::from(target) {
            let bonus = if with_master && lvl >= usize::from(r[MASTER_LEVEL]) { modifiers(&r) } else { [0; 6] };
            grow(&mut base, row(rules, index, lvl), bonus);
        }
        change.removed = prune_abilities(&mut r, index, target..level, rules)?;
        change.lossy.push(format!(
            "{} from level {level} to {target}: base stats are rebuilt from the new-game record with {}; bonuses of earlier masters and of stat items are not in the save and are dropped",
            name(&r),
            if with_master { format!("master {}'s modifiers from level {}", r[MASTER], r[MASTER_LEVEL]) } else { "no master".into() }
        ));
    }
    let fatigue = |hp: u16| ((u32::from(hp) * u32::from(r[FATIGUE]) + 5) / 10) as i32;
    let mut live = [0u16; 6];
    for stat in 0..6 {
        let wear = |b: u16| if stat == 0 { fatigue(b) } else { 0 };
        if old_base[stat] >= STAT_MAX || old_live[stat] >= STAT_MAX {
            return Err(save(format!("{} {} is at the {STAT_MAX} cap, so its equipment bonus cannot be recovered", name(&r), STAT_NAMES[stat])));
        }
        let bonus = i32::from(old_live[stat]) - i32::from(old_base[stat]) + wear(old_base[stat]);
        let value = i32::from(base[stat]) + bonus - wear(base[stat]);
        if !(0..i32::from(STAT_MAX)).contains(&value) {
            return Err(save(format!("{} live {} would be {value}, outside what the game stores", name(&r), STAT_NAMES[stat])));
        }
        live[stat] = value as u16;
    }
    r[LEVEL] = target;
    put_u32(&mut r, EXP, exp_for_level(rules, index, target));
    put_stats(&mut r, BASE, base);
    put_stats(&mut r, LIVE, live);
    let (hp, ap) = (u16_at(&r, HP).min(live[0]), u16_at(&r, AP).min(live[1]));
    put_u16(&mut r, HP, hp);
    put_u16(&mut r, AP, ap);
    payload[RECORDS + index * RECORD_BYTES..][..RECORD_BYTES].copy_from_slice(&r);
    if index == 0 {
        payload[SUMMARY_LEVEL] = target;
        put_u32(payload, SUMMARY_EXP, u32_at(&r, EXP));
    }
    let sum = checksum(payload);
    put_u16(payload, CHECKSUM, sum);
    Ok(change)
}

/// One `Char_ApplyLevelUps` step: each gain plus its modifier, never below zero, capped at [`STAT_MAX`].
fn grow(base: &mut [u16; 6], growth: &LevelUp, bonus: [i8; 6]) {
    for ((stat, gain), bonus) in base.iter_mut().zip(growth.gains).zip(bonus) {
        *stat = (*stat + (i32::from(gain) + i32::from(bonus)).max(0) as u16).min(STAT_MAX);
    }
}

/// `Char_AbilityAdd` for an ability the list does not hold yet: the first empty slot, or nothing when the list is full.
fn add_ability(r: &mut [u8; RECORD_BYTES], id: u8, rules: &Rules) {
    let list = ABILITIES + usize::from(rules.ability_types.get(usize::from(id)).copied().unwrap_or(0) & 3) * ABILITY_SLOTS;
    if id == 0 || r[list..list + ABILITY_SLOTS].contains(&id) {
        return;
    }
    if let Some(slot) = r[list..list + ABILITY_SLOTS].iter_mut().find(|slot| **slot == 0) {
        *slot = id;
    }
}

/// Drops the spells a lower from `levels.end` to `levels.start` takes back, the ones growth first grants between the
/// two, and returns each one. Skills, the new-game spells, spells granted below the target and spells growth could not
/// have granted yet stay, and a list that loses nothing keeps its bytes. A spell to drop that a list holds twice is
/// ambiguous and refused.
fn prune_abilities(r: &mut [u8; RECORD_BYTES], index: usize, levels: std::ops::Range<u8>, rules: &Rules) -> Result<Vec<String>> {
    let (target, level) = (usize::from(levels.start), usize::from(levels.end));
    let learnt_in = |id: u8, mut rows: std::ops::Range<usize>| rows.find(|&lvl| row(rules, index, lvl).abilities.contains(&id));
    let start = &rules.new_game[index];
    let innate = |id: u8| start[ABILITIES..ABILITIES + ABILITY_LISTS * ABILITY_SLOTS].contains(&id);
    let mut removed = Vec::new();
    for (list, label) in ["healing", "assist", "attack"].iter().enumerate() {
        let at = ABILITIES + list * ABILITY_SLOTS;
        let slots = r[at..at + ABILITY_SLOTS].to_vec();
        let drop = |id: u8| id != 0 && !innate(id) && learnt_in(id, 1..target).is_none() && learnt_in(id, target..level).is_some();
        if !slots.iter().any(|&id| drop(id)) {
            continue;
        }
        for &id in slots.iter().filter(|&&id| drop(id)) {
            if slots.iter().filter(|&&have| have == id).count() > 1 {
                return Err(save(format!("{} {label} lists ability {id} twice; which copy the game granted is unknown", name(r))));
            }
            removed.push(format!("{} {label} ability {id}, granted again at level {}", name(r), learnt_in(id, target..level).expect("a growth row") + 1));
        }
        let kept: Vec<u8> = slots.into_iter().filter(|&id| id != 0 && !drop(id)).collect();
        r[at..at + ABILITY_SLOTS].fill(0);
        r[at..at + kept.len()].copy_from_slice(&kept);
    }
    Ok(removed)
}

fn row(rules: &Rules, index: usize, level: usize) -> &LevelUp {
    &rules.growth[index * LEVELS + level]
}

fn record(payload: &[u8], index: usize) -> &[u8] {
    &payload[RECORDS + index * RECORD_BYTES..][..RECORD_BYTES]
}

fn name(r: &[u8]) -> String {
    bof3_emi::text::codec::name_text(&r[NAME..NAME + 5])
}

fn modifiers(r: &[u8]) -> [i8; 6] {
    std::array::from_fn(|i| r[MODIFIERS + i] as i8)
}

fn abilities(r: &[u8]) -> [[u8; ABILITY_SLOTS]; ABILITY_LISTS] {
    std::array::from_fn(|list| r[ABILITIES + list * ABILITY_SLOTS..][..ABILITY_SLOTS].try_into().expect("a list"))
}

fn stats(r: &[u8], at: usize) -> [u16; 6] {
    std::array::from_fn(|i| u16_at(r, at + i * 2))
}

fn put_stats(r: &mut [u8], at: usize, values: [u16; 6]) {
    for (i, value) in values.into_iter().enumerate() {
        put_u16(r, at + i * 2, value);
    }
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes"))
}

fn put_u16(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn put_u32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn save(message: String) -> Error {
    Error::Save(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAL: u8 = 5;
    const SKILL: u8 = 40;

    fn rules() -> Rules {
        let mut growth = vec![LevelUp { exp: 10, gains: [3, 2, 1, 1, 1, 1], abilities: [0, 0] }; GROWTH_CHARACTERS * LEVELS];
        growth[2].abilities[0] = HEAL;
        let mut start = [0u8; RECORD_BYTES];
        start[..5].copy_from_slice(&bof3_emi::text::codec::name_field("Ryu", 5).expect("a name"));
        start[LEVEL] = 1;
        put_stats(&mut start, BASE, [20, 11, 12, 10, 8, 10]);
        let mut ability_types = vec![0u8; 256];
        ability_types[usize::from(SKILL)] = 3;
        Rules { growth, new_game: vec![start; CHARACTERS], ability_types }
    }

    /// A card with one save: Ryu at level 1 with master 3 (AP modifier -3), a +5 power weapon, fatigue 2 and one skill.
    fn card(rules: &Rules) -> Vec<u8> {
        let mut card = vec![0u8; CARD_BYTES];
        card[..2].copy_from_slice(b"MC");
        card[DIRECTORY_FRAME] = FILE_IN_USE;
        card[DIRECTORY_FRAME + FILE_NAME..][..18].copy_from_slice(b"BASLUS-00422BOF301");
        let payload = payload_mut(&mut card, 1);
        let r = &mut payload[RECORDS..RECORDS + RECORD_BYTES];
        r.copy_from_slice(&rules.new_game[0]);
        r[FATIGUE] = 2;
        r[MASTER] = 3;
        r[MASTER_LEVEL] = 1;
        r[MODIFIERS + 1] = -3i8 as u8;
        r[ABILITIES + 3 * ABILITY_SLOTS] = SKILL;
        put_stats(r, LIVE, [16, 11, 17, 10, 8, 10]);
        put_u16(r, HP, 16);
        payload[SUMMARY_LEVEL] = 1;
        let sum = checksum(payload);
        put_u16(payload, CHECKSUM, sum);
        card
    }

    fn value(payload: &[u8], field: &str) -> String {
        fields(payload).into_iter().find(|(name, _)| name == field).unwrap_or_else(|| panic!("{field}")).1
    }

    #[test]
    fn a_raise_replays_the_level_ups_with_the_master_modifiers() {
        let rules = rules();
        let mut card = card(&rules);
        let change = set_level(payload_mut(&mut card, 1), 0, 4, &rules).expect("the raise applies");
        let payload = payload(&card, 1);
        assert!(change.lossy.is_empty());
        assert_eq!(stats(record(payload, 0), BASE), [29, 11, 15, 13, 11, 13], "AP gain 2 - 3 stays at zero");
        assert_eq!(stats(record(payload, 0), LIVE), [23, 11, 20, 13, 11, 13], "equipment and fatigue carry over");
        assert_eq!((value(payload, "Ryu.exp"), value(payload, "summary.level"), value(payload, "summary.exp")), ("30".into(), "4".into(), "30".into()));
        assert_eq!(value(payload, "Ryu.abilities.healing"), format!("[{HEAL}]"));
        assert_eq!(stored_checksum(payload), checksum(payload));
    }

    #[test]
    fn a_lower_is_lossy_and_drops_the_abilities_learnt_above_it() {
        let rules = rules();
        let mut card = card(&rules);
        set_level(payload_mut(&mut card, 1), 0, 4, &rules).expect("the raise applies");
        let change = set_level(payload_mut(&mut card, 1), 0, 2, &rules).expect("the lower applies");
        let payload = payload(&card, 1);
        assert_eq!(change.lossy.len(), 1);
        assert_eq!(change.removed, [format!("Ryu healing ability {HEAL}, granted again at level 3")]);
        assert_eq!(stats(record(payload, 0), BASE), [23, 11, 13, 11, 9, 11]);
        assert_eq!((value(payload, "Ryu.abilities.healing"), value(payload, "Ryu.abilities.skill")), ("[]".into(), format!("[{SKILL}]")));
        assert_eq!(value(payload, "Ryu.exp"), "10");
    }

    #[test]
    fn a_lower_keeps_what_growth_could_not_have_granted_and_leaves_other_lists_alone() {
        let mut rules = rules();
        rules.growth[5].abilities[0] = HEAL + 1;
        let mut card = card(&rules);
        set_level(payload_mut(&mut card, 1), 0, 4, &rules).expect("the raise applies");
        let payload = payload_mut(&mut card, 1);
        payload[RECORDS + ABILITIES + 1] = HEAL + 1;
        payload[RECORDS + ABILITIES + ABILITY_SLOTS + 2] = 9;
        let sum = checksum(payload);
        put_u16(payload, CHECKSUM, sum);
        let assist = abilities(record(payload, 0))[1];
        set_level(payload, 0, 2, &rules).expect("the lower applies");
        let lists = abilities(record(payload, 0));
        assert_eq!(lists[0][..2], [HEAL + 1, 0], "first granted above level 4");
        assert_eq!(lists[1], assist, "an untouched list keeps its gaps");
    }

    #[test]
    fn setting_the_current_level_changes_nothing() {
        let rules = rules();
        let mut card = card(&rules);
        let payload = payload_mut(&mut card, 1);
        put_u32(payload, RECORDS + EXP, 7);
        let sum = checksum(payload);
        put_u16(payload, CHECKSUM, sum);
        let before = payload.to_vec();
        set_level(payload, 0, 1, &rules).expect("the same level applies");
        assert_eq!(payload, &before[..]);
    }

    #[test]
    fn an_edit_the_game_could_not_have_made_is_refused_and_writes_nothing() {
        let rules = rules();
        let corrupt = |at: usize, value: u8, fix_sum: bool| {
            let mut card = card(&rules);
            let payload = payload_mut(&mut card, 1);
            payload[at] = value;
            if fix_sum {
                let sum = checksum(payload);
                put_u16(payload, CHECKSUM, sum);
            }
            let before = payload.to_vec();
            assert!(set_level(payload, 0, 4, &rules).is_err(), "byte {at:#x} = {value}");
            assert_eq!(payload, &before[..]);
        };
        corrupt(RECORDS + LEVEL, 3, false);
        corrupt(RECORDS + LEVEL, 3, true);
        corrupt(RECORDS + LIVE + 5, 0x04, true);
    }

    #[test]
    fn the_slots_are_the_game_s_files() {
        let mut card = card(&rules());
        card[2 * DIRECTORY_FRAME] = FILE_IN_USE;
        card[2 * DIRECTORY_FRAME + FILE_NAME..][..12].copy_from_slice(b"BESLES-00000");
        assert_eq!(slots(&card).expect("a card"), [Slot { block: 1, name: "BASLUS-00422BOF301".into() }]);
        assert!(slots(&card[..BLOCK_BYTES]).is_err());
    }
}
