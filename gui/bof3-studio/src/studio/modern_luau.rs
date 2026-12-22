//! Modern unbounded `--!strict` Luau prototype template generators.

use serde::Serialize;

/// Modern unbounded `--!strict` Luau prototype template kinds.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ModernLuauKind {
    AffixPrototype,
    SpellPrototype,
    BossPhaseGraph,
    RunMode,
    CustomCharacter,
    CustomItem,
    CustomArea,
}

impl ModernLuauKind {
    pub fn from_label(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "spell" | "spell_prototype" => Self::SpellPrototype,
            "boss" | "boss_phase" | "boss_phase_graph" => Self::BossPhaseGraph,
            "run_mode" | "mode" => Self::RunMode,
            "character" | "custom_character" => Self::CustomCharacter,
            "item" | "custom_item" => Self::CustomItem,
            "area" | "custom_area" => Self::CustomArea,
            _ => Self::AffixPrototype,
        }
    }
}

/// Returns `(workspace_path, strict_luau_source, summary)` for a modern unbounded prototype.
pub fn modern_luau_template(kind: ModernLuauKind, mod_id: &str, proto_id: &str) -> (String, String, &'static str) {
    let full_id = format!("{mod_id}.{proto_id}");
    match kind {
        ModernLuauKind::AffixPrototype => (
            format!("scripts/prototypes/affix_{proto_id}.luau"),
            format!(
                "--!strict\nexport type AffixPrototype = {{\n    id: string,\n    label: string,\n    tier: number,\n    stat_mods: {{ [string]: number }},\n}}\n\nlocal affix: AffixPrototype = {{\n    id = \"{full_id}\",\n    label = \"Stormbound\",\n    tier = 3,\n    stat_mods = {{ power_pct = 0.25, agility_flat = 12 }},\n}}\n\nreturn affix\n"
            ),
            "unbounded AffixPrototype with string ID and open stat_mods map",
        ),
        ModernLuauKind::SpellPrototype => (
            format!("scripts/prototypes/spell_{proto_id}.luau"),
            format!(
                "--!strict\nexport type SpellPrototype = {{\n    id: string,\n    ap_cost: number,\n    element: string,\n    target_mode: string,\n    power_scale: number,\n    vfx_id: string,\n}}\n\nlocal spell: SpellPrototype = {{\n    id = \"{full_id}\",\n    ap_cost = 18,\n    element = \"wind\",\n    target_mode = \"all_enemies\",\n    power_scale = 2.4,\n    vfx_id = \"{mod_id}.vfx.gale\",\n}}\n\nreturn spell\n"
            ),
            "unbounded SpellPrototype with custom element and VFX ID",
        ),
        ModernLuauKind::BossPhaseGraph => (
            format!("scripts/prototypes/boss_{proto_id}.luau"),
            format!(
                "--!strict\nexport type PhaseNode = {{\n    id: string,\n    enter_hp_pct: number,\n    script: string,\n}}\n\nexport type BossPhaseGraph = {{\n    id: string,\n    phases: {{ PhaseNode }},\n}}\n\nlocal graph: BossPhaseGraph = {{\n    id = \"{full_id}\",\n    phases = {{\n        {{ id = \"phase_1\", enter_hp_pct = 1.0, script = \"opening\" }},\n        {{ id = \"phase_2\", enter_hp_pct = 0.5, script = \"enraged\" }},\n    }},\n}}\n\nreturn graph\n"
            ),
            "multi-phase BossPhaseGraph with threshold transitions",
        ),
        ModernLuauKind::RunMode => (
            format!("scripts/prototypes/mode_{proto_id}.luau"),
            format!(
                "--!strict\nexport type RunMode = {{\n    id: string,\n    title: string,\n    enemy_hp_scale: number,\n    allow_saves: boolean,\n}}\n\nlocal mode: RunMode = {{\n    id = \"{full_id}\",\n    title = \"Iron Gauntlet\",\n    enemy_hp_scale = 1.75,\n    allow_saves = true,\n}}\n\nreturn mode\n"
            ),
            "custom RunMode ruleset prototype",
        ),
        ModernLuauKind::CustomCharacter => (
            format!("scripts/prototypes/char_{proto_id}.luau"),
            format!(
                "--!strict\nexport type CharacterDef = {{\n    id: string,\n    display_name: string,\n    sprite_id: string,\n    base_hp: number,\n    base_ap: number,\n}}\n\nlocal character: CharacterDef = {{\n    id = \"{full_id}\",\n    display_name = \"Traveler\",\n    sprite_id = \"{mod_id}.sprite.traveler\",\n    base_hp = 180,\n    base_ap = 60,\n}}\n\nreturn character\n"
            ),
            "brand-new character prototype unbound by legacy actor slots",
        ),
        ModernLuauKind::CustomItem => (
            format!("scripts/prototypes/item_{proto_id}.luau"),
            format!(
                "--!strict\nexport type ItemDef = {{\n    id: string,\n    name: string,\n    stack_limit: number,\n    effect_script: string,\n}}\n\nlocal item: ItemDef = {{\n    id = \"{full_id}\",\n    name = \"Aether Tonic\",\n    stack_limit = 999,\n    effect_script = \"restore_ap\",\n}}\n\nreturn item\n"
            ),
            "brand-new item prototype with uncapped stack limit",
        ),
        ModernLuauKind::CustomArea => (
            format!("scripts/prototypes/area_{proto_id}.luau"),
            format!(
                "--!strict\nexport type AreaDef = {{\n    id: string,\n    mesh_id: string,\n    bgm_id: string,\n    spawn_tag: string,\n}}\n\nlocal area: AreaDef = {{\n    id = \"{full_id}\",\n    mesh_id = \"{mod_id}.mesh.sanctum\",\n    bgm_id = \"{mod_id}.bgm.sanctum\",\n    spawn_tag = \"entry_south\",\n}}\n\nreturn area\n"
            ),
            "brand-new 3D area prototype referencing glTF mesh and audio IDs",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::editors::validate_strict_luau;

    #[test]
    fn all_modern_luau_templates_pass_strict_validator() {
        for kind in [
            ModernLuauKind::AffixPrototype,
            ModernLuauKind::SpellPrototype,
            ModernLuauKind::BossPhaseGraph,
            ModernLuauKind::RunMode,
            ModernLuauKind::CustomCharacter,
            ModernLuauKind::CustomItem,
            ModernLuauKind::CustomArea,
        ] {
            let (path, src, summary) = modern_luau_template(kind, "demo.mod", "sample");
            assert!(path.ends_with(".luau"));
            assert!(!summary.is_empty());
            assert!(validate_strict_luau(&src).expect("valid strict luau").is_empty());
        }
    }
}
