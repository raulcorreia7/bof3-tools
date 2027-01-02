//! Curve point simulation parameters and decomposed stat/combat projection stages.

use serde::{Deserialize, Serialize};

use super::combat_math::{
    EvadeChanceRequest, HitChanceRequest, ReviveHitRequest, StatChangeScaleRequest, StatusHitRequest, eval_physical_evade_chance_pct, eval_physical_hit_chance_pct, eval_revive_hit_chance_pct,
    eval_stat_change_delta, eval_status_ability_hit_chance_pct,
};
use super::{
    BossScalingMode, DRAGON_TRIALS_MAX, DRAGON_TRIALS_MIN, ENEMY_HP_CAP, EnemyEncounterTier, MAX_ENEMY_PACK_SCALING, OVERDRIVE_BOSS_PRESSURE_MULT, REVIVE_CLASSIC_HIT_PCT, ScaleCurveProfile,
    ScalingFormula, dragon_trials_profile, effective_growth_level, eval_encounter_difficulty_pct, heroic_boost_active,
};

/// Input parameters for the interactive enemy-scaling simulator.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ScalingSimParams {
    #[serde(default)]
    pub formula: ScalingFormula,
    #[serde(default)]
    pub dragon_trials_tier: i32,
    #[serde(default)]
    pub overdrive_boost: bool,
    #[serde(default)]
    pub encounter_tier: EnemyEncounterTier,
    #[serde(default)]
    pub boss_scaling_mode: BossScalingMode,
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
    #[serde(default)]
    pub enemy_pack_scaling: bool,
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
    240.0
}
fn default_base_pwr() -> f64 {
    38.0
}
fn default_base_def() -> f64 {
    24.0
}
fn default_base_agi() -> f64 {
    20.0
}
fn default_pack_size() -> u32 {
    3
}
fn default_party_accuracy() -> i64 {
    95
}
fn default_party_evasion() -> i64 {
    12
}

impl Default for ScalingSimParams {
    fn default() -> Self {
        Self {
            formula: ScalingFormula::Balanced,
            dragon_trials_tier: 0,
            overdrive_boost: false,
            encounter_tier: EnemyEncounterTier::Normal,
            boss_scaling_mode: BossScalingMode::TieredBosses,
            base_enemy_level: default_enemy_level(),
            base_hp: default_base_hp(),
            base_pwr: default_base_pwr(),
            base_def: default_base_def(),
            base_agi: default_base_agi(),
            enemy_pack_scaling: false,
            pack_size: default_pack_size(),
            party_accuracy: default_party_accuracy(),
            party_evasion: default_party_evasion(),
        }
    }
}

/// One sampled party-level point on a scaling curve.
#[derive(Clone, Debug, Deserialize, Serialize)]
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

/// Complete curve series for a single formula.
#[derive(Clone, Debug, Serialize)]
pub struct FormulaCurve {
    pub id: &'static str,
    pub label: &'static str,
    pub profile: ScaleCurveProfile,
    pub points: Vec<ScalingPoint>,
}

/// Full simulator report comparing all 9 curves across party levels `1..=99`.
#[derive(Clone, Debug, Serialize)]
pub struct ScalingSimReport {
    pub active_formula: &'static str,
    pub dragon_trials_tier: i32,
    pub encounter_tier: EnemyEncounterTier,
    pub curves: Vec<FormulaCurve>,
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

struct StatMultipliers {
    hp: f64,
    pwr: f64,
    def: f64,
    agi: f64,
    reward: f64,
    difficulty_pct: i32,
}

impl StatMultipliers {
    fn base_level_mults(params: &ScalingSimParams, formula: ScalingFormula, pl: f64) -> (f64, f64, f64, f64) {
        let is_scripted = params.encounter_tier == EnemyEncounterTier::ScriptedEvent;
        let skip_level = formula == ScalingFormula::Classic || is_scripted || (params.encounter_tier.is_boss() && params.boss_scaling_mode == BossScalingMode::Native);
        if skip_level {
            return (1.0, 1.0, 1.0, 1.0);
        }
        let el = params.base_enemy_level.max(1.0);
        let ratio = (effective_growth_level(pl) / effective_growth_level(el)).max(0.5);
        let tier = if params.encounter_tier.is_boss() && params.boss_scaling_mode == BossScalingMode::LevelMatched { EnemyEncounterTier::Normal } else { params.encounter_tier };
        let exps = tier.exponents();
        (ratio.powf(exps.hp), ratio.powf(exps.pwr), ratio.powf(exps.def), ratio.powf(exps.agi))
    }

    fn apply_pressure_and_pack(params: &ScalingSimParams, formula: ScalingFormula, hp: &mut f64, pwr: &mut f64) -> u32 {
        let is_scripted = params.encounter_tier == EnemyEncounterTier::ScriptedEvent;
        if params.encounter_tier.is_boss() && params.boss_scaling_mode == BossScalingMode::TieredBosses {
            let pressure = formula.boss_pressure_mult();
            *hp *= pressure;
            *pwr *= pressure;
        }
        if heroic_boost_active(formula, params.overdrive_boost) && !is_scripted {
            *hp *= OVERDRIVE_BOSS_PRESSURE_MULT;
            *pwr *= OVERDRIVE_BOSS_PRESSURE_MULT;
        }
        let effective_pack = if params.enemy_pack_scaling && params.encounter_tier == EnemyEncounterTier::Normal { params.pack_size.saturating_sub(1).min(MAX_ENEMY_PACK_SCALING) } else { 0 };
        if effective_pack > 0 {
            let extra = effective_pack as f64;
            *hp *= 1.0 + extra * 0.06;
            *pwr *= 1.0 + extra * 0.03;
        }
        effective_pack
    }

