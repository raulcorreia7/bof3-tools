// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Combat hit, evade, revive, status, and buff/debuff calibration evaluators.

use super::{
    BOSS_DEBUFF_BASE_FACTOR, BUFF_OVERDRIVE_BONUS_PCT, BUFF_SCALE_INT_HALF_K, BUFF_STEP_CAP_PCT, DEBUFF_CAP_BOSS, DEBUFF_CAP_NORMAL, DEBUFF_INT_ANCHOR, EVADE_LUCKY_BONUS_PCT, EVADE_MODERN_BONUS_PCT,
    EnemyEncounterTier, HIT_LUCKY_BONUS_PCT, HIT_MODERN_BONUS_PCT, STATUS_INT_ANCHOR, STATUS_INT_DELTA_SCALE, STATUS_LUCKY_BONUS_PCT, STATUS_MAX_PCT, STATUS_MIN_PCT, STATUS_MODERN_BONUS_PCT,
    ScalingFormula, eval_dynamic_difficulty_coupling,
};

/// 2RN True Hit probability mapping.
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

enum RngTier {
    Enemy,
    Classic,
    Modern,
    Lucky,
}

impl RngTier {
    fn from_flags(is_party: bool, modern: bool, lucky: bool) -> Self {
        if !is_party {
            Self::Enemy
        } else if lucky {
            Self::Lucky
        } else if modern {
            Self::Modern
        } else {
            Self::Classic
        }
    }

    fn bonus(self, modern_bonus: i64, lucky_bonus: i64) -> i64 {
        match self {
            Self::Enemy | Self::Classic => 0,
            Self::Modern => modern_bonus,
            Self::Lucky => lucky_bonus,
        }
    }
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
    let rng_bonus = RngTier::from_flags(req.is_party_attacker, req.modern, req.lucky).bonus(HIT_MODERN_BONUS_PCT, HIT_LUCKY_BONUS_PCT);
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
    let rng_bonus = RngTier::from_flags(req.is_party_defender, req.modern, req.lucky).bonus(EVADE_MODERN_BONUS_PCT, EVADE_LUCKY_BONUS_PCT);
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
    let rng_bonus = RngTier::from_flags(req.is_party_caster, req.modern, req.lucky).bonus(STATUS_MODERN_BONUS_PCT, STATUS_LUCKY_BONUS_PCT);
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

fn eval_buff_delta(req: StatChangeScaleRequest) -> i64 {
    if !req.scaling_active && req.world_tier <= 0 {
        return req.delta.min(BUFF_STEP_CAP_PCT);
    }
    let profile = req.curve.profile();
    let coupling = eval_dynamic_difficulty_coupling(req.world_tier, req.curve);
    let max_bonus = profile.buff_max_bonus_pct + coupling.buff_dt_bonus_pct + if req.overdrive_scaling { BUFF_OVERDRIVE_BONUS_PCT } else { 0.0 };
    let atk_i = req.atk_int.max(0) as f64;
    let bonus_pct = max_bonus * atk_i / (atk_i + BUFF_SCALE_INT_HALF_K);
    let scaled = (req.delta as f64 * (1.0 + bonus_pct / 100.0)).round() as i64;
    let hi = BUFF_STEP_CAP_PCT.min(req.delta * 3 / 2);
    scaled.clamp(req.delta, hi.max(req.delta))
}

fn eval_debuff_delta(req: StatChangeScaleRequest) -> i64 {
    let cap_neg = if req.target_tier.is_boss() { DEBUFF_CAP_BOSS } else { DEBUFF_CAP_NORMAL };
    let base_factor = if req.target_tier.is_boss() { BOSS_DEBUFF_BASE_FACTOR } else { 1.0 };
    if !req.scaling_active {
        return ((req.delta as f64 * base_factor).round() as i64).clamp(cap_neg, -1);
    }
    let profile = req.curve.profile();
    let denom = (req.atk_int.max(0) + req.def_int.max(0)) as f64 + DEBUFF_INT_ANCHOR;
    let factor = (base_factor * (1.0 + profile.debuff_ratio_scale * (req.atk_int - req.def_int) as f64 / denom)).max(0.5);
    ((req.delta as f64 * factor).round() as i64).clamp(cap_neg, -1)
}

/// Scales buff (`delta > 0`) and debuff (`delta < 0`) steps using `ScaleCurveProfile`.
pub fn eval_stat_change_delta(req: StatChangeScaleRequest) -> i64 {
    if req.delta == 0 {
        return 0;
    }
    if req.is_enemy_target && req.target_tier == EnemyEncounterTier::ScriptedEvent {
        return req.delta;
    }
    if req.delta > 0 { eval_buff_delta(req) } else { eval_debuff_delta(req) }
}
