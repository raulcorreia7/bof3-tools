//! Interactive multi-formula enemy scaling curve simulator.
//!
//! Mirrors the 5 runtime scaling formulas (`Classic`, `Balanced`, `Dynamic`, `Tactical`,
//! `Overdrive`), toggleable `overdrive_boost`, toggleable `enemy_pack_scaling` (Normal random
//! encounters only), `boss_scaling_mode` (`Native`, `LevelMatched`, `TieredBosses`),
//! `EnemyEncounterTier`, Dragon Trials tier (`-5..=16`), piecewise effective growth level,
//! full-spectrum `ScaleCurveProfile` multipliers, and unified hit/evasion/status/revive/buff
//! preview metrics.

use serde::{Deserialize, Serialize};

/// Enemy level anchor ratio preventing extreme low-level inflation.
pub const ENEMY_LEVEL_ANCHOR: f64 = 2.0;
pub const DRAGON_TRIALS_MIN: i32 = -5;
pub const DRAGON_TRIALS_MAX: i32 = 16;

pub const REVIVE_CLASSIC_HIT_PCT: i64 = 75;
pub const HIT_MODERN_BONUS_PCT: i64 = 2;
pub const HIT_LUCKY_BONUS_PCT: i64 = 4;
pub const EVADE_MODERN_BONUS_PCT: i64 = 2;
pub const EVADE_LUCKY_BONUS_PCT: i64 = 4;
pub const STATUS_INT_ANCHOR: f64 = 60.0;
pub const STATUS_INT_DELTA_SCALE: f64 = 28.0;
pub const STATUS_MIN_PCT: i64 = 35;
pub const STATUS_MAX_PCT: i64 = 95;
pub const STATUS_MODERN_BONUS_PCT: i64 = 4;
pub const STATUS_LUCKY_BONUS_PCT: i64 = 7;

pub const ENEMY_PACK_ADAPTIVE: u32 = 4;
pub const MAX_ENEMY_PACK_SCALING: u32 = 4;
pub const AREA_SCALING_DEFAULT: u32 = 0;
pub const AREA_SCALING_OFFSET_DEFAULT: i32 = 0;

pub const DIFFICULTY_LEVEL_STEP_PCT: i32 = 0;
pub const DIFFICULTY_PACK_STEP_PCT: i32 = 6;
pub const DIFFICULTY_MAX_PCT: i32 = 124;

pub const OVERDRIVE_BOSS_PRESSURE_MULT: f64 = 1.03;
pub const BOSS_DRAGON_TRIAL_HP_BONUS_PER_TIER: f64 = 0.012;
pub const BOSS_DRAGON_TRIAL_OFF_BONUS_PER_TIER: f64 = 0.006;

pub const BUFF_STEP_CAP_PCT: i64 = 50;
pub const BUFF_OVERDRIVE_BONUS_PCT: f64 = 10.0;
pub const BUFF_SCALE_INT_HALF_K: f64 = 180.0;
pub const DEBUFF_CAP_NORMAL: i64 = -30;
pub const DEBUFF_CAP_BOSS: i64 = -22;
pub const BOSS_DEBUFF_BASE_FACTOR: f64 = 0.70;
pub const DEBUFF_INT_ANCHOR: f64 = 60.0;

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

/// Full-spectrum per-formula tuning profile matching runtime combat calibration.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct ScaleCurveProfile {
    pub player_growth_pct: i32,
    pub enemy_stat_mult: f64,
    pub boss_pressure_mult: f64,
    pub enemy_reward_mult: f64,
    pub item_effect_mult: f64,
    pub weapon_effect_mult: f64,
    pub buff_max_bonus_pct: f64,
    pub debuff_ratio_scale: f64,
    pub hit_evade_bias_pct: i32,
    pub status_hit_bias_pct: i32,
    pub stat_leverage_mult: f64,
    pub regen_mult: f64,
    pub percent_hp_bonus_pct: i32,
}

