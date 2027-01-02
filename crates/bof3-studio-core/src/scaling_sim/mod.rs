// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Orthogonal enemy-scaling, combat-calibration, and Dragon Trials simulation engine.

mod combat_math;
mod director;
mod simulate;
#[cfg(test)]
mod tests;

pub use combat_math::{
    EvadeChanceRequest, HitChanceRequest, ReviveHitRequest, StatChangeScaleRequest, StatusHitRequest, eval_physical_evade_chance_pct, eval_physical_hit_chance_pct, eval_revive_hit_chance_pct,
    eval_stat_change_delta, eval_status_ability_hit_chance_pct, eval_true_hit_2rn, eval_true_hit_above_half,
};
pub use director::{BattleSample, DragonTrialDirectorState, Phase, step_dragon_trial_director};
pub use simulate::{FormulaCurve, ScalingPoint, SimParams, SimReport, evaluate_point, simulate_curves};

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

/// Signed 16-bit safe enemy HP and AP scaling caps matching the runtime combat engine.
pub const ENEMY_HP_CAP: u32 = 32767;
pub const ENEMY_AP_CAP: u32 = 32767;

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

pub const DIRECTOR_COOLDOWN_BATTLES: i32 = 2;
pub const DIRECTOR_GRUELING_STREAK: i32 = 2;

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
    // Extended all-domain levers (Classic strictly neutral).
    pub enemy_hp_mult: f64,
    pub enemy_def_mult: f64,
    pub turn_speed_cap_pct: f64,
    pub reprisal_bias_pct: i32,
    pub spell_crit_dmg_pct: i64,
    pub mechanics_rate_mult: f64,
    pub ap_cost_mult: f64,
    pub dragon_ap_mult: f64,
    pub formation_synergy_pct: i32,
    pub weakness_mult: f64,
    pub resistance_pen_pct: i32,
    pub status_resist_shift_pct: i32,
}