    fn compute(params: &ScalingSimParams, formula: ScalingFormula, party_level: u32) -> Self {
        let pl = party_level.max(1) as f64;
        let profile = formula.profile();
        let is_scripted = params.encounter_tier == EnemyEncounterTier::ScriptedEvent;
        let (mut hp, mut pwr, mut def, mut agi) = Self::base_level_mults(params, formula, pl);

        let scaling_active = !is_scripted && (formula != ScalingFormula::Classic || params.dragon_trials_tier != 0);
        if scaling_active {
            let sm = profile.enemy_stat_mult;
            hp *= sm * profile.enemy_hp_mult;
            pwr *= sm;
            def *= (1.0 + 0.5 * (sm - 1.0)) * profile.enemy_def_mult;
            agi *= sm;
        }

        let effective_pack = Self::apply_pressure_and_pack(params, formula, &mut hp, &mut pwr);
        let is_boss_tiered = params.encounter_tier.is_boss() && params.boss_scaling_mode == BossScalingMode::TieredBosses;
        let dt = dragon_trials_profile(params.dragon_trials_tier, pl, is_boss_tiered);
        if !is_scripted {
            hp = (hp * dt.hp).max(0.25);
            pwr = (pwr * dt.pwr).max(0.25);
            def = (def * dt.def).max(0.25);
            agi = (agi * dt.agi).max(0.25);
        }

        Self { hp, pwr, def, agi, reward: if scaling_active { profile.enemy_reward_mult } else { 1.0 }, difficulty_pct: eval_encounter_difficulty_pct(effective_pack, params.dragon_trials_tier) }
    }
}

struct CombatProjection {
    hit_pct: i64,
    evade_pct: i64,
    status_hit_pct: i64,
    revive_hit_pct: i64,
    buff_delta: i64,
    debuff_delta: i64,
}

impl CombatProjection {
    fn compute(params: &ScalingSimParams, formula: ScalingFormula, party_level: u32, enemy_agi: i64) -> Self {
        let pl = party_level.max(1) as f64;
        let el = params.base_enemy_level.max(1.0);
        let party_agi = (10.0 + pl * 1.15).round() as i64;
        let party_int = (12.0 + pl * 1.05).round() as i64;
        let enemy_int = (10.0 + el * 0.90).round() as i64;
        let modern = formula != ScalingFormula::Classic;
        let scaling_on = modern || params.overdrive_boost;

        Self {
            hit_pct: eval_physical_hit_chance_pct(HitChanceRequest {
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
            }),
            evade_pct: eval_physical_evade_chance_pct(EvadeChanceRequest {
                raw_evasion: params.party_evasion,
                atk_agi: enemy_agi,
                def_agi: party_agi,
                atk_accuracy: 92,
                is_party_defender: true,
                modern,
                lucky: false,
                overdrive_scaling: params.overdrive_boost,
                curve: formula,
            }),
            status_hit_pct: eval_status_ability_hit_chance_pct(StatusHitRequest {
                base_hit_pct: 60,
                resistance_pct: 50,
                atk_int: party_int,
                def_int: enemy_int,
                same_side_helpful: false,
                is_party_caster: true,
                modern,
                lucky: false,
                curve: formula,
            }),
            revive_hit_pct: eval_revive_hit_chance_pct(ReviveHitRequest {
                raw_hit_pct: REVIVE_CLASSIC_HIT_PCT,
                is_party_target: true,
                modern,
                lucky: false,
                scaling_active: modern || params.dragon_trials_tier != 0,
                curve: formula,
            }),
            buff_delta: eval_stat_change_delta(StatChangeScaleRequest {
                delta: 10,
                atk_int: party_int,
                def_int: party_int,
                is_enemy_target: false,
                target_tier: EnemyEncounterTier::Normal,
                scaling_active: scaling_on,
                overdrive_scaling: params.overdrive_boost,
                curve: formula,
                world_tier: params.dragon_trials_tier,
            }),
            debuff_delta: eval_stat_change_delta(StatChangeScaleRequest {
                delta: -12,
                atk_int: party_int,
                def_int: enemy_int,
                is_enemy_target: true,
                target_tier: params.encounter_tier,
                scaling_active: scaling_on,
                overdrive_scaling: params.overdrive_boost,
                curve: formula,
                world_tier: params.dragon_trials_tier,
            }),
        }
    }
}

/// Evaluates one stat point for `formula` at `party_level` with zero spell/physical double-dipping.
pub fn evaluate_point(params: &ScalingSimParams, formula: ScalingFormula, party_level: u32) -> ScalingPoint {
    let mults = StatMultipliers::compute(params, formula, party_level);
    let enemy_agi = (params.base_agi.max(1.0) * mults.agi).round().max(1.0) as i64;
    let combat = CombatProjection::compute(params, formula, party_level, enemy_agi);

    ScalingPoint {
        party_level,
        hp: (params.base_hp.max(1.0) * mults.hp).round().clamp(1.0, ENEMY_HP_CAP as f64) as u32,
        pwr: (params.base_pwr.max(1.0) * mults.pwr).round().max(1.0) as u32,
        def: (params.base_def.max(1.0) * mults.def).round().max(1.0) as u32,
        agi: enemy_agi as u32,
        hp_mult: round2(mults.hp),
        pwr_mult: round2(mults.pwr),
        def_mult: round2(mults.def),
        agi_mult: round2(mults.agi),
        reward_mult: round2(mults.reward),
        difficulty_pct: mults.difficulty_pct,
        hit_pct: combat.hit_pct,
        evade_pct: combat.evade_pct,
        status_hit_pct: combat.status_hit_pct,
        revive_hit_pct: combat.revive_hit_pct,
        buff_delta: combat.buff_delta,
        debuff_delta: combat.debuff_delta,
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