pub const SCALE_CURVE_PROFILES: [ScaleCurveProfile; 5] = [
    // Classic
    ScaleCurveProfile {
        player_growth_pct: 100,
        enemy_stat_mult: 1.00,
        boss_pressure_mult: 1.00,
        enemy_reward_mult: 1.00,
        item_effect_mult: 1.00,
        weapon_effect_mult: 1.00,
        buff_max_bonus_pct: 20.0,
        debuff_ratio_scale: 0.20,
        hit_evade_bias_pct: 0,
        status_hit_bias_pct: 0,
        stat_leverage_mult: 0.90,
        regen_mult: 1.00,
        percent_hp_bonus_pct: 0,
    },
    // Balanced
    ScaleCurveProfile {
        player_growth_pct: 100,
        enemy_stat_mult: 1.00,
        boss_pressure_mult: 1.00,
        enemy_reward_mult: 1.00,
        item_effect_mult: 1.05,
        weapon_effect_mult: 1.10,
        buff_max_bonus_pct: 40.0,
        debuff_ratio_scale: 0.35,
        hit_evade_bias_pct: 0,
        status_hit_bias_pct: 0,
        stat_leverage_mult: 1.00,
        regen_mult: 1.05,
        percent_hp_bonus_pct: 5,
    },
    // Dynamic
    ScaleCurveProfile {
        player_growth_pct: 105,
        enemy_stat_mult: 1.00,
        boss_pressure_mult: 1.00,
        enemy_reward_mult: 1.04,
        item_effect_mult: 1.10,
        weapon_effect_mult: 1.15,
        buff_max_bonus_pct: 45.0,
        debuff_ratio_scale: 0.40,
        hit_evade_bias_pct: 2,
        status_hit_bias_pct: 3,
        stat_leverage_mult: 1.08,
        regen_mult: 1.08,
        percent_hp_bonus_pct: 8,
    },
    // Tactical
    ScaleCurveProfile {
        player_growth_pct: 100,
        enemy_stat_mult: 1.03,
        boss_pressure_mult: 1.04,
        enemy_reward_mult: 1.08,
        item_effect_mult: 1.08,
        weapon_effect_mult: 1.12,
        buff_max_bonus_pct: 50.0,
        debuff_ratio_scale: 0.48,
        hit_evade_bias_pct: -2,
        status_hit_bias_pct: 4,
        stat_leverage_mult: 1.25,
        regen_mult: 1.00,
        percent_hp_bonus_pct: 6,
    },
    // Overdrive
    ScaleCurveProfile {
        player_growth_pct: 112,
        enemy_stat_mult: 1.05,
        boss_pressure_mult: 1.06,
        enemy_reward_mult: 1.12,
        item_effect_mult: 1.20,
        weapon_effect_mult: 1.25,
        buff_max_bonus_pct: 55.0,
        debuff_ratio_scale: 0.45,
        hit_evade_bias_pct: 4,
        status_hit_bias_pct: 6,
        stat_leverage_mult: 1.12,
        regen_mult: 1.18,
        percent_hp_bonus_pct: 12,
    },
];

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

    pub const fn index(self) -> usize {
        match self {
            Self::Classic => 0,
            Self::Balanced => 1,
            Self::Dynamic => 2,
            Self::Tactical => 3,
            Self::Overdrive => 4,
        }
    }

    pub const fn profile(self) -> ScaleCurveProfile {
        SCALE_CURVE_PROFILES[self.index()]
    }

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
        self.profile().boss_pressure_mult
    }
}

/// Non-stacking heroic boost check (`Overdrive` already carries its own boost).
pub const fn heroic_boost_active(formula: ScalingFormula, overdrive_scaling: bool) -> bool {
    overdrive_scaling && !matches!(formula, ScalingFormula::Overdrive)
}

/// Pack-only encounter difficulty percentage (`100..=124`).
pub fn eval_encounter_difficulty_pct(pack_scaling: u32, world_tier: i32) -> i32 {
    let clamped_pack = pack_scaling.min(MAX_ENEMY_PACK_SCALING);
    let effective_pack = if clamped_pack == ENEMY_PACK_ADAPTIVE { (world_tier.clamp(0, DRAGON_TRIALS_MAX) / 4) as u32 } else { clamped_pack };
    (100 + DIFFICULTY_LEVEL_STEP_PCT + (effective_pack as i32) * DIFFICULTY_PACK_STEP_PCT).clamp(100, DIFFICULTY_MAX_PCT)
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
    #[default]
    Native,
    LevelMatched,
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
            boss_scaling_mode: BossScalingMode::Native,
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
    pub reward_mult: f64,
    pub difficulty_pct: i32,
    pub hit_pct: i64,
    pub evade_pct: i64,
    pub status_hit_pct: i64,
    pub revive_hit_pct: i64,
    pub buff_delta: i64,
    pub debuff_delta: i64,
}

/// Output curve for one formula across sampled party levels.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FormulaCurve {
    pub id: &'static str,
    pub label: &'static str,
    pub profile: ScaleCurveProfile,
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