pub const SCALE_CURVE_PROFILES: [ScaleCurveProfile; 9] = [
    // 0: Classic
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
        enemy_hp_mult: 1.00,
        enemy_def_mult: 1.00,
        turn_speed_cap_pct: 20.0,
        reprisal_bias_pct: 0,
        spell_crit_dmg_pct: 150,
        mechanics_rate_mult: 1.00,
        ap_cost_mult: 1.00,
        dragon_ap_mult: 1.00,
        formation_synergy_pct: 0,
        weakness_mult: 1.00,
        resistance_pen_pct: 0,
        status_resist_shift_pct: 0,
    },
    // 1: Balanced
    ScaleCurveProfile {
        player_growth_pct: 104,
        enemy_stat_mult: 1.00,
        boss_pressure_mult: 1.00,
        enemy_reward_mult: 1.00,
        item_effect_mult: 1.04,
        weapon_effect_mult: 1.06,
        buff_max_bonus_pct: 40.0,
        debuff_ratio_scale: 0.35,
        hit_evade_bias_pct: 0,
        status_hit_bias_pct: 0,
        stat_leverage_mult: 1.00,
        regen_mult: 1.06,
        percent_hp_bonus_pct: 6,
        enemy_hp_mult: 1.00,
        enemy_def_mult: 1.00,
        turn_speed_cap_pct: 20.0,
        reprisal_bias_pct: 2,
        spell_crit_dmg_pct: 150,
        mechanics_rate_mult: 1.04,
        ap_cost_mult: 1.00,
        dragon_ap_mult: 1.00,
        formation_synergy_pct: 6,
        weakness_mult: 1.10,
        resistance_pen_pct: 8,
        status_resist_shift_pct: 0,
    },
    // 2: Dynamic
    ScaleCurveProfile {
        player_growth_pct: 106,
        enemy_stat_mult: 1.00,
        boss_pressure_mult: 1.00,
        enemy_reward_mult: 1.04,
        item_effect_mult: 1.08,
        weapon_effect_mult: 1.10,
        buff_max_bonus_pct: 45.0,
        debuff_ratio_scale: 0.40,
        hit_evade_bias_pct: 2,
        status_hit_bias_pct: 3,
        stat_leverage_mult: 1.08,
        regen_mult: 1.08,
        percent_hp_bonus_pct: 8,
        enemy_hp_mult: 1.00,
        enemy_def_mult: 1.00,
        turn_speed_cap_pct: 24.0,
        reprisal_bias_pct: 4,
        spell_crit_dmg_pct: 155,
        mechanics_rate_mult: 1.06,
        ap_cost_mult: 0.96,
        dragon_ap_mult: 0.96,
        formation_synergy_pct: 8,
        weakness_mult: 1.10,
        resistance_pen_pct: 8,
        status_resist_shift_pct: 2,
    },
    // 3: Tactical
    ScaleCurveProfile {
        player_growth_pct: 102,
        enemy_stat_mult: 1.03,
        boss_pressure_mult: 1.04,
        enemy_reward_mult: 1.08,
        item_effect_mult: 1.10,
        weapon_effect_mult: 1.14,
        buff_max_bonus_pct: 50.0,
        debuff_ratio_scale: 0.48,
        hit_evade_bias_pct: -2,
        status_hit_bias_pct: 4,
        stat_leverage_mult: 1.25,
        regen_mult: 1.02,
        percent_hp_bonus_pct: 7,
        enemy_hp_mult: 1.02,
        enemy_def_mult: 1.02,
        turn_speed_cap_pct: 22.0,
        reprisal_bias_pct: 6,
        spell_crit_dmg_pct: 160,
        mechanics_rate_mult: 1.02,
        ap_cost_mult: 1.05,
        dragon_ap_mult: 1.05,
        formation_synergy_pct: 12,
        weakness_mult: 1.18,
        resistance_pen_pct: 8,
        status_resist_shift_pct: -4,
    },
    // 4: Overdrive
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
        enemy_hp_mult: 1.05,
        enemy_def_mult: 1.00,
        turn_speed_cap_pct: 30.0,
        reprisal_bias_pct: 10,
        spell_crit_dmg_pct: 165,
        mechanics_rate_mult: 1.10,
        ap_cost_mult: 0.88,
        dragon_ap_mult: 0.88,
        formation_synergy_pct: 10,
        weakness_mult: 1.14,
        resistance_pen_pct: 14,
        status_resist_shift_pct: 4,
    },
    // 5: GlassCannon
    ScaleCurveProfile {
        player_growth_pct: 106,
        enemy_stat_mult: 1.06,
        boss_pressure_mult: 1.08,
        enemy_reward_mult: 1.15,
        item_effect_mult: 1.12,
        weapon_effect_mult: 1.22,
        buff_max_bonus_pct: 48.0,
        debuff_ratio_scale: 0.48,
        hit_evade_bias_pct: 2,
        status_hit_bias_pct: 4,
        stat_leverage_mult: 1.20,
        regen_mult: 0.92,
        percent_hp_bonus_pct: 10,
        enemy_hp_mult: 0.95,
        enemy_def_mult: 0.95,
        turn_speed_cap_pct: 28.0,
        reprisal_bias_pct: 14,
        spell_crit_dmg_pct: 170,
        mechanics_rate_mult: 1.06,
        ap_cost_mult: 0.95,
        dragon_ap_mult: 0.95,
        formation_synergy_pct: 12,
        weakness_mult: 1.24,
        resistance_pen_pct: 12,
        status_resist_shift_pct: -2,
    },
    // 6: ArcaneSurge
    ScaleCurveProfile {
        player_growth_pct: 105,
        enemy_stat_mult: 1.00,
        boss_pressure_mult: 1.02,
        enemy_reward_mult: 1.06,
        item_effect_mult: 1.15,
        weapon_effect_mult: 1.05,
        buff_max_bonus_pct: 52.0,
        debuff_ratio_scale: 0.46,
        hit_evade_bias_pct: 0,
        status_hit_bias_pct: 8,
        stat_leverage_mult: 1.15,
        regen_mult: 1.12,
        percent_hp_bonus_pct: 8,
        enemy_hp_mult: 1.02,
        enemy_def_mult: 1.02,
        turn_speed_cap_pct: 24.0,
        reprisal_bias_pct: 0,
        spell_crit_dmg_pct: 175,
        mechanics_rate_mult: 1.05,
        ap_cost_mult: 0.85,
        dragon_ap_mult: 0.90,
        formation_synergy_pct: 10,
        weakness_mult: 1.18,
        resistance_pen_pct: 12,
        status_resist_shift_pct: 2,
    },
    // 7: IronVanguard
    ScaleCurveProfile {
        player_growth_pct: 104,
        enemy_stat_mult: 1.00,
        boss_pressure_mult: 1.01,
        enemy_reward_mult: 1.10,
        item_effect_mult: 1.20,
        weapon_effect_mult: 1.12,
        buff_max_bonus_pct: 48.0,
        debuff_ratio_scale: 0.42,
        hit_evade_bias_pct: 2,
        status_hit_bias_pct: 2,
        stat_leverage_mult: 1.05,
        regen_mult: 1.22,
        percent_hp_bonus_pct: 8,
        enemy_hp_mult: 1.05,
        enemy_def_mult: 1.04,
        turn_speed_cap_pct: 18.0,
        reprisal_bias_pct: 8,
        spell_crit_dmg_pct: 145,
        mechanics_rate_mult: 1.06,
        ap_cost_mult: 0.94,
        dragon_ap_mult: 0.92,
        formation_synergy_pct: 14,
        weakness_mult: 1.10,
        resistance_pen_pct: 6,
        status_resist_shift_pct: 6,
    },
    // 8: ChaosTrial
    ScaleCurveProfile {
        player_growth_pct: 108,
        enemy_stat_mult: 1.05,
        boss_pressure_mult: 1.06,
        enemy_reward_mult: 1.18,
        item_effect_mult: 1.18,
        weapon_effect_mult: 1.22,
        buff_max_bonus_pct: 55.0,
        debuff_ratio_scale: 0.50,
        hit_evade_bias_pct: -3,
        status_hit_bias_pct: 6,
        stat_leverage_mult: 1.28,
        regen_mult: 1.10,
        percent_hp_bonus_pct: 12,
        enemy_hp_mult: 1.08,
        enemy_def_mult: 1.04,
        turn_speed_cap_pct: 32.0,
        reprisal_bias_pct: 20,
        spell_crit_dmg_pct: 180,
        mechanics_rate_mult: 1.15,
        ap_cost_mult: 0.92,
        dragon_ap_mult: 0.90,
        formation_synergy_pct: 16,
        weakness_mult: 1.26,
        resistance_pen_pct: 16,
        status_resist_shift_pct: -5,
    },
];

