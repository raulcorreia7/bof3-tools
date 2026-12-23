//! Interactive multi-formula enemy scaling curve simulator.
//!
//! Mirrors the 9 runtime scaling formulas (`Classic`, `Balanced`, `Dynamic`, `Tactical`,
//! `Overdrive`, `GlassCannon`, `ArcaneSurge`, `IronVanguard`, `ChaosTrial`), mutually exclusive
//! `DifficultyScalingMode` (`Off`, `DragonTrial`, `EnemyLevel`), optional `DragonTrialDirector`
//! state machine, 6 curated `ScalingPreset`s, all 6 retail formations, elemental resistance and
//! property helpers, and unified hit/evasion/status/revive/buff preview metrics.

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

/// Lifecycle phase of the Dragon Trial Director state machine.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DirectorPhase {
    #[default]
    Disabled,
    Calibrating,
    Steady,
    Escalating,
    Relief,
    Cooldown,
}

/// Post-battle telemetry fed into `step_dragon_trial_director`.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct DirectorBattleSample {
    pub turns: i32,
    pub avg_party_hp_pct: i32,
    pub ko_count: i32,
    pub party_wiped: bool,
    pub escaped_struggle: bool,
    pub is_boss: bool,
    pub is_scripted: bool,
}

/// Persistent Dragon Trial Director state.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct DragonTrialDirectorState {
    pub phase: DirectorPhase,
    pub baseline_tier: i32,
    pub active_tier: i32,
    pub stomp_streak: i32,
    pub struggle_streak: i32,
    pub cooldown_battles: i32,
}