/// Dynamic Dragon Trials coupling bundle adapting party progression and sustain.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct DynamicDifficultyCoupling {
    pub growth_bonus_pct: i32,
    pub heal_item_mult: f64,
    pub buff_dt_bonus_pct: f64,
    pub regen_dt_mult: f64,
}

/// Evaluates bounded Dragon Trials coupling across growth, healing, buffs, and regen.
pub fn eval_dynamic_difficulty_coupling(world_tier: i32, formula: ScalingFormula) -> DynamicDifficultyCoupling {
    let pos_dt = world_tier.clamp(0, DRAGON_TRIALS_MAX);
    if pos_dt == 0 {
        return DynamicDifficultyCoupling { growth_bonus_pct: 0, heal_item_mult: 1.0, buff_dt_bonus_pct: 0.0, regen_dt_mult: 1.0 };
    }
    let curve_adj = if formula == ScalingFormula::Classic { 0.85 } else { 1.0 };
    let dt_f = pos_dt as f64;
    DynamicDifficultyCoupling {
        growth_bonus_pct: (pos_dt / 4).min(4),
        heal_item_mult: 1.0 + (0.015 * dt_f).min(0.24) * curve_adj,
        buff_dt_bonus_pct: (0.75 * dt_f).min(12.0) * curve_adj,
        regen_dt_mult: 1.0 + (0.02 * dt_f).min(0.20),
    }
}

/// Scales a positive player level-up stat gain using the active curve profile and Dragon Trials.
pub fn scale_player_level_up_gain(gain: i64, formula: ScalingFormula, overdrive_scaling: bool) -> i64 {
    scale_player_level_up_gain_with_tier(gain, formula, overdrive_scaling, 0)
}

/// Scales a positive player level-up stat gain with explicit Dragon Trials coupling.
pub fn scale_player_level_up_gain_with_tier(gain: i64, formula: ScalingFormula, overdrive_scaling: bool, world_tier: i32) -> i64 {
    if gain <= 0 || (formula == ScalingFormula::Classic && !overdrive_scaling && world_tier <= 0) {
        return gain;
    }
    let coupling = eval_dynamic_difficulty_coupling(world_tier, formula);
    let pct = (formula.profile().player_growth_pct + coupling.growth_bonus_pct) as f64 + if overdrive_scaling { 6.0 } else { 0.0 };
    ((gain as f64 * pct) / 100.0).round().max(gain as f64) as i64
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

/// Evaluates Dragon Trials multipliers (`-5..=16`) with post-99 pressure and optional tiered boss bonus.
pub fn dragon_trials_profile(tier: i32, party_avg_level: f64, is_boss_tiered: bool) -> DragonTrialMultipliers {
    let clamped = tier.clamp(DRAGON_TRIALS_MIN, DRAGON_TRIALS_MAX);
    if clamped == 0 {
        return DragonTrialMultipliers { hp: 1.0, pwr: 1.0, def: 1.0, agi: 1.0 };
    }
    if clamped > 0 {
        let t = clamped as f64;
        let pressure = eval_dragon_trial_progression(clamped, party_avg_level);
        let sqrt_p = pressure.sqrt();
        let boss_hp = if is_boss_tiered { 1.0 + BOSS_DRAGON_TRIAL_HP_BONUS_PER_TIER * t } else { 1.0 };
        let boss_pwr = if is_boss_tiered { 1.0 + BOSS_DRAGON_TRIAL_OFF_BONUS_PER_TIER * t } else { 1.0 };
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
    pub curve: ScalingFormula,
}

/// Unified physical hit chance matching runtime combat calibration.
pub fn eval_physical_hit_chance_pct(req: HitChanceRequest) -> i64 {
    let profile = req.curve.profile();
    let base = req.raw_accuracy.clamp(1, 100);
    let agi_denom = (req.atk_agi + req.def_agi + 30).max(1) as f64;
    let agi_delta = (16.0 * (req.atk_agi - req.def_agi) as f64 / agi_denom * profile.stat_leverage_mult).round() as i64;
    let lvl_delta = if req.atk_level > 0 && req.def_level > 0 { ((req.atk_level - req.def_level) / 4).clamp(-5, 5) } else { 0 };
    let def_eva_pen = 18.min(req.def_evasion.max(0) / 2);
    let rng_bonus = if req.is_party_attacker {
        if req.lucky {
            HIT_LUCKY_BONUS_PCT
        } else if req.modern {
            HIT_MODERN_BONUS_PCT
        } else {
            0
        }
    } else {
        0
    };
    let curve_bias = if req.is_party_attacker { profile.hit_evade_bias_pct as i64 } else { 0 };
    let raw = (base + agi_delta + lvl_delta - def_eva_pen + rng_bonus + curve_bias).clamp(25, 100);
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
    pub curve: ScalingFormula,
}

/// Unified physical evasion chance matching runtime combat calibration.
pub fn eval_physical_evade_chance_pct(req: EvadeChanceRequest) -> i64 {
    let profile = req.curve.profile();
    let base = req.raw_evasion.clamp(0, 100);
    let agi_denom = (req.def_agi + req.atk_agi + 30).max(1) as f64;
    let agi_delta = (22.0 * (req.def_agi - req.atk_agi) as f64 / agi_denom * profile.stat_leverage_mult).round() as i64;
    let acc_gap = if req.atk_accuracy > 0 && req.atk_accuracy < 100 { (100 - req.atk_accuracy) / 2 } else { 0 };
    let rng_bonus = if req.is_party_defender {
        if req.lucky {
            EVADE_LUCKY_BONUS_PCT
        } else if req.modern {
            EVADE_MODERN_BONUS_PCT
        } else {
            0
        }
    } else {
        0
    };
    let od_bonus = if req.is_party_defender && req.overdrive_scaling { 3 } else { 0 };
    let curve_bias = if req.is_party_defender { profile.hit_evade_bias_pct as i64 } else { 0 };
    let floor_eva = if base > 0 { 1.max(base / 2) } else { 0 };
    (base + agi_delta + acc_gap + rng_bonus + od_bonus + curve_bias).clamp(floor_eva, 65)
}

/// Inputs for revive success chance evaluation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReviveHitRequest {
    pub raw_hit_pct: i64,
    pub is_party_target: bool,
    pub modern: bool,
    pub lucky: bool,
    pub scaling_active: bool,
    pub curve: ScalingFormula,
}

/// Unified revive success chance (`75%` retail; `100%` for party in Modern, Lucky, or scaling).
pub fn eval_revive_hit_chance_pct(req: ReviveHitRequest) -> i64 {
    if req.is_party_target && (req.modern || req.lucky || req.scaling_active) { 100 } else { req.raw_hit_pct.clamp(0, 100) }
}

/// Inputs for status/elemental ability hit chance evaluation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StatusHitRequest {
    pub base_hit_pct: i64,
    pub resistance_pct: i64,
    pub atk_int: i64,
    pub def_int: i64,
    pub same_side_helpful: bool,
    pub is_party_caster: bool,
    pub modern: bool,
    pub lucky: bool,
    pub curve: ScalingFormula,
}

