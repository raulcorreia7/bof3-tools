// SPDX-License-Identifier: LicenseRef-MITNC-1.0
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
    let mut st = DragonTrialDirectorState { phase: Phase::Disabled, baseline_tier: 2, active_tier: 2, ..DragonTrialDirectorState::default() };
    let stomp = BattleSample { turns: 2, avg_party_hp_pct: 90, ko_count: 0, ..BattleSample::default() };
    let grueling = BattleSample { turns: 12, avg_party_hp_pct: 20, ko_count: 2, ..BattleSample::default() };
    let wipe = BattleSample { party_wiped: true, ..BattleSample::default() };
    let scripted = BattleSample { turns: 1, avg_party_hp_pct: 100, is_scripted: true, ..BattleSample::default() };

    // Off keeps active_tier locked at baseline.
    step_dragon_trial_director(&mut st, DragonTrialDirectorMode::Off, stomp);
    assert_eq!(st.phase, Phase::Disabled);
    assert_eq!(st.active_tier, 2);

    // Aggressive escalates after 2 clean stomps, then enters 2-battle cooldown.
    step_dragon_trial_director(&mut st, DragonTrialDirectorMode::Aggressive, stomp);
    assert_eq!(st.active_tier, 2);
    assert_eq!(st.stomp_streak, 1);
    step_dragon_trial_director(&mut st, DragonTrialDirectorMode::Aggressive, scripted);
    assert_eq!(st.stomp_streak, 1);
    step_dragon_trial_director(&mut st, DragonTrialDirectorMode::Aggressive, stomp);
    assert_eq!(st.active_tier, 3);
    assert_eq!(st.phase, Phase::Escalating);
    assert_eq!(st.cooldown_battles, 2);

    // Cooldown ignores wipe until it expires.
    step_dragon_trial_director(&mut st, DragonTrialDirectorMode::Aggressive, wipe);
    assert_eq!(st.active_tier, 3);
    assert_eq!(st.phase, Phase::Cooldown);
    step_dragon_trial_director(&mut st, DragonTrialDirectorMode::Aggressive, wipe);
    assert_eq!(st.active_tier, 3);
    assert_eq!(st.phase, Phase::Steady);

    // Immediate relief on wipe once off cooldown.
    step_dragon_trial_director(&mut st, DragonTrialDirectorMode::Standard, wipe);
    assert_eq!(st.active_tier, 2);
    assert_eq!(st.phase, Phase::Relief);

    // 2 consecutive grueling wins trigger relief on Gentle.
    st.cooldown_battles = 0;
    step_dragon_trial_director(&mut st, DragonTrialDirectorMode::Gentle, grueling);
    assert_eq!(st.active_tier, 2);
    step_dragon_trial_director(&mut st, DragonTrialDirectorMode::Gentle, grueling);
    assert_eq!(st.active_tier, 1);
    assert_eq!(st.phase, Phase::Relief);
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
    assert_eq!(scale_element_resistance_rate(0, 0, ResistanceTarget::Party, ScalingFormula::ChaosTrial), 0);
    assert_eq!(scale_element_resistance_rate(100, 0, ResistanceTarget::Enemy, ScalingFormula::ChaosTrial), 100);
    assert_eq!(scale_element_resistance_rate(50, 1u16 << 8, ResistanceTarget::Boss, ScalingFormula::ChaosTrial), 50);
    assert_eq!(scale_element_resistance_rate(50, 0, ResistanceTarget::Party, ScalingFormula::Tactical), 54);
    assert_eq!(scale_element_resistance_rate(50, 0, ResistanceTarget::Enemy, ScalingFormula::Tactical), 46);

    assert_eq!(eval_elemental_property_scale_pct(150, ElementalScaleFlags { party_attacker: true, undead_target: false, dragon_action: false }, ScalingFormula::Classic), 100);
    assert_eq!(eval_elemental_property_scale_pct(150, ElementalScaleFlags { party_attacker: true, undead_target: true, dragon_action: true }, ScalingFormula::ChaosTrial), 126 + 8 + 6);
    assert_eq!(eval_elemental_property_scale_pct(50, ElementalScaleFlags { party_attacker: true, undead_target: false, dragon_action: false }, ScalingFormula::ArcaneSurge), 112);
}

#[test]
fn nine_curve_report_and_scripted_invariance() {
    let params = SimParams {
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
        ..SimParams::default()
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
    let extreme = SimParams {
        formula: ScalingFormula::ChaosTrial,
        boss_scaling_mode: BossScalingMode::TieredBosses,
        encounter_tier: EnemyEncounterTier::SuperBoss,
        base_enemy_level: 10.0,
        base_hp: 25000.0,
        dragon_trials_tier: DRAGON_TRIALS_MAX,
        overdrive_boost: true,
        ..SimParams::default()
    };
    let point = evaluate_point(&extreme, ScalingFormula::ChaosTrial, 99);
    assert_eq!(point.hp, ENEMY_HP_CAP);
}
