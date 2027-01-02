// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Pure-Rust port of `/api/game-data` (`project/game_data.py`): validates game table recipes,
//! emits deterministic Luau patch scripts (`scripts/data.luau`, `scripts/control.luau`), and
//! packages a `.pk4` mod archive directly in WASM or native Rust.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use crate::zip_io::{Error, write_pk4_bytes};

const MAX_GLOBAL_WRITES: usize = 1024;
const SPELL_COUNT: i64 = 228;

#[derive(Clone, Debug, Deserialize)]
pub struct Recipe {
    pub id: String,
    pub name: String,
    pub changes: Vec<Change>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Change {
    pub table: String,
    pub id: i64,
    #[serde(default)]
    pub area: Option<i64>,
    pub fields: BTreeMap<String, i64>,
}

fn table_spec(table: &str) -> Option<(bool, i64)> {
    match table {
        "items" => Some((false, 92)),
        "weapons" => Some((false, 83)),
        "armor" => Some((false, 68)),
        "accessories" => Some((false, 52)),
        "vital_items" => Some((false, 16)),
        "spells" => Some((false, SPELL_COUNT)),
        "shops" => Some((false, 40)),
        "growth" => Some((false, 693)),
        "enemies" | "formations" => Some((true, 8)),
        _ => None,
    }
}

fn field_max(table: &str, field: &str) -> Option<i64> {
    match (table, field) {
        ("items", "price") | ("weapons", "price") | ("armor", "price") | ("accessories", "price") => Some(65535),
        ("items", "flags") => Some(255),
        ("weapons", "weight" | "power" | "element" | "equipability") => Some(255),
        ("armor", "weight" | "power" | "equipability") => Some(255),
        ("accessories", "weight" | "equipability") => Some(255),
        ("spells", "cost" | "power" | "element" | "targeting" | "flags") => Some(255),
        ("shops", "count") => Some(11),
        ("shops", key) if key.starts_with("category") => {
            let slot: usize = key["category".len()..].parse().ok()?;
            (1..=11).contains(&slot).then_some(4)
        }
        ("shops", key) if key.starts_with("item") => {
            let slot: usize = key["item".len()..].parse().ok()?;
            (1..=11).contains(&slot).then_some(255)
        }
        ("growth", "exp") => Some(65535),
        ("growth", "hp" | "ap") => Some(255),
        ("growth", "power" | "defense" | "agility" | "intelligence") => Some(15),
        ("growth", "ability" | "extra_ability") => Some(SPELL_COUNT - 1),
        ("enemies", "hp" | "ap" | "power" | "defense" | "agility" | "intelligence" | "exp" | "zenny" | "level") => Some(65535),
        ("formations", "weight") => Some(255),
        _ => None,
    }
}

fn validate_mod_id(id: &str) -> Result<(), Error> {
    if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.')) {
        return Err(Error::Invalid(format!("invalid mod id {id:?}: use lowercase ASCII letters, digits, '.', '-', or '_'")));
    }
    if id.starts_with('.') || id.ends_with('.') || id.contains("..") {
        return Err(Error::Invalid(format!("invalid mod id {id:?}")));
    }
    Ok(())
}

fn script_line(table: &str, index: i64, fields: &BTreeMap<String, i64>) -> String {
    let pairs: Vec<String> = fields.iter().map(|(k, v)| format!("{k}={v}")).collect();
    format!("data.patch(\"{table}\",{index},{{{}}})", pairs.join(","))
}