/// Advances the Dragon Trial Director after one completed battle.
pub fn step_dragon_trial_director(state: &mut DragonTrialDirectorState, mode: DragonTrialDirectorMode, sample: DirectorBattleSample) {
    if mode == DragonTrialDirectorMode::Off {
        state.active_tier = state.baseline_tier.clamp(DRAGON_TRIALS_MIN, DRAGON_TRIALS_MAX);
        state.stomp_streak = 0;
        state.struggle_streak = 0;
        state.cooldown_battles = 0;
        state.phase = DirectorPhase::Disabled;
        return;
    }
    if sample.is_scripted {
        return;
    }
    if state.phase == DirectorPhase::Disabled {
        state.phase = DirectorPhase::Calibrating;
    }
    if state.cooldown_battles > 0 {
        state.cooldown_battles -= 1;
        state.phase = if state.cooldown_battles > 0 { DirectorPhase::Cooldown } else { DirectorPhase::Steady };
        return;
    }

    let immediate_relief = sample.party_wiped || sample.escaped_struggle;
    let grueling_win = sample.ko_count >= 2 || sample.avg_party_hp_pct < 25 || sample.turns >= 10;
    let clean_stomp = sample.turns <= 3 && sample.avg_party_hp_pct >= 75 && sample.ko_count == 0 && !sample.party_wiped;

    if immediate_relief {
        state.active_tier = (state.active_tier - 1).clamp(DRAGON_TRIALS_MIN, DRAGON_TRIALS_MAX);
        state.stomp_streak = 0;
        state.struggle_streak = 0;
        state.cooldown_battles = DIRECTOR_COOLDOWN_BATTLES;
        state.phase = DirectorPhase::Relief;
        return;
    }

    if grueling_win {
        state.struggle_streak += 1;
        state.stomp_streak = 0;
        if state.struggle_streak >= DIRECTOR_GRUELING_STREAK {
            state.active_tier = (state.active_tier - 1).clamp(DRAGON_TRIALS_MIN, DRAGON_TRIALS_MAX);
            state.struggle_streak = 0;
            state.cooldown_battles = DIRECTOR_COOLDOWN_BATTLES;
            state.phase = DirectorPhase::Relief;
        } else {
            state.phase = DirectorPhase::Calibrating;
        }
        return;
    }

    if clean_stomp {
        state.stomp_streak += 1;
        state.struggle_streak = 0;
        if state.stomp_streak >= mode.stomp_streak_threshold() {
            state.active_tier = (state.active_tier + 1).clamp(DRAGON_TRIALS_MIN, DRAGON_TRIALS_MAX);
            state.stomp_streak = 0;
            state.cooldown_battles = DIRECTOR_COOLDOWN_BATTLES;
            state.phase = DirectorPhase::Escalating;
        } else {
            state.phase = DirectorPhase::Calibrating;
        }
        return;
    }

    state.stomp_streak = 0;
    state.struggle_streak = 0;
    state.phase = DirectorPhase::Steady;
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

/// Shifts elemental/status resistance rates while protecting immunities and boss death bit.
pub fn scale_element_resistance_rate(rate: i64, element_mask: u16, is_party_target: bool, is_boss_target: bool, formula: ScalingFormula) -> i64 {
    const ELEM_DEATH_BIT: u16 = 1u16 << 8;
    if formula == ScalingFormula::Classic || rate <= 0 || rate >= 100 || (is_boss_target && (element_mask & ELEM_DEATH_BIT) != 0) {
        return rate;
    }
    let shift = formula.profile().status_resist_shift_pct as i64;
    if shift == 0 {
        return rate;
    }
    let delta = if is_party_target { -shift } else { shift };
    (rate + delta).clamp(1, 100)
}

/// Evaluates elemental weakness, resistance penetration, undead, and dragon synergy scaling.
pub fn eval_elemental_property_scale_pct(element_dmg_mod: i64, is_party_attacker: bool, is_undead_target: bool, is_dragon_action: bool, formula: ScalingFormula) -> i64 {
    const WEAK_BONUS_CAP_PCT: i64 = 160;
    const UNDEAD_HOLY_BONUS_PCT: i64 = 8;
    const DRAGON_SYNERGY_PCT: i64 = 6;
    if !is_party_attacker || formula == ScalingFormula::Classic || element_dmg_mod <= 0 {
        return 100;
    }
    let profile = formula.profile();
    let mut mult_pct = 100i64;
    if element_dmg_mod > 100 && profile.weakness_mult > 1.0 {
        mult_pct = (100.0 * profile.weakness_mult).round().clamp(100.0, WEAK_BONUS_CAP_PCT as f64) as i64;
    } else if element_dmg_mod < 100 && profile.resistance_pen_pct > 0 {
        mult_pct += profile.resistance_pen_pct as i64;
    }
    if is_undead_target && profile.weakness_mult > 1.0 {
        mult_pct += UNDEAD_HOLY_BONUS_PCT;
    }
    if is_dragon_action && profile.formation_synergy_pct > 0 {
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

    let (mut hp_m, mut pwr_m, mut def_m, mut agi_m) = if skip_level_scaling { (1.0, 1.0, 1.0, 1.0) } else { (ratio.powf(exps.hp), ratio.powf(exps.pwr), ratio.powf(exps.def), ratio.powf(exps.agi)) };

    let scaling_active = !is_scripted && (formula != ScalingFormula::Classic || params.dragon_trials_tier != 0);
    if scaling_active {
        let stat_mult = profile.enemy_stat_mult;
        let def_damped = 1.0 + 0.5 * (stat_mult - 1.0);
        hp_m *= stat_mult * profile.enemy_hp_mult;
        pwr_m *= stat_mult;
        def_m *= def_damped * profile.enemy_def_mult;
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
        hp: (params.base_hp.max(1.0) * hp_m).round().clamp(1.0, ENEMY_HP_CAP as f64) as u32,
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

/// Runs all 9 formulas across representative party levels (`1..=99`) for side-by-side comparison.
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
    fn nine_curve_profiles_match_exact_constants() {
        assert_eq!(ScalingFormula::ALL.len(), 9);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.player_growth_pct), [100, 104, 106, 102, 112, 106, 105, 104, 108]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.enemy_stat_mult), [1.00, 1.00, 1.00, 1.03, 1.05, 1.06, 1.00, 1.00, 1.05]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.boss_pressure_mult), [1.00, 1.00, 1.00, 1.04, 1.06, 1.08, 1.02, 1.01, 1.06]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.enemy_hp_mult), [1.00, 1.00, 1.00, 1.02, 1.05, 0.95, 1.02, 1.05, 1.08]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.enemy_def_mult), [1.00, 1.00, 1.00, 1.02, 1.00, 0.95, 1.02, 1.04, 1.04]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.turn_speed_cap_pct), [20.0, 20.0, 24.0, 22.0, 30.0, 28.0, 24.0, 18.0, 32.0]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.reprisal_bias_pct), [0, 2, 4, 6, 10, 14, 0, 8, 20]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.spell_crit_dmg_pct), [150, 150, 155, 160, 165, 170, 175, 145, 180]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.mechanics_rate_mult), [1.00, 1.04, 1.06, 1.02, 1.10, 1.06, 1.05, 1.06, 1.15]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.ap_cost_mult), [1.00, 1.00, 0.96, 1.05, 0.88, 0.95, 0.85, 0.94, 0.92]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.dragon_ap_mult), [1.00, 1.00, 0.96, 1.05, 0.88, 0.95, 0.90, 0.92, 0.90]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.formation_synergy_pct), [0, 6, 8, 12, 10, 12, 10, 14, 16]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.weakness_mult), [1.00, 1.10, 1.10, 1.18, 1.14, 1.24, 1.18, 1.10, 1.26]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.resistance_pen_pct), [0, 8, 8, 8, 14, 12, 12, 6, 16]);
        assert_eq!(SCALE_CURVE_PROFILES.map(|p| p.status_resist_shift_pct), [0, 0, 2, -4, 4, -2, 2, 6, -5]);

        assert!(heroic_boost_active(ScalingFormula::Balanced, true));
        assert!(!heroic_boost_active(ScalingFormula::Overdrive, true));
        assert_eq!(DifficultyScalingMode::default(), DifficultyScalingMode::Off);
        assert_eq!(eval_encounter_difficulty_pct(ENEMY_PACK_ADAPTIVE, 8), 112);
    }

    #[test]
    fn director_state_machine_thresholds_cooldown_and_relief() {
        let mut st = DragonTrialDirectorState { phase: DirectorPhase::Disabled, baseline_tier: 2, active_tier: 2, ..DragonTrialDirectorState::default() };
        let stomp = DirectorBattleSample { turns: 2, avg_party_hp_pct: 90, ko_count: 0, ..DirectorBattleSample::default() };
        let grueling = DirectorBattleSample { turns: 12, avg_party_hp_pct: 20, ko_count: 2, ..DirectorBattleSample::default() };
        let wipe = DirectorBattleSample { party_wiped: true, ..DirectorBattleSample::default() };
        let scripted = DirectorBattleSample { turns: 1, avg_party_hp_pct: 100, is_scripted: true, ..DirectorBattleSample::default() };

        // Off keeps active_tier locked at baseline.
        step_dragon_trial_director(&mut st, DragonTrialDirectorMode::Off, stomp);
        assert_eq!(st.phase, DirectorPhase::Disabled);
        assert_eq!(st.active_tier, 2);

        // Aggressive escalates after 2 clean stomps, then enters 2-battle cooldown.
        step_dragon_trial_director(&mut st, DragonTrialDirectorMode::Aggressive, stomp);
        assert_eq!(st.active_tier, 2);
        assert_eq!(st.stomp_streak, 1);
        step_dragon_trial_director(&mut st, DragonTrialDirectorMode::Aggressive, scripted);
        assert_eq!(st.stomp_streak, 1);
        step_dragon_trial_director(&mut st, DragonTrialDirectorMode::Aggressive, stomp);
        assert_eq!(st.active_tier, 3);
        assert_eq!(st.phase, DirectorPhase::Escalating);
        assert_eq!(st.cooldown_battles, 2);

        // Cooldown ignores wipe until it expires.
        step_dragon_trial_director(&mut st, DragonTrialDirectorMode::Aggressive, wipe);
        assert_eq!(st.active_tier, 3);
        assert_eq!(st.phase, DirectorPhase::Cooldown);
        step_dragon_trial_director(&mut st, DragonTrialDirectorMode::Aggressive, wipe);
        assert_eq!(st.active_tier, 3);
        assert_eq!(st.phase, DirectorPhase::Steady);

        // Immediate relief on wipe once off cooldown.
        step_dragon_trial_director(&mut st, DragonTrialDirectorMode::Standard, wipe);
        assert_eq!(st.active_tier, 2);
        assert_eq!(st.phase, DirectorPhase::Relief);

        // 2 consecutive grueling wins trigger relief on Gentle.
        st.cooldown_battles = 0;
        step_dragon_trial_director(&mut st, DragonTrialDirectorMode::Gentle, grueling);
        assert_eq!(st.active_tier, 2);
        step_dragon_trial_director(&mut st, DragonTrialDirectorMode::Gentle, grueling);
        assert_eq!(st.active_tier, 1);
        assert_eq!(st.phase, DirectorPhase::Relief);
    }

    #[test]
    fn six_scaling_presets_match_wave2_spec() {
        assert_eq!(ScalingPreset::ALL.len(), 6);
        let cls = ScalingPreset::Classic.spec();
        assert_eq!((cls.world_tier, cls.max_level, cls.rng_mode), (0, 99, RngPresetMode::Original));
        let mod_p = ScalingPreset::Modern.spec();
        assert_eq!((mod_p.formula, mod_p.difficulty_mode, mod_p.world_tier), (ScalingFormula::Balanced, DifficultyScalingMode::Off, 0));
        let cp = ScalingPreset::ChallengePlus.spec();
        assert_eq!((cp.formula, cp.world_tier, cp.director_mode), (ScalingFormula::Dynamic, 4, DragonTrialDirectorMode::Standard));
        let tac = ScalingPreset::Tactical.spec();
        assert_eq!((tac.formula, tac.world_tier, tac.director_mode), (ScalingFormula::Tactical, 3, DragonTrialDirectorMode::Gentle));
        let hc = ScalingPreset::Hardcore.spec();
        assert_eq!((hc.world_tier, hc.director_mode, hc.enemy_pack_scaling, hc.ap_cost_pct), (6, DragonTrialDirectorMode::Aggressive, ENEMY_PACK_ADAPTIVE, 125));
        let ov = ScalingPreset::Overdrive.spec();
        assert_eq!((ov.formula, ov.overdrive_scaling, ov.world_tier, ov.rng_mode), (ScalingFormula::Overdrive, false, 5, RngPresetMode::Lucky));
    }

    #[test]
    fn formations_resistances_and_elemental_properties_match_spec() {
        assert_eq!(Formation::ALL.len(), 6);
        assert_eq!(eval_formation_curve_bonus_pct(Formation::Attack, 0, true, FormationBonusKind::Offense, ScalingFormula::Tactical), 112);
        assert_eq!(eval_formation_curve_bonus_pct(Formation::Attack, 1, true, FormationBonusKind::Offense, ScalingFormula::Tactical), 100);
        assert_eq!(eval_formation_curve_bonus_pct(Formation::Defense, 1, true, FormationBonusKind::Defense, ScalingFormula::Tactical), 94);
        assert_eq!(eval_formation_curve_bonus_pct(Formation::Chain, 2, true, FormationBonusKind::Offense, ScalingFormula::Tactical), 106);
        assert_eq!(eval_formation_curve_bonus_pct(Formation::Magic, 0, true, FormationBonusKind::Magic, ScalingFormula::ArcaneSurge), 110);
        assert_eq!(eval_formation_curve_bonus_pct(Formation::Refuge, 2, true, FormationBonusKind::Heal, ScalingFormula::IronVanguard), 114);
        assert_eq!(eval_formation_curve_bonus_pct(Formation::Refuge, 2, true, FormationBonusKind::Regen, ScalingFormula::IronVanguard), 114);
        assert_eq!(eval_formation_curve_bonus_pct(Formation::Attack, 0, true, FormationBonusKind::Offense, ScalingFormula::Classic), 100);

        // Immunity, boss death bit, and Classic remain untouched.
        assert_eq!(scale_element_resistance_rate(0, 0, true, false, ScalingFormula::ChaosTrial), 0);
        assert_eq!(scale_element_resistance_rate(100, 0, false, false, ScalingFormula::ChaosTrial), 100);
        assert_eq!(scale_element_resistance_rate(50, 1u16 << 8, false, true, ScalingFormula::ChaosTrial), 50);
        assert_eq!(scale_element_resistance_rate(50, 0, true, false, ScalingFormula::Tactical), 54);
        assert_eq!(scale_element_resistance_rate(50, 0, false, false, ScalingFormula::Tactical), 46);

        assert_eq!(eval_elemental_property_scale_pct(150, true, false, false, ScalingFormula::Classic), 100);
        assert_eq!(eval_elemental_property_scale_pct(150, true, true, true, ScalingFormula::ChaosTrial), 126 + 8 + 6);
        assert_eq!(eval_elemental_property_scale_pct(50, true, false, false, ScalingFormula::ArcaneSurge), 112);
    }

    #[test]
    fn nine_curve_report_and_scripted_invariance() {
        let params = ScalingSimParams {
            formula: ScalingFormula::Balanced,
            boss_scaling_mode: BossScalingMode::TieredBosses,
            encounter_tier: EnemyEncounterTier::Normal,
            base_enemy_level: 10.0,
            base_hp: 200.0,
            base_pwr: 30.0,
            base_def: 20.0,
            base_agi: 14.0,
            pack_size: 4,
            enemy_pack_scaling: true,
            ..ScalingSimParams::default()
        };
        let rep = simulate_curves(&params);
        assert_eq!(rep.curves.len(), 9);

        let glass = evaluate_point(&params, ScalingFormula::GlassCannon, 50);
        let iron = evaluate_point(&params, ScalingFormula::IronVanguard, 50);
        assert!(iron.hp > glass.hp);
        assert!(iron.def > glass.def);

        let mut scripted = params;
        scripted.encounter_tier = EnemyEncounterTier::ScriptedEvent;
        scripted.dragon_trials_tier = 12;
        scripted.overdrive_boost = true;
        let sc = evaluate_point(&scripted, ScalingFormula::ChaosTrial, 60);
        assert_eq!((sc.hp, sc.pwr, sc.def), (200, 30, 20));
    }

    #[test]
    fn enemy_hp_and_ap_caps_stay_within_s16() {
        assert_eq!(ENEMY_HP_CAP, 32767);
        assert_eq!(ENEMY_AP_CAP, 32767);
        let extreme = ScalingSimParams {
            formula: ScalingFormula::ChaosTrial,
            boss_scaling_mode: BossScalingMode::TieredBosses,
            encounter_tier: EnemyEncounterTier::SuperBoss,
            base_enemy_level: 10.0,
            base_hp: 25000.0,
            dragon_trials_tier: DRAGON_TRIALS_MAX,
            overdrive_boost: true,
            ..ScalingSimParams::default()
        };
        let point = evaluate_point(&extreme, ScalingFormula::ChaosTrial, 99);
        assert_eq!(point.hp, ENEMY_HP_CAP);
    }
}