/// Unified status and elemental ability hit chance matching runtime combat calibration.
pub fn eval_status_ability_hit_chance_pct(req: StatusHitRequest) -> i64 {
    if req.same_side_helpful {
        return 100;
    }
    if req.resistance_pct <= 0 {
        return 0;
    }
    let profile = req.curve.profile();
    let int_denom = (req.atk_int.max(0) + req.def_int.max(0)) as f64 + STATUS_INT_ANCHOR;
    let int_delta = ((req.atk_int - req.def_int) as f64 / int_denom * STATUS_INT_DELTA_SCALE * profile.stat_leverage_mult).round() as i64;
    let rng_bonus = if req.is_party_caster {
        if req.lucky {
            STATUS_LUCKY_BONUS_PCT
        } else if req.modern {
            STATUS_MODERN_BONUS_PCT
        } else {
            0
        }
    } else {
        0
    };
    let curve_bias = if req.is_party_caster { profile.status_hit_bias_pct as i64 } else { 0 };
    let raw = (req.base_hit_pct + int_delta + rng_bonus + curve_bias).clamp(STATUS_MIN_PCT, STATUS_MAX_PCT);
    if req.is_party_caster && (req.modern || req.lucky) { eval_true_hit_above_half(raw) } else { raw }
}

/// Inputs for buff and debuff step scaling evaluation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StatChangeScaleRequest {
    pub delta: i64,
    pub atk_int: i64,
    pub def_int: i64,
    pub is_enemy_target: bool,
    pub target_tier: EnemyEncounterTier,
    pub scaling_active: bool,
    pub overdrive_scaling: bool,
    pub curve: ScalingFormula,
    pub world_tier: i32,
}