/// Selectable enemy scaling formula presets (`0..=8`).
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScalingFormula {
    Classic = 0,
    #[default]
    Balanced = 1,
    Dynamic = 2,
    Tactical = 3,
    Overdrive = 4,
    GlassCannon = 5,
    ArcaneSurge = 6,
    IronVanguard = 7,
    ChaosTrial = 8,
}

impl ScalingFormula {
    pub const ALL: [Self; 9] = [Self::Classic, Self::Balanced, Self::Dynamic, Self::Tactical, Self::Overdrive, Self::GlassCannon, Self::ArcaneSurge, Self::IronVanguard, Self::ChaosTrial];

    pub const fn index(self) -> usize {
        self as usize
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
            Self::GlassCannon => "Glass Cannon",
            Self::ArcaneSurge => "Arcane Surge",
            Self::IronVanguard => "Iron Vanguard",
            Self::ChaosTrial => "Chaos Trial",
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Balanced => "balanced",
            Self::Dynamic => "dynamic",
            Self::Tactical => "tactical",
            Self::Overdrive => "overdrive",
            Self::GlassCannon => "glass_cannon",
            Self::ArcaneSurge => "arcane_surge",
            Self::IronVanguard => "iron_vanguard",
            Self::ChaosTrial => "chaos_trial",
        }
    }

    pub const fn boss_pressure_mult(self) -> f64 {
        self.profile().boss_pressure_mult
    }
}

