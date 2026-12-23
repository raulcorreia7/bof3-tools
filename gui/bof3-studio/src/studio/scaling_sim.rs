//! Interactive multi-formula enemy scaling curve simulator.
//!
//! Mirrors the 5 runtime scaling formulas (`Classic`, `Balanced`, `Dynamic`, `Tactical`,
//! `Overdrive`), toggleable `overdrive_boost`, toggleable `enemy_pack_scaling` (Normal random
//! encounters only), `boss_scaling_mode` (`Native`, `LevelMatched`, `TieredBosses`),
//! `EnemyEncounterTier`, and Dragon Trials tier (`-5..=16`).

use serde::{Deserialize, Serialize};

/// Enemy level anchor ratio preventing extreme low-level inflation.
pub const ENEMY_LEVEL_ANCHOR: f64 = 2.0;
pub const DRAGON_TRIALS_MIN: i32 = -5;
pub const DRAGON_TRIALS_MAX: i32 = 16;

/// Selectable enemy scaling formula presets.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScalingFormula {
    Classic,
    #[default]
    Balanced,
    Dynamic,
    Tactical,
    Overdrive,
}

impl ScalingFormula {
    pub const ALL: [Self; 5] = [Self::Classic, Self::Balanced, Self::Dynamic, Self::Tactical, Self::Overdrive];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Balanced => "Balanced",
            Self::Dynamic => "Dynamic",
            Self::Tactical => "Tactical",
            Self::Overdrive => "Overdrive",
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Balanced => "balanced",
            Self::Dynamic => "dynamic",
            Self::Tactical => "tactical",
            Self::Overdrive => "overdrive",
        }
    }
}

/// Encounter classification controlling boss scaling tiers and pack scaling eligibility.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EnemyEncounterTier {
    #[default]
    Normal,
    ScriptedEvent,
    MiniBoss,
    MajorBoss,
    SuperBoss,
}

impl EnemyEncounterTier {
    pub const fn is_boss(self) -> bool {
        matches!(self, Self::MiniBoss | Self::MajorBoss | Self::SuperBoss)
    }

    pub const fn tier_multiplier(self) -> f64 {
        match self {
            Self::Normal => 1.0,
            Self::ScriptedEvent => 1.05,
            Self::MiniBoss => 1.15,
            Self::MajorBoss => 1.28,
            Self::SuperBoss => 1.45,
        }
    }
}

/// Controls how boss encounters respond to party level scaling.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BossScalingMode {
    Native,
    LevelMatched,
    #[default]
    TieredBosses,
}

/// Input parameters for a scaling curve simulation run.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ScalingSimParams {
    #[serde(default)]
    pub formula: ScalingFormula,
    #[serde(default)]
    pub overdrive_boost: bool,
    #[serde(default)]
    pub enemy_pack_scaling: bool,
    #[serde(default)]
    pub boss_scaling_mode: BossScalingMode,
    #[serde(default)]
    pub encounter_tier: EnemyEncounterTier,
    #[serde(default)]
    pub dragon_trials_tier: i32,
    #[serde(default = "default_enemy_level")]
    pub base_enemy_level: f64,
    #[serde(default = "default_base_hp")]
    pub base_hp: f64,
    #[serde(default = "default_base_pwr")]
    pub base_pwr: f64,
    #[serde(default = "default_base_def")]
    pub base_def: f64,
    #[serde(default = "default_pack_size")]
    pub pack_size: u32,
}

fn default_enemy_level() -> f64 {
    10.0
}
fn default_base_hp() -> f64 {
    180.0
}
fn default_base_pwr() -> f64 {
    24.0
}
fn default_base_def() -> f64 {
    14.0
}
fn default_pack_size() -> u32 {
    3
}

impl Default for ScalingSimParams {
    fn default() -> Self {
        Self {
            formula: ScalingFormula::Balanced,
            overdrive_boost: false,
            enemy_pack_scaling: false,
            boss_scaling_mode: BossScalingMode::TieredBosses,
            encounter_tier: EnemyEncounterTier::Normal,
            dragon_trials_tier: 0,
            base_enemy_level: default_enemy_level(),
            base_hp: default_base_hp(),
            base_pwr: default_base_pwr(),
            base_def: default_base_def(),
            pack_size: default_pack_size(),
        }
    }
}