/// Scales buff (`delta > 0`) and debuff (`delta < 0`) steps using `ScaleCurveProfile`.
pub fn eval_stat_change_delta(req: StatChangeScaleRequest) -> i64 {
    if req.delta == 0 {
        return 0;
    }
    if req.is_enemy_target && req.target_tier == EnemyEncounterTier::ScriptedEvent {
        return req.delta;
    }
    let profile = req.curve.profile();
    let coupling = eval_dynamic_difficulty_coupling(req.world_tier, req.curve);
    if req.delta > 0 {
        if !req.scaling_active && req.world_tier <= 0 {
            return req.delta.min(BUFF_STEP_CAP_PCT);
        }
        let max_bonus = profile.buff_max_bonus_pct + coupling.buff_dt_bonus_pct + if req.overdrive_scaling { BUFF_OVERDRIVE_BONUS_PCT } else { 0.0 };
        let atk_i = req.atk_int.max(0) as f64;
        let bonus_pct = max_bonus * atk_i / (atk_i + BUFF_SCALE_INT_HALF_K);
        let scaled = (req.delta as f64 * (1.0 + bonus_pct / 100.0)).round() as i64;
        let hi = BUFF_STEP_CAP_PCT.min(req.delta * 3 / 2);
        return scaled.clamp(req.delta, hi.max(req.delta));
    }
    let cap_neg = if req.target_tier.is_boss() { DEBUFF_CAP_BOSS } else { DEBUFF_CAP_NORMAL };
    let base_factor = if req.target_tier.is_boss() { BOSS_DEBUFF_BASE_FACTOR } else { 1.0 };
    if !req.scaling_active {
        return ((req.delta as f64 * base_factor).round() as i64).clamp(cap_neg, -1);
    }
    let denom = (req.atk_int.max(0) + req.def_int.max(0)) as f64 + DEBUFF_INT_ANCHOR;
    let factor = (base_factor * (1.0 + profile.debuff_ratio_scale * (req.atk_int - req.def_int) as f64 / denom)).max(0.5);
    let scaled = (req.delta as f64 * factor).round() as i64;
    scaled.clamp(cap_neg, -1)
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Evaluates one stat point for `formula` at `party_level` with zero spell/physical double-dipping.
pub fn evaluate_point(params: &ScalingSimParams, formula: ScalingFormula, party_level: u32) -> ScalingPoint {
    let pl = party_level.max(1) as f64;
    let el = params.base_enemy_level.max(1.0);
    let ratio = (effective_growth_level(pl) / effective_growth_level(el)).max(0.5);
    let profile = formula.profile();

    let tier = if params.encounter_tier.is_boss() && params.boss_scaling_mode == BossScalingMode::LevelMatched { EnemyEncounterTier::Normal } else { params.encounter_tier };
    let exps = tier.exponents();

    let is_scripted = params.encounter_tier == EnemyEncounterTier::ScriptedEvent;
    let skip_level_scaling = formula == ScalingFormula::Classic || is_scripted || (params.encounter_tier.is_boss() && params.boss_scaling_mode == BossScalingMode::Native);

    // Unified ScalePowerLaw across all curves.
    let (mut hp_m, mut pwr_m, mut def_m, mut agi_m) = if skip_level_scaling { (1.0, 1.0, 1.0, 1.0) } else { (ratio.powf(exps.hp), ratio.powf(exps.pwr), ratio.powf(exps.def), ratio.powf(exps.agi)) };

    let scaling_active = !is_scripted && (formula != ScalingFormula::Classic || params.dragon_trials_tier != 0);
    if scaling_active {
        let stat_mult = profile.enemy_stat_mult;
        let def_damped = 1.0 + 0.5 * (stat_mult - 1.0);
        hp_m *= stat_mult;
        pwr_m *= stat_mult;
        def_m *= def_damped;
        agi_m *= stat_mult;
    }

    let is_boss_tiered = params.encounter_tier.is_boss() && params.boss_scaling_mode == BossScalingMode::TieredBosses;
    if is_boss_tiered {
        let pressure = formula.boss_pressure_mult();
        hp_m *= pressure;
        pwr_m *= pressure;
    }

    let heroic_active = heroic_boost_active(formula, params.overdrive_boost);
    if heroic_active && !is_scripted {
        hp_m *= OVERDRIVE_BOSS_PRESSURE_MULT;
        pwr_m *= OVERDRIVE_BOSS_PRESSURE_MULT;
    }

    // Pack scaling applies only to Normal random encounters when toggled on.
    let effective_pack = if params.enemy_pack_scaling && params.encounter_tier == EnemyEncounterTier::Normal { params.pack_size.saturating_sub(1).min(MAX_ENEMY_PACK_SCALING) } else { 0 };
    if effective_pack > 0 {
        let extra = effective_pack as f64;
        hp_m *= 1.0 + extra * 0.06;
        pwr_m *= 1.0 + extra * 0.03;
    }

    let dt = dragon_trials_profile(params.dragon_trials_tier, pl, is_boss_tiered);
    if !is_scripted {
        hp_m = (hp_m * dt.hp).max(0.25);
        pwr_m = (pwr_m * dt.pwr).max(0.25);
        def_m = (def_m * dt.def).max(0.25);
        agi_m = (agi_m * dt.agi).max(0.25);
    }

    let reward_mult = if scaling_active { profile.enemy_reward_mult } else { 1.0 };
    let difficulty_pct = eval_encounter_difficulty_pct(effective_pack, params.dragon_trials_tier);

    let enemy_agi = (params.base_agi.max(1.0) * agi_m).round().max(1.0) as i64;
    let party_agi = (10.0 + pl * 1.15).round() as i64;
    let party_int = (12.0 + pl * 1.05).round() as i64;
    let enemy_int = (10.0 + el * 0.90).round() as i64;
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
        curve: formula,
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
        curve: formula,
    });
    let status_hit_pct = eval_status_ability_hit_chance_pct(StatusHitRequest {
        base_hit_pct: 60,
        resistance_pct: 50,
        atk_int: party_int,
        def_int: enemy_int,
        same_side_helpful: false,
        is_party_caster: true,
        modern,
        lucky: false,
        curve: formula,
    });
    let revive_hit_pct = eval_revive_hit_chance_pct(ReviveHitRequest {
        raw_hit_pct: REVIVE_CLASSIC_HIT_PCT,
        is_party_target: true,
        modern,
        lucky: false,
        scaling_active: modern || params.dragon_trials_tier != 0,
        curve: formula,
    });
    let buff_delta = eval_stat_change_delta(StatChangeScaleRequest {
        delta: 10,
        atk_int: party_int,
        def_int: party_int,
        is_enemy_target: false,
        target_tier: EnemyEncounterTier::Normal,
        scaling_active: modern || params.overdrive_boost,
        overdrive_scaling: params.overdrive_boost,
        curve: formula,
        world_tier: params.dragon_trials_tier,
    });
    let debuff_delta = eval_stat_change_delta(StatChangeScaleRequest {
        delta: -12,
        atk_int: party_int,
        def_int: enemy_int,
        is_enemy_target: true,
        target_tier: params.encounter_tier,
        scaling_active: modern || params.overdrive_boost,
        overdrive_scaling: params.overdrive_boost,
        curve: formula,
        world_tier: params.dragon_trials_tier,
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
        reward_mult: round2(reward_mult),
        difficulty_pct,
        hit_pct,
        evade_pct,
        status_hit_pct,
        revive_hit_pct,
        buff_delta,
        debuff_delta,
    }
}