/// Validates a `/api/game-data` JSON recipe and builds a deterministic `.pk4` mod archive.
pub fn cook_game_data_pk4(recipe: &Recipe) -> Result<Vec<u8>, Error> {
    validate_mod_id(&recipe.id)?;
    let trimmed_name = recipe.name.trim();
    if trimmed_name.is_empty() || trimmed_name.len() > 120 {
        return Err(Error::Invalid("mod name must be 1..=120 characters".into()));
    }
    if recipe.changes.is_empty() {
        return Err(Error::Invalid("at least one game data change is required".into()));
    }

    let mut seen: BTreeSet<(String, Option<i64>, i64)> = BTreeSet::new();
    let mut global_budget = 0usize;
    let mut startup: Vec<(String, i64, String)> = Vec::new();
    let mut areas: BTreeMap<i64, Vec<(String, i64, String)>> = BTreeMap::new();

    for change in &recipe.changes {
        let (is_local, count) = table_spec(&change.table).ok_or_else(|| Error::Invalid(format!("unknown game data table: {}", change.table)))?;
        let area = if is_local {
            let a = change.area.ok_or_else(|| Error::Invalid(format!("local table {} requires area (0..=199)", change.table)))?;
            if !(0..=199).contains(&a) {
                return Err(Error::Invalid(format!("area {a} out of range 0..=199")));
            }
            Some(a)
        } else {
            if change.area.is_some() {
                return Err(Error::Invalid(format!("global table {} must not specify area", change.table)));
            }
            None
        };
        if change.id < 0 || change.id >= count {
            return Err(Error::Invalid(format!("{} id {} out of range 0..{}", change.table, change.id, count)));
        }
        if change.fields.is_empty() {
            return Err(Error::Invalid(format!("empty fields patch for {} row {}", change.table, change.id)));
        }
        if !seen.insert((change.table.clone(), area, change.id)) {
            return Err(Error::Invalid(format!("duplicate {} row {} (area {:?})", change.table, change.id, area)));
        }
        for (field, &val) in &change.fields {
            let max = field_max(&change.table, field).ok_or_else(|| Error::Invalid(format!("unknown field {field} for table {}", change.table)))?;
            if val < 0 || val > max {
                return Err(Error::Invalid(format!("{}.{field} value {val} out of range 0..={max}", change.table)));
            }
        }
        if !is_local {
            global_budget += change.fields.len();
            if global_budget > MAX_GLOBAL_WRITES {
                return Err(Error::Invalid(format!("exceeded {MAX_GLOBAL_WRITES} global writes per pack")));
            }
            startup.push((change.table.clone(), change.id, script_line(&change.table, change.id, &change.fields)));
        } else {
            areas.entry(area.expect("local area")).or_default().push((change.table.clone(), change.id, script_line(&change.table, change.id, &change.fields)));
        }
    }

    startup.sort();
    let mut entries = BTreeMap::new();
    let escaped_name = serde_json::to_string(trimmed_name)?;
    let mut manifest = vec!["api_version = 1".to_owned(), "api = 1".to_owned(), format!("id = \"{}\"", recipe.id), format!("name = {escaped_name}")];

    if !startup.is_empty() {
        let mut script = String::new();
        for (_, _, line) in startup {
            script.push_str(&line);
            script.push('\n');
        }
        entries.insert("scripts/data.luau".into(), script.into_bytes());
    }
    if !areas.is_empty() {
        manifest.push("capabilities = [\"data.write\"]".into());
        let mut control = String::from("mod.on(\"area.enter\",function(area)\n");
        for (area, mut lines) in areas {
            lines.sort();
            control.push_str(&format!("if area=={area} then\n"));
            for (_, _, line) in lines {
                control.push_str(&line);
                control.push('\n');
            }
            control.push_str("end\n");
        }
        control.push_str("end)\n");
        entries.insert("scripts/control.luau".into(), control.into_bytes());
    }
    entries.insert("mod.toml".into(), format!("{}\n", manifest.join("\n")).into_bytes());
    write_pk4_bytes(&entries).map_err(Error::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zip_io::read_pk4_entries;

    #[test]
    fn cooks_global_and_area_game_data_pk4_and_enforces_bounds() {
        let recipe = Recipe {
            id: "bof3.balance_test".into(),
            name: "Balance Test".into(),
            changes: vec![
                Change { table: "items".into(), id: 0, area: None, fields: BTreeMap::from([("price".into(), 25)]) },
                Change { table: "enemies".into(), id: 1, area: Some(4), fields: BTreeMap::from([("hp".into(), 320), ("exp".into(), 150)]) },
            ],
        };
        let pk4 = cook_game_data_pk4(&recipe).expect("cook pk4");
        let entries = read_pk4_entries(&pk4).expect("read pk4");
        let toml = String::from_utf8(entries["mod.toml"].clone()).expect("utf8");
        assert!(toml.contains("id = \"bof3.balance_test\""));
        assert!(toml.contains("capabilities = [\"data.write\"]"));
        let data_luau = String::from_utf8(entries["scripts/data.luau"].clone()).expect("utf8");
        assert_eq!(data_luau, "data.patch(\"items\",0,{price=25})\n");
        let control_luau = String::from_utf8(entries["scripts/control.luau"].clone()).expect("utf8");
        assert!(control_luau.contains("if area==4 then\ndata.patch(\"enemies\",1,{exp=150,hp=320})\nend\n"));

        // Rejects out-of-range field value.
        let bad = Recipe { id: "bof3.bad".into(), name: "Bad".into(), changes: vec![Change { table: "growth".into(), id: 0, area: None, fields: BTreeMap::from([("power".into(), 99)]) }] };
        assert!(cook_game_data_pk4(&bad).is_err());
    }
}