/// One simulated stat point at a given party level.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ScalingPoint {
    pub party_level: u32,
    pub hp: u32,
    pub pwr: u32,
    pub def: u32,
    pub hp_mult: f64,
    pub pwr_mult: f64,
    pub def_mult: f64,
}

/// Output curve for one formula across sampled party levels.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FormulaCurve {
    pub id: &'static str,
    pub label: &'static str,
    pub points: Vec<ScalingPoint>,
}

/// Full multi-formula comparison bundle returned to the Studio chart.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ScalingSimReport {
    pub active_formula: &'static str,
    pub dragon_trials_tier: i32,
    pub encounter_tier: EnemyEncounterTier,
    pub curves: Vec<FormulaCurve>,
}

/// Computes bounded hyperbolic player-strength factor so high-level growth tapers smoothly.
fn bounded_ratio(party_level: f64, enemy_level: f64, ceiling: f64) -> f64 {
    let raw = (party_level + ENEMY_LEVEL_ANCHOR) / (enemy_level + ENEMY_LEVEL_ANCHOR);
    let clamped = raw.max(0.5);
    1.0 + (clamped - 1.0) * (ceiling / (ceiling + (clamped - 1.0).abs()))
}

/// Evaluates Dragon Trials multiplier (`-5..=16`).
pub fn dragon_trials_multiplier(tier: i32) -> (f64, f64, f64) {
    let t = tier.clamp(DRAGON_TRIALS_MIN, DRAGON_TRIALS_MAX) as f64;
    if t >= 0.0 { (1.0 + t * 0.095, 1.0 + t * 0.055, 1.0 + t * 0.035) } else { ((1.0 + t * 0.09).max(0.5), (1.0 + t * 0.07).max(0.55), (1.0 + t * 0.06).max(0.6)) }
}

/// Evaluates one stat point for `formula` at `party_level` with zero spell/physical double-dipping.
pub fn evaluate_point(params: &ScalingSimParams, formula: ScalingFormula, party_level: u32) -> ScalingPoint {
    let pl = party_level.max(1) as f64;
    let el = params.base_enemy_level.max(1.0);
    let (hp_exp, pwr_exp, def_exp, ceiling) = match formula {
        ScalingFormula::Classic => (0.0, 0.0, 0.0, 1.0),
        ScalingFormula::Balanced => (0.95, 0.65, 0.45, 4.5),
        ScalingFormula::Dynamic => (1.10, 0.78, 0.52, 6.0),
        ScalingFormula::Tactical => (1.05, 0.85, 0.62, 5.2),
        ScalingFormula::Overdrive => (1.32, 0.96, 0.68, 7.5),
    };

    let ratio = bounded_ratio(pl, el, ceiling);
    let boss_factor = if params.encounter_tier.is_boss() {
        match params.boss_scaling_mode {
            BossScalingMode::Native => 0.0,
            BossScalingMode::LevelMatched => 1.0,
            BossScalingMode::TieredBosses => params.encounter_tier.tier_multiplier(),
        }
    } else {
        1.0
    };

    let (mut hp_m, mut pwr_m, mut def_m) = if formula == ScalingFormula::Classic || boss_factor == 0.0 {
        (1.0, 1.0, 1.0)
    } else {
        (ratio.powf(hp_exp) * boss_factor.max(1.0), ratio.powf(pwr_exp) * (1.0 + (boss_factor - 1.0) * 0.6), ratio.powf(def_exp) * (1.0 + (boss_factor - 1.0) * 0.45))
    };

    if params.overdrive_boost {
        hp_m *= 1.25;
        pwr_m *= 1.15;
        def_m *= 1.10;
    }

    // Pack scaling applies only to Normal random encounters when toggled on.
    if params.enemy_pack_scaling && params.encounter_tier == EnemyEncounterTier::Normal && params.pack_size > 1 {
        let extra = (params.pack_size.saturating_sub(1)).min(4) as f64;
        hp_m *= 1.0 + extra * 0.06;
        pwr_m *= 1.0 + extra * 0.03;
    }

    let (dt_hp, dt_pwr, dt_def) = dragon_trials_multiplier(params.dragon_trials_tier);
    hp_m = (hp_m * dt_hp).max(0.25);
    pwr_m = (pwr_m * dt_pwr).max(0.25);
    def_m = (def_m * dt_def).max(0.25);

    ScalingPoint {
        party_level,
        hp: (params.base_hp.max(1.0) * hp_m).round().max(1.0) as u32,
        pwr: (params.base_pwr.max(1.0) * pwr_m).round().max(1.0) as u32,
        def: (params.base_def.max(1.0) * def_m).round().max(1.0) as u32,
        hp_mult: (hp_m * 100.0).round() / 100.0,
        pwr_mult: (pwr_m * 100.0).round() / 100.0,
        def_mult: (def_m * 100.0).round() / 100.0,
    }
}