/// Mutually exclusive top-level difficulty scaling axis.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DifficultyScalingMode {
    #[default]
    Off = 0,
    DragonTrial = 1,
    EnemyLevel = 2,
}

/// Adaptive Dragon Trial Director pacing mode.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DragonTrialDirectorMode {
    #[default]
    Off = 0,
    Gentle = 1,
    Standard = 2,
    Aggressive = 3,
}

impl DragonTrialDirectorMode {
    pub const fn stomp_streak_threshold(self) -> i32 {
        match self {
            Self::Off => i32::MAX,
            Self::Gentle => 4,
            Self::Standard => 3,
            Self::Aggressive => 2,
        }
    }
}

/// Curated RNG backend mode used by scaling presets.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RngPresetMode {
    Original = 0,
    #[default]
    Modern = 1,
    Lucky = 2,
    RawModern = 3,
}

/// Six curated gameplay scaling presets built around Dragon Trial as the primary difficulty axis.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScalingPreset {
    Classic = 0,
    #[default]
    Modern = 1,
    ChallengePlus = 2,
    Tactical = 3,
    Hardcore = 4,
    Overdrive = 5,
}

/// Complete settings bundle for one `ScalingPreset`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct ScalingPresetSpec {
    pub preset: ScalingPreset,
    pub label: &'static str,
    pub formula: ScalingFormula,
    pub overdrive_scaling: bool,
    pub difficulty_mode: DifficultyScalingMode,
    pub world_tier: i32,
    pub director_mode: DragonTrialDirectorMode,
    pub stat_scaling_pct: i32,
    pub regen_pct: i32,
    pub spell_crit_pct: i32,
    pub max_level: u32,
    pub boss_scaling_mode: BossScalingMode,
    pub enemy_pack_scaling: u32,
    pub ap_cost_pct: i32,
    pub dragon_ap_pct: i32,
    pub rng_mode: RngPresetMode,
}

impl ScalingPreset {
    pub const ALL: [Self; 6] = [Self::Classic, Self::Modern, Self::ChallengePlus, Self::Tactical, Self::Hardcore, Self::Overdrive];

