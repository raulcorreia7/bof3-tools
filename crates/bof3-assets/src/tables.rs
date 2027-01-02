// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! The party characters table of `ETC/START.EMI` entry 8 as JSON, and the tables a save edit needs. The game tables
//! of `ETC/GAME.EMI` entry 0 are in `bof3_formats::game_tables::open`.

use bof3_emi::Archive;
use bof3_formats::characters::{CHARACTERS, PAYLOAD_OFFSET};
use bof3_formats::game_tables::Tables;
use bof3_formats::save::{LevelUp, RECORD_BYTES, Rules};
use bof3_formats::schema::{GAME, START, START_PARTY_ENTRY};

use crate::coverage::source::Source;
use crate::{Error, Result};

/// The eight playable characters of `ETC/START.EMI` entry 8 as JSON: each name, and the rest of its base-stat record as
/// hex. `payload` is the entry's stored bytes.
pub fn characters(payload: &[u8]) -> Result<Vec<u8>> {
    Ok(bof3_formats::characters::export(payload)?)
}

/// Level growth, ability types and new-game records from a disc image or an extracted disc.
pub fn save_rules(source: &dyn Source) -> Result<Rules> {
    let tables = Tables::parse(&payload(source, GAME, 0)?)?;
    let start = payload(source, START, START_PARTY_ENTRY)?;
    let records = start.get(PAYLOAD_OFFSET..PAYLOAD_OFFSET + CHARACTERS * RECORD_BYTES).ok_or_else(|| Error::Job(format!("{START} entry {START_PARTY_ENTRY} ends before the character records")))?;
    Ok(Rules {
        growth: tables
            .level_growth
            .iter()
            .map(|row| LevelUp { exp: row.exp, gains: [row.hp, row.ap, row.power, row.defense, row.agility, row.intellect], abilities: [row.ability, row.ability_candidate] })
            .collect(),
        new_game: records.as_chunks::<RECORD_BYTES>().0.to_vec(),
        ability_types: tables.abilities.iter().map(|ability| ability.r#type).collect(),
    })
}

fn payload(source: &dyn Source, archive: &str, entry: usize) -> Result<Vec<u8>> {
    let bytes = source.read(archive)?;
    Ok(Archive::parse(&bytes)?.payload(&bytes, entry)?.to_vec())
}