/// Runs all 5 formulas across representative party levels (`1..=99`) for side-by-side comparison.
pub fn simulate_curves(params: &ScalingSimParams) -> ScalingSimReport {
    let levels = [1u32, 5, 10, 15, 20, 25, 30, 40, 50, 60, 70, 80, 90, 99];
    let clamped_tier = params.dragon_trials_tier.clamp(DRAGON_TRIALS_MIN, DRAGON_TRIALS_MAX);
    let mut normalized = params.clone();
    normalized.dragon_trials_tier = clamped_tier;
    let curves = ScalingFormula::ALL.into_iter().map(|f| FormulaCurve { id: f.id(), label: f.label(), points: levels.into_iter().map(|lv| evaluate_point(&normalized, f, lv)).collect() }).collect();
    ScalingSimReport { active_formula: params.formula.id(), dragon_trials_tier: clamped_tier, encounter_tier: params.encounter_tier, curves }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_formula_curves_respect_def_lt_pwr_and_pack_rules() {
        let params = ScalingSimParams {
            formula: ScalingFormula::Balanced,
            overdrive_boost: false,
            enemy_pack_scaling: true,
            boss_scaling_mode: BossScalingMode::TieredBosses,
            encounter_tier: EnemyEncounterTier::Normal,
            dragon_trials_tier: 0,
            base_enemy_level: 10.0,
            base_hp: 200.0,
            base_pwr: 30.0,
            base_def: 20.0,
            pack_size: 4,
        };
        let rep = simulate_curves(&params);
        assert_eq!(rep.curves.len(), 5);

        let bal_50 = evaluate_point(&params, ScalingFormula::Balanced, 50);
        let ov_50 = evaluate_point(&params, ScalingFormula::Overdrive, 50);
        let cls_50 = evaluate_point(&params, ScalingFormula::Classic, 50);
        assert!(ov_50.hp > bal_50.hp);
        assert!(bal_50.hp > cls_50.hp);
        assert!(bal_50.def_mult < bal_50.pwr_mult, "DEF exponent must stay below PWR exponent");

        // Pack scaling must not affect boss tiers.
        let mut boss_no_pack = params.clone();
        boss_no_pack.encounter_tier = EnemyEncounterTier::MajorBoss;
        boss_no_pack.enemy_pack_scaling = false;
        let mut boss_with_pack = boss_no_pack.clone();
        boss_with_pack.enemy_pack_scaling = true;
        assert_eq!(evaluate_point(&boss_no_pack, ScalingFormula::Balanced, 40), evaluate_point(&boss_with_pack, ScalingFormula::Balanced, 40));

        // Dragon Trials clamps to -5..=16.
        let neg = evaluate_point(&ScalingSimParams { dragon_trials_tier: -99, ..ScalingSimParams::default() }, ScalingFormula::Classic, 10);
        let pos = evaluate_point(&ScalingSimParams { dragon_trials_tier: 99, ..ScalingSimParams::default() }, ScalingFormula::Classic, 10);
        assert!(neg.hp < pos.hp);
    }
}