    pub const fn spec(self) -> ScalingPresetSpec {
        match self {
            Self::Classic => ScalingPresetSpec {
                preset: self,
                label: "Classic",
                formula: ScalingFormula::Classic,
                overdrive_scaling: false,
                difficulty_mode: DifficultyScalingMode::Off,
                world_tier: 0,
                director_mode: DragonTrialDirectorMode::Off,
                stat_scaling_pct: 0,
                regen_pct: 0,
                spell_crit_pct: 0,
                max_level: 99,
                boss_scaling_mode: BossScalingMode::Native,
                enemy_pack_scaling: 0,
                ap_cost_pct: 100,
                dragon_ap_pct: 100,
                rng_mode: RngPresetMode::Original,
            },
            Self::Modern => ScalingPresetSpec {
                preset: self,
                label: "Modern",
                formula: ScalingFormula::Balanced,
                overdrive_scaling: false,
                difficulty_mode: DifficultyScalingMode::Off,
                world_tier: 0,
                director_mode: DragonTrialDirectorMode::Off,
                stat_scaling_pct: 125,
                regen_pct: 125,
                spell_crit_pct: 10,
                max_level: 255,
                boss_scaling_mode: BossScalingMode::Native,
                enemy_pack_scaling: 0,
                ap_cost_pct: 100,
                dragon_ap_pct: 100,
                rng_mode: RngPresetMode::Modern,
            },
            Self::ChallengePlus => ScalingPresetSpec {
                preset: self,
                label: "Challenge++",
                formula: ScalingFormula::Dynamic,
                overdrive_scaling: false,
                difficulty_mode: DifficultyScalingMode::DragonTrial,
                world_tier: 4,
                director_mode: DragonTrialDirectorMode::Standard,
                stat_scaling_pct: 125,
                regen_pct: 100,
                spell_crit_pct: 10,
                max_level: 255,
                boss_scaling_mode: BossScalingMode::TieredBosses,
                enemy_pack_scaling: 1,
                ap_cost_pct: 100,
                dragon_ap_pct: 100,
                rng_mode: RngPresetMode::Modern,
            },
            Self::Tactical => ScalingPresetSpec {
                preset: self,
                label: "Tactical",
                formula: ScalingFormula::Tactical,
                overdrive_scaling: false,
                difficulty_mode: DifficultyScalingMode::DragonTrial,
                world_tier: 3,
                director_mode: DragonTrialDirectorMode::Gentle,
                stat_scaling_pct: 150,
                regen_pct: 75,
                spell_crit_pct: 10,
                max_level: 255,
                boss_scaling_mode: BossScalingMode::TieredBosses,
                enemy_pack_scaling: 2,
                ap_cost_pct: 100,
                dragon_ap_pct: 100,
                rng_mode: RngPresetMode::RawModern,
            },
            Self::Hardcore => ScalingPresetSpec {
                preset: self,
                label: "Hardcore",
                formula: ScalingFormula::Tactical,
                overdrive_scaling: false,
                difficulty_mode: DifficultyScalingMode::DragonTrial,
                world_tier: 6,
                director_mode: DragonTrialDirectorMode::Aggressive,
                stat_scaling_pct: 100,
                regen_pct: 50,
                spell_crit_pct: 5,
                max_level: 255,
                boss_scaling_mode: BossScalingMode::TieredBosses,
                enemy_pack_scaling: ENEMY_PACK_ADAPTIVE,
                ap_cost_pct: 125,
                dragon_ap_pct: 125,
                rng_mode: RngPresetMode::RawModern,
            },
            Self::Overdrive => ScalingPresetSpec {
                preset: self,
                label: "Overdrive",
                formula: ScalingFormula::Overdrive,
                overdrive_scaling: false,
                difficulty_mode: DifficultyScalingMode::DragonTrial,
                world_tier: 5,
                director_mode: DragonTrialDirectorMode::Standard,
                stat_scaling_pct: 175,
                regen_pct: 150,
                spell_crit_pct: 15,
                max_level: 255,
                boss_scaling_mode: BossScalingMode::TieredBosses,
                enemy_pack_scaling: 3,
                ap_cost_pct: 100,
                dragon_ap_pct: 100,
                rng_mode: RngPresetMode::Lucky,
            },
        }
    }
}

/// All 6 retail party battle formations.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Formation {
    #[default]
    Normal = 0,
    Attack = 1,
    Defense = 2,
    Chain = 3,
    Magic = 4,
    Refuge = 5,
}

