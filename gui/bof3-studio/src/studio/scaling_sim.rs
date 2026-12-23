//! Interactive multi-formula enemy scaling curve simulator.
//!
//! Mirrors the 5 runtime scaling formulas (`Classic`, `Balanced`, `Dynamic`, `Tactical`,
//! `Overdrive`), toggleable `overdrive_boost`, toggleable `enemy_pack_scaling` (Normal random
//! encounters only), `boss_scaling_mode` (`Native`, `LevelMatched`, `TieredBosses`),
//! `EnemyEncounterTier`, Dragon Trials tier (`-5..=16`), piecewise effective growth level,
//! and unified physical hit/evasion preview metrics.

use serde::{Deserialize, Serialize};

/// Enemy level anchor ratio preventing extreme low-level inflation.
pub const ENEMY_LEVEL_ANCHOR: f64 = 2.0;
pub const DRAGON_TRIALS_MIN: i32 = -5;
pub const DRAGON_TRIALS_MAX: i32 = 16;

/// Per-tier power-law scaling exponents (`DEF < PWR` to avoid 1-damage walls).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TierExponents {
    pub hp: f64,
    pub pwr: f64,
    pub def: f64,
    pub agi: f64,
}

pub const NORMAL_TIER_EXPONENTS: TierExponents = TierExponents { hp: 1.08, pwr: 0.86, def: 0.74, agi: 0.50 };
pub const MINI_BOSS_TIER_EXPONENTS: TierExponents = TierExponents { hp: 1.12, pwr: 0.88, def: 0.76, agi: 0.52 };
pub const MAJOR_BOSS_TIER_EXPONENTS: TierExponents = TierExponents { hp: 1.16, pwr: 0.90, def: 0.78, agi: 0.54 };
pub const SUPER_BOSS_TIER_EXPONENTS: TierExponents = TierExponents { hp: 1.20, pwr: 0.92, def: 0.80, agi: 0.56 };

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

    pub const fn boss_pressure_mult(self) -> f64 {
        match self {
            Self::Classic | Self::Balanced => 1.00,
            Self::Dynamic => 1.02,
            Self::Tactical => 1.05,
            Self::Overdrive => 1.08,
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

    pub const fn exponents(self) -> TierExponents {
        match self {
            Self::Normal | Self::ScriptedEvent => NORMAL_TIER_EXPONENTS,
            Self::MiniBoss => MINI_BOSS_TIER_EXPONENTS,
            Self::MajorBoss => MAJOR_BOSS_TIER_EXPONENTS,
            Self::SuperBoss => SUPER_BOSS_TIER_EXPONENTS,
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
    #[serde(default = "default_base_agi")]
    pub base_agi: f64,
    #[serde(default = "default_pack_size")]
    pub pack_size: u32,
    #[serde(default = "default_party_accuracy")]
    pub party_accuracy: i64,
    #[serde(default = "default_party_evasion")]
    pub party_evasion: i64,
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
fn default_base_agi() -> f64 {
    14.0
}
fn default_pack_size() -> u32 {
    3
}
fn default_party_accuracy() -> i64 {
    88
}
fn default_party_evasion() -> i64 {
    12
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
            base_agi: default_base_agi(),
            pack_size: default_pack_size(),
            party_accuracy: default_party_accuracy(),
            party_evasion: default_party_evasion(),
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
    pub agi: u32,
    pub hp_mult: f64,
    pub pwr_mult: f64,
    pub def_mult: f64,
    pub agi_mult: f64,
    pub hit_pct: i64,
    pub evade_pct: i64,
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

/// Piecewise effective growth level matching the runtime calibration curve.
pub fn effective_growth_level(lvl: f64) -> f64 {
    let clamped = lvl.max(1.0);
    if clamped <= 40.0 {
        clamped + ENEMY_LEVEL_ANCHOR
    } else if clamped <= 99.0 {
        42.0 + 0.28 * (clamped - 40.0)
    } else {
        58.52 + 0.14 * (clamped - 99.0)
    }
}

/// Dragon Trials multiplier bundle across HP, PWR, DEF, and AGI.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragonTrialMultipliers {
    pub hp: f64,
    pub pwr: f64,
    pub def: f64,
    pub agi: f64,
}

/// Logarithmic Dragon Trials post-99 progression pressure factor.
pub fn eval_dragon_trial_progression(tier: i32, party_avg_level: f64) -> f64 {
    let clamped = tier.clamp(DRAGON_TRIALS_MIN, DRAGON_TRIALS_MAX);
    if clamped <= 0 || party_avg_level <= 99.0 {
        return 1.0;
    }
    1.0 + 0.08 * (1.0 + (party_avg_level - 99.0) / 50.0).ln() * (clamped.min(16) as f64 / 16.0)
}

/// Evaluates Dragon Trials multipliers (`-5..=16`) with post-99 pressure and optional boss bonus.
pub fn dragon_trials_profile(tier: i32, party_avg_level: f64, is_boss: bool) -> DragonTrialMultipliers {
    let clamped = tier.clamp(DRAGON_TRIALS_MIN, DRAGON_TRIALS_MAX);
    if clamped == 0 {
        return DragonTrialMultipliers { hp: 1.0, pwr: 1.0, def: 1.0, agi: 1.0 };
    }
    if clamped > 0 {
        let t = clamped as f64;
        let pressure = eval_dragon_trial_progression(clamped, party_avg_level);
        let sqrt_p = pressure.sqrt();
        let boss_hp = if is_boss { 1.0 + 0.015 * t } else { 1.0 };
        let boss_pwr = if is_boss { 1.0 + 0.008 * t } else { 1.0 };
        DragonTrialMultipliers { hp: 1.10_f64.powi(clamped) * pressure * boss_hp, pwr: 1.032_f64.powi(clamped) * sqrt_p * boss_pwr, def: 1.016_f64.powi(clamped), agi: 1.015_f64.powi(clamped) }
    } else {
        let u = -clamped;
        DragonTrialMultipliers { hp: 0.86_f64.powi(u), pwr: 0.92_f64.powi(u), def: 0.92_f64.powi(u), agi: 0.95_f64.powi(u) }
    }
}

/// Evaluates base Dragon Trials multipliers `(hp, pwr, def)` at standard level range.
pub fn dragon_trials_multiplier(tier: i32) -> (f64, f64, f64) {
    let m = dragon_trials_profile(tier, 50.0, false);
    (m.hp, m.pwr, m.def)
}

/// Standard 2RN True Hit curve (returns exact percentage in `0..=100`).
pub fn eval_true_hit_2rn(pct: i64) -> i64 {
    let p = pct.clamp(0, 100);
    if p <= 50 {
        (p * (2 * p + 1) + 50) / 100
    } else {
        let miss = 100 - p;
        100 - (miss * (2 * miss - 1) + 50) / 100
    }
}

/// Applies 2RN True Hit only above 50% so low hit rates remain honest.
pub fn eval_true_hit_above_half(pct: i64) -> i64 {
    if pct > 50 { eval_true_hit_2rn(pct) } else { pct.clamp(0, 100) }
}

/// Inputs for unified physical hit chance evaluation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HitChanceRequest {
    pub raw_accuracy: i64,
    pub atk_agi: i64,
    pub def_agi: i64,
    pub atk_level: i64,
    pub def_level: i64,
    pub def_evasion: i64,
    pub is_party_attacker: bool,
    pub modern: bool,
    pub lucky: bool,
}

/// Unified physical hit chance matching runtime combat calibration.
pub fn eval_physical_hit_chance_pct(req: HitChanceRequest) -> i64 {
    let base = req.raw_accuracy.clamp(1, 100);
    let agi_denom = (req.atk_agi + req.def_agi + 30).max(1) as f64;
    let agi_delta = (16.0 * (req.atk_agi - req.def_agi) as f64 / agi_denom).round() as i64;
    let lvl_delta = if req.atk_level > 0 && req.def_level > 0 { ((req.atk_level - req.def_level) / 4).clamp(-5, 5) } else { 0 };
    let def_eva_pen = 18.min(req.def_evasion.max(0) / 2);
    let rng_bonus = if req.is_party_attacker {
        if req.lucky {
            7
        } else if req.modern {
            3
        } else {
            0
        }
    } else {
        0
    };
    let raw = (base + agi_delta + lvl_delta - def_eva_pen + rng_bonus).clamp(25, 100);
    if req.is_party_attacker && (req.modern || req.lucky) { eval_true_hit_above_half(raw) } else { raw }
}

/// Inputs for unified physical evasion chance evaluation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EvadeChanceRequest {
    pub raw_evasion: i64,
    pub atk_agi: i64,
    pub def_agi: i64,
    pub atk_accuracy: i64,
    pub is_party_defender: bool,
    pub modern: bool,
    pub lucky: bool,
    pub overdrive_scaling: bool,
}

/// Unified physical evasion chance matching runtime combat calibration.
pub fn eval_physical_evade_chance_pct(req: EvadeChanceRequest) -> i64 {
    let base = req.raw_evasion.clamp(0, 100);
    let agi_denom = (req.def_agi + req.atk_agi + 30).max(1) as f64;
    let agi_delta = (22.0 * (req.def_agi - req.atk_agi) as f64 / agi_denom).round() as i64;
    let acc_gap = if req.atk_accuracy > 0 && req.atk_accuracy < 100 { (100 - req.atk_accuracy) / 2 } else { 0 };
    let rng_bonus = if req.is_party_defender {
        if req.lucky {
            8
        } else if req.modern {
            4
        } else {
            0
        }
    } else {
        0
    };
    let od_bonus = if req.is_party_defender && req.overdrive_scaling { 3 } else { 0 };
    let floor_eva = if base > 0 { 1.max(base / 2) } else { 0 };
    (base + agi_delta + acc_gap + rng_bonus + od_bonus).clamp(floor_eva, 65)
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Evaluates one stat point for `formula` at `party_level` with zero spell/physical double-dipping.
pub fn evaluate_point(params: &ScalingSimParams, formula: ScalingFormula, party_level: u32) -> ScalingPoint {
    let pl = party_level.max(1) as f64;
    let el = params.base_enemy_level.max(1.0);
    let ratio = (effective_growth_level(pl) / effective_growth_level(el)).max(0.5);

    let tier = if params.encounter_tier.is_boss() && params.boss_scaling_mode == BossScalingMode::LevelMatched { EnemyEncounterTier::Normal } else { params.encounter_tier };
    let exps = tier.exponents();

    let skip_level_scaling = formula == ScalingFormula::Classic || (params.encounter_tier.is_boss() && params.boss_scaling_mode == BossScalingMode::Native);

    let (mut hp_m, mut pwr_m, mut def_m, mut agi_m) = if skip_level_scaling {
        (1.0, 1.0, 1.0, 1.0)
    } else {
        // Dynamic and Overdrive apply a halved mid-curve boost to stay bounded against real stats.
        let mid_curve_boost = match formula {
            ScalingFormula::Dynamic => 1.0 + 0.04 * (ratio - 1.0).max(0.0) / (1.0 + (ratio - 1.0).abs()),
            ScalingFormula::Overdrive => 1.0 + 0.06 * (ratio - 1.0).max(0.0) / (1.0 + (ratio - 1.0).abs()),
            _ => 1.0,
        };
        let (pwr_tune, def_tune) = match formula {
            ScalingFormula::Tactical => (1.04, 1.03),
            ScalingFormula::Overdrive => (1.06, 1.0),
            _ => (1.0, 1.0),
        };
        (ratio.powf(exps.hp) * mid_curve_boost, ratio.powf(exps.pwr) * mid_curve_boost * pwr_tune, ratio.powf(exps.def) * def_tune, ratio.powf(exps.agi))
    };

    if params.encounter_tier.is_boss() {
        let pressure = formula.boss_pressure_mult();
        hp_m *= pressure;
        pwr_m *= pressure;
    }

    if params.overdrive_boost {
        hp_m *= 1.04;
        pwr_m *= 1.04;
    }

    // Pack scaling applies only to Normal random encounters when toggled on.
    if params.enemy_pack_scaling && params.encounter_tier == EnemyEncounterTier::Normal && params.pack_size > 1 {
        let extra = (params.pack_size.saturating_sub(1)).min(4) as f64;
        hp_m *= 1.0 + extra * 0.06;
        pwr_m *= 1.0 + extra * 0.03;
    }

    let dt = dragon_trials_profile(params.dragon_trials_tier, pl, params.encounter_tier.is_boss());
    hp_m = (hp_m * dt.hp).max(0.25);
    pwr_m = (pwr_m * dt.pwr).max(0.25);
    def_m = (def_m * dt.def).max(0.25);
    agi_m = (agi_m * dt.agi).max(0.25);

    let enemy_agi = (params.base_agi.max(1.0) * agi_m).round().max(1.0) as i64;
    let party_agi = (10.0 + pl * 1.15).round() as i64;
    let modern = formula != ScalingFormula::Classic;

    let hit_pct = eval_physical_hit_chance_pct(HitChanceRequest {
        raw_accuracy: params.party_accuracy,
        atk_agi: party_agi,
        def_agi: enemy_agi,
        atk_level: party_level as i64,
        def_level: params.base_enemy_level.round() as i64,
        def_evasion: 6,
        is_party_attacker: true,
        modern,
        lucky: false,
    });
    let evade_pct = eval_physical_evade_chance_pct(EvadeChanceRequest {
        raw_evasion: params.party_evasion,
        atk_agi: enemy_agi,
        def_agi: party_agi,
        atk_accuracy: 92,
        is_party_defender: true,
        modern,
        lucky: false,
        overdrive_scaling: params.overdrive_boost,
    });

    ScalingPoint {
        party_level,
        hp: (params.base_hp.max(1.0) * hp_m).round().max(1.0) as u32,
        pwr: (params.base_pwr.max(1.0) * pwr_m).round().max(1.0) as u32,
        def: (params.base_def.max(1.0) * def_m).round().max(1.0) as u32,
        agi: enemy_agi as u32,
        hp_mult: round2(hp_m),
        pwr_mult: round2(pwr_m),
        def_mult: round2(def_m),
        agi_mult: round2(agi_m),
        hit_pct,
        evade_pct,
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
    fn effective_growth_level_and_tier_exponents_match_spec() {
        assert!((effective_growth_level(10.0) - 12.0).abs() < 1e-9);
        assert!((effective_growth_level(40.0) - 42.0).abs() < 1e-9);
        assert!((effective_growth_level(99.0) - 58.52).abs() < 1e-9);
        assert!((effective_growth_level(255.0) - 80.36).abs() < 1e-9);

        assert!((NORMAL_TIER_EXPONENTS.hp - 1.08).abs() < 1e-9);
        assert!((MINI_BOSS_TIER_EXPONENTS.def - 0.76).abs() < 1e-9);
        assert!((MAJOR_BOSS_TIER_EXPONENTS.pwr - 0.90).abs() < 1e-9);
        assert!((SUPER_BOSS_TIER_EXPONENTS.agi - 0.56).abs() < 1e-9);
    }

    #[test]
    fn dragon_trials_and_hit_evade_match_spec() {
        let pos = dragon_trials_profile(8, 50.0, false);
        assert!((pos.hp - 1.10_f64.powi(8)).abs() < 1e-9);
        assert!((pos.pwr - 1.032_f64.powi(8)).abs() < 1e-9);
        assert!((pos.def - 1.016_f64.powi(8)).abs() < 1e-9);
        assert!((pos.agi - 1.015_f64.powi(8)).abs() < 1e-9);

        let boss = dragon_trials_profile(10, 50.0, true);
        assert!((boss.hp - 1.10_f64.powi(10) * 1.15).abs() < 1e-9);
        assert!((boss.pwr - 1.032_f64.powi(10) * 1.08).abs() < 1e-9);
        assert!((boss.def - 1.016_f64.powi(10)).abs() < 1e-9);
        assert!((boss.agi - 1.015_f64.powi(10)).abs() < 1e-9);

        let p200 = eval_dragon_trial_progression(16, 200.0);
        assert!(p200 > 1.05);
        assert!((eval_dragon_trial_progression(16, 99.0) - 1.0).abs() < 1e-9);

        let neg = dragon_trials_profile(-3, 50.0, false);
        assert!((neg.hp - 0.86_f64.powi(3)).abs() < 1e-9);
        assert!((neg.pwr - 0.92_f64.powi(3)).abs() < 1e-9);
        assert!((neg.def - 0.92_f64.powi(3)).abs() < 1e-9);
        assert!((neg.agi - 0.95_f64.powi(3)).abs() < 1e-9);

        assert_eq!(eval_true_hit_above_half(40), 40);
        assert!(eval_true_hit_above_half(80) > 80);

        let hit = eval_physical_hit_chance_pct(HitChanceRequest {
            raw_accuracy: 90,
            atk_agi: 40,
            def_agi: 20,
            atk_level: 30,
            def_level: 20,
            def_evasion: 10,
            is_party_attacker: true,
            modern: true,
            lucky: false,
        });
        assert!((25..=100).contains(&hit));

        let evade = eval_physical_evade_chance_pct(EvadeChanceRequest {
            raw_evasion: 16,
            atk_agi: 20,
            def_agi: 40,
            atk_accuracy: 88,
            is_party_defender: true,
            modern: true,
            lucky: false,
            overdrive_scaling: true,
        });
        assert!((8..=65).contains(&evade));
    }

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
            base_agi: 14.0,
            pack_size: 4,
            party_accuracy: 88,
            party_evasion: 12,
        };
        let rep = simulate_curves(&params);
        assert_eq!(rep.curves.len(), 5);

        let bal_50 = evaluate_point(&params, ScalingFormula::Balanced, 50);
        let ov_50 = evaluate_point(&params, ScalingFormula::Overdrive, 50);
        let cls_50 = evaluate_point(&params, ScalingFormula::Classic, 50);
        assert!(ov_50.hp > bal_50.hp);
        assert!(bal_50.hp > cls_50.hp);
        assert!(bal_50.def_mult < bal_50.pwr_mult, "DEF exponent must stay below PWR exponent");
        assert!((25..=100).contains(&bal_50.hit_pct));
        assert!((0..=65).contains(&bal_50.evade_pct));

        // Pack scaling must not affect boss tiers.
        let mut boss_no_pack = params.clone();
        boss_no_pack.encounter_tier = EnemyEncounterTier::MajorBoss;
        boss_no_pack.enemy_pack_scaling = false;
        let mut boss_with_pack = boss_no_pack.clone();
        boss_with_pack.enemy_pack_scaling = true;
        assert_eq!(evaluate_point(&boss_no_pack, ScalingFormula::Balanced, 40), evaluate_point(&boss_with_pack, ScalingFormula::Balanced, 40));

        // Overdrive boost applies +4% only to HP and PWR, never DEF or AGI.
        let mut od_params = params.clone();
        od_params.overdrive_boost = true;
        let od_pt = evaluate_point(&od_params, ScalingFormula::Balanced, 40);
        let base_pt = evaluate_point(&params, ScalingFormula::Balanced, 40);
        assert!(od_pt.hp > base_pt.hp);
        assert!(od_pt.pwr > base_pt.pwr);
        assert_eq!(od_pt.def, base_pt.def);
        assert_eq!(od_pt.agi, base_pt.agi);

        // Dragon Trials clamps to -5..=16.
        let neg = evaluate_point(&ScalingSimParams { dragon_trials_tier: -99, ..ScalingSimParams::default() }, ScalingFormula::Classic, 10);
        let pos = evaluate_point(&ScalingSimParams { dragon_trials_tier: 99, ..ScalingSimParams::default() }, ScalingFormula::Classic, 10);
        assert!(neg.hp < pos.hp);
    }
}