/// Runs all 5 formulas across representative party levels (`1..=99`) for side-by-side comparison.
pub fn simulate_curves(params: &ScalingSimParams) -> ScalingSimReport {
    let levels = [1u32, 5, 10, 15, 20, 25, 30, 40, 50, 60, 70, 80, 90, 99];
    let clamped_tier = params.dragon_trials_tier.clamp(DRAGON_TRIALS_MIN, DRAGON_TRIALS_MAX);
    let mut normalized = params.clone();
    normalized.dragon_trials_tier = clamped_tier;
    let curves = ScalingFormula::ALL
        .into_iter()
        .map(|f| FormulaCurve { id: f.id(), label: f.label(), profile: f.profile(), points: levels.into_iter().map(|lv| evaluate_point(&normalized, f, lv)).collect() })
        .collect();
    ScalingSimReport { active_formula: params.formula.id(), dragon_trials_tier: clamped_tier, encounter_tier: params.encounter_tier, curves }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_curve_profiles_match_exact_constants() {
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.player_growth_pct), [100, 100, 105, 100, 112]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.enemy_stat_mult), [1.00, 1.00, 1.00, 1.03, 1.05]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.boss_pressure_mult), [1.00, 1.00, 1.00, 1.04, 1.06]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.enemy_reward_mult), [1.00, 1.00, 1.04, 1.08, 1.12]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.item_effect_mult), [1.00, 1.05, 1.10, 1.08, 1.20]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.weapon_effect_mult), [1.00, 1.10, 1.15, 1.12, 1.25]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.buff_max_bonus_pct), [20.0, 40.0, 45.0, 50.0, 55.0]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.debuff_ratio_scale), [0.20, 0.35, 0.40, 0.48, 0.45]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.hit_evade_bias_pct), [0, 0, 2, -2, 4]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.status_hit_bias_pct), [0, 0, 3, 4, 6]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.stat_leverage_mult), [0.90, 1.00, 1.08, 1.25, 1.12]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.regen_mult), [1.00, 1.05, 1.08, 1.00, 1.18]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.percent_hp_bonus_pct), [0, 5, 8, 6, 12]);

        assert!(heroic_boost_active(ScalingFormula::Balanced, true));
        assert!(!heroic_boost_active(ScalingFormula::Overdrive, true));
        assert!(!heroic_boost_active(ScalingFormula::Balanced, false));
        assert_eq!(AREA_SCALING_DEFAULT, 0);
        assert_eq!(AREA_SCALING_OFFSET_DEFAULT, 0);
        assert_eq!(BossScalingMode::default(), BossScalingMode::Native);
        assert_eq!(eval_encounter_difficulty_pct(0, 16), 100);
        assert_eq!(eval_encounter_difficulty_pct(4, 16), 124);
        assert_eq!(eval_encounter_difficulty_pct(ENEMY_PACK_ADAPTIVE, 8), 112);
    }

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

        assert_eq!(scale_player_level_up_gain(10, ScalingFormula::Classic, false), 10);
        assert_eq!(scale_player_level_up_gain(100, ScalingFormula::Overdrive, false), 112);
        assert_eq!(scale_player_level_up_gain(100, ScalingFormula::Overdrive, true), 118);
        assert_eq!(scale_player_level_up_gain_with_tier(100, ScalingFormula::Balanced, false, 16), 104);

        let dt16 = eval_dynamic_difficulty_coupling(16, ScalingFormula::Balanced);
        assert_eq!(dt16.growth_bonus_pct, 4);
        assert!((dt16.heal_item_mult - 1.24).abs() < 1e-9);
        assert!((dt16.buff_dt_bonus_pct - 12.0).abs() < 1e-9);
        assert!((dt16.regen_dt_mult - 1.20).abs() < 1e-9);

        let dt16_cls = eval_dynamic_difficulty_coupling(16, ScalingFormula::Classic);
        assert!((dt16_cls.heal_item_mult - (1.0 + 0.24 * 0.85)).abs() < 1e-9);
        assert!((dt16_cls.buff_dt_bonus_pct - 12.0 * 0.85).abs() < 1e-9);
    }

    #[test]
    fn dragon_trials_revive_status_buff_and_hit_evade_match_spec() {
        let pos = dragon_trials_profile(8, 50.0, false);
        assert!((pos.hp - 1.10_f64.powi(8)).abs() < 1e-9);
        assert!((pos.pwr - 1.032_f64.powi(8)).abs() < 1e-9);
        assert!((pos.def - 1.016_f64.powi(8)).abs() < 1e-9);
        assert!((pos.agi - 1.015_f64.powi(8)).abs() < 1e-9);

        let boss = dragon_trials_profile(10, 50.0, true);
        assert!((boss.hp - 1.10_f64.powi(10) * 1.12).abs() < 1e-9);
        assert!((boss.pwr - 1.032_f64.powi(10) * 1.06).abs() < 1e-9);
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

        let rev_cls = eval_revive_hit_chance_pct(ReviveHitRequest {
            raw_hit_pct: REVIVE_CLASSIC_HIT_PCT,
            is_party_target: true,
            modern: false,
            lucky: false,
            scaling_active: false,
            curve: ScalingFormula::Classic,
        });
        let rev_mod = eval_revive_hit_chance_pct(ReviveHitRequest {
            raw_hit_pct: REVIVE_CLASSIC_HIT_PCT,
            is_party_target: true,
            modern: true,
            lucky: false,
            scaling_active: false,
            curve: ScalingFormula::Balanced,
        });
        assert_eq!(rev_cls, 75);
        assert_eq!(rev_mod, 100);

        let status = eval_status_ability_hit_chance_pct(StatusHitRequest {
            base_hit_pct: 60,
            resistance_pct: 50,
            atk_int: 80,
            def_int: 30,
            same_side_helpful: false,
            is_party_caster: true,
            modern: true,
            lucky: false,
            curve: ScalingFormula::Tactical,
        });
        assert!((STATUS_MIN_PCT..=100).contains(&status));
        assert_eq!(
            eval_status_ability_hit_chance_pct(StatusHitRequest {
                base_hit_pct: 60,
                resistance_pct: 0,
                atk_int: 80,
                def_int: 30,
                same_side_helpful: false,
                is_party_caster: true,
                modern: true,
                lucky: false,
                curve: ScalingFormula::Balanced,
            }),
            0
        );

        let buff = eval_stat_change_delta(StatChangeScaleRequest {
            delta: 10,
            atk_int: 180,
            def_int: 50,
            is_enemy_target: false,
            target_tier: EnemyEncounterTier::Normal,
            scaling_active: true,
            overdrive_scaling: true,
            curve: ScalingFormula::Overdrive,
            world_tier: 8,
        });
        assert!((10..=15).contains(&buff));

        let debuff_boss = eval_stat_change_delta(StatChangeScaleRequest {
            delta: -20,
            atk_int: 200,
            def_int: 20,
            is_enemy_target: true,
            target_tier: EnemyEncounterTier::MajorBoss,
            scaling_active: true,
            overdrive_scaling: false,
            curve: ScalingFormula::Tactical,
            world_tier: 0,
        });
        assert!((DEBUFF_CAP_BOSS..=-1).contains(&debuff_boss));
        let debuff_normal = eval_stat_change_delta(StatChangeScaleRequest {
            delta: -20,
            atk_int: 200,
            def_int: 20,
            is_enemy_target: true,
            target_tier: EnemyEncounterTier::Normal,
            scaling_active: true,
            overdrive_scaling: false,
            curve: ScalingFormula::Tactical,
            world_tier: 0,
        });
        assert!(debuff_normal < debuff_boss, "boss base factor 0.70 keeps boss debuffs gentler than normal");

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
            curve: ScalingFormula::Tactical,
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
            curve: ScalingFormula::Overdrive,
        });
        assert!((8..=65).contains(&evade));
    }

    #[test]
    fn multi_formula_curves_respect_def_lt_pwr_pack_and_scripted_rules() {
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
        assert_eq!(bal_50.revive_hit_pct, 100);
        assert_eq!(cls_50.revive_hit_pct, 75);
        assert!((10..=15).contains(&ov_50.buff_delta));
        assert!((DEBUFF_CAP_NORMAL..=-1).contains(&bal_50.debuff_delta));

        // Pack scaling must not affect boss tiers.
        let mut boss_no_pack = params.clone();
        boss_no_pack.encounter_tier = EnemyEncounterTier::MajorBoss;
        boss_no_pack.enemy_pack_scaling = false;
        let mut boss_with_pack = boss_no_pack.clone();
        boss_with_pack.enemy_pack_scaling = true;
        assert_eq!(evaluate_point(&boss_no_pack, ScalingFormula::Balanced, 40), evaluate_point(&boss_with_pack, ScalingFormula::Balanced, 40));

        // ScriptedEvent encounters never mutate stats.
        let mut scripted = params.clone();
        scripted.encounter_tier = EnemyEncounterTier::ScriptedEvent;
        scripted.overdrive_boost = true;
        scripted.dragon_trials_tier = 12;
        let sc_pt = evaluate_point(&scripted, ScalingFormula::Overdrive, 60);
        assert_eq!(sc_pt.hp, 200);
        assert_eq!(sc_pt.pwr, 30);
        assert_eq!(sc_pt.def, 20);

        // Overdrive heroic boost applies +3% only to HP and PWR on non-Overdrive curves, never DEF or AGI.
        let mut od_params = params.clone();
        od_params.overdrive_boost = true;
        let od_pt = evaluate_point(&od_params, ScalingFormula::Balanced, 40);
        let base_pt = evaluate_point(&params, ScalingFormula::Balanced, 40);
        assert!(od_pt.hp > base_pt.hp);
        assert!(od_pt.pwr > base_pt.pwr);
        assert_eq!(od_pt.def, base_pt.def);
        assert_eq!(od_pt.agi, base_pt.agi);

        // Non-stacking: toggling heroic boost on Overdrive curve does not double-stack HP/PWR.
        let ov_off = evaluate_point(&params, ScalingFormula::Overdrive, 40);
        let ov_on = evaluate_point(&od_params, ScalingFormula::Overdrive, 40);
        assert_eq!(ov_off.hp, ov_on.hp);
        assert_eq!(ov_off.pwr, ov_on.pwr);
    }
}