impl Formation {
    pub const ALL: [Self; 6] = [Self::Normal, Self::Attack, Self::Defense, Self::Chain, Self::Magic, Self::Refuge];
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FormationBonusKind {
    Offense = 0,
    Defense = 1,
    Magic = 2,
    Heal = 3,
    Regen = 4,
}

/// Returns signed percentage delta contributed by formation synergy for one slot.
pub fn eval_formation_bonus_delta(formation: Formation, slot: i32, kind: FormationBonusKind, syn: i32) -> i32 {
    struct Rule {
        formation: Formation,
        required_slot: i32,
        kind: FormationBonusKind,
        use_half: bool,
        negative: bool,
    }
    const ANY_SLOT: i32 = -1;
    const REFUGE_REGEN_SLOT: i32 = 2;
    const RULES: [Rule; 6] = [
        Rule { formation: Formation::Attack, required_slot: 0, kind: FormationBonusKind::Offense, use_half: false, negative: false },
        Rule { formation: Formation::Defense, required_slot: ANY_SLOT, kind: FormationBonusKind::Defense, use_half: true, negative: true },
        Rule { formation: Formation::Chain, required_slot: ANY_SLOT, kind: FormationBonusKind::Offense, use_half: true, negative: false },
        Rule { formation: Formation::Magic, required_slot: ANY_SLOT, kind: FormationBonusKind::Magic, use_half: false, negative: false },
        Rule { formation: Formation::Refuge, required_slot: REFUGE_REGEN_SLOT, kind: FormationBonusKind::Heal, use_half: false, negative: false },
        Rule { formation: Formation::Refuge, required_slot: REFUGE_REGEN_SLOT, kind: FormationBonusKind::Regen, use_half: false, negative: false },
    ];
    let half = (syn / 2).max(1);
    for rule in RULES {
        if rule.formation != formation || rule.kind != kind {
            continue;
        }
        if rule.required_slot != ANY_SLOT && rule.required_slot != slot {
            continue;
        }
        let mag = if rule.use_half { half } else { syn };
        return if rule.negative { -mag.min(50) } else { mag };
    }
    0
}

/// Returns formation percentage multiplier (`100` when neutral).
pub fn eval_formation_curve_bonus_pct(formation: Formation, slot: i32, is_party: bool, kind: FormationBonusKind, formula: ScalingFormula) -> i64 {
    if !is_party || formula == ScalingFormula::Classic || formation == Formation::Normal {
        return 100;
    }
    let syn = formula.profile().formation_synergy_pct;
    if syn > 0 { (100 + eval_formation_bonus_delta(formation, slot, kind, syn)) as i64 } else { 100 }
}

/// Target faction and encounter classification for resistance rate scaling.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResistanceTarget {
    Party,
    Enemy,
    Boss,
}

/// Shifts elemental/status resistance rates while protecting immunities and boss death bit.
pub fn scale_element_resistance_rate(rate: i64, element_mask: u16, target: ResistanceTarget, formula: ScalingFormula) -> i64 {
    const ELEM_DEATH_BIT: u16 = 1u16 << 8;
    if formula == ScalingFormula::Classic || rate <= 0 || rate >= 100 || (target == ResistanceTarget::Boss && (element_mask & ELEM_DEATH_BIT) != 0) {
        return rate;
    }
    let shift = formula.profile().status_resist_shift_pct as i64;
    if shift == 0 {
        return rate;
    }
    let delta = if target == ResistanceTarget::Party { -shift } else { shift };
    (rate + delta).clamp(1, 100)
}

/// Context flags for elemental property scaling.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ElementalScaleFlags {
    pub party_attacker: bool,
    pub undead_target: bool,
    pub dragon_action: bool,
}

/// Evaluates elemental weakness, resistance penetration, undead, and dragon synergy scaling.
pub fn eval_elemental_property_scale_pct(element_dmg_mod: i64, flags: ElementalScaleFlags, formula: ScalingFormula) -> i64 {
    const WEAK_BONUS_CAP_PCT: i64 = 160;
    const UNDEAD_HOLY_BONUS_PCT: i64 = 8;
    const DRAGON_SYNERGY_PCT: i64 = 6;
    if !flags.party_attacker || formula == ScalingFormula::Classic || element_dmg_mod <= 0 {
        return 100;
    }
    let profile = formula.profile();
    let mut mult_pct = 100i64;
    if element_dmg_mod > 100 && profile.weakness_mult > 1.0 {
        mult_pct = (100.0 * profile.weakness_mult).round().clamp(100.0, WEAK_BONUS_CAP_PCT as f64) as i64;
    } else if element_dmg_mod < 100 && profile.resistance_pen_pct > 0 {
        mult_pct += profile.resistance_pen_pct as i64;
    }
    if flags.undead_target && profile.weakness_mult > 1.0 {
        mult_pct += UNDEAD_HOLY_BONUS_PCT;
    }
    if flags.dragon_action && profile.formation_synergy_pct > 0 {
        mult_pct += DRAGON_SYNERGY_PCT;
    }
    mult_pct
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
