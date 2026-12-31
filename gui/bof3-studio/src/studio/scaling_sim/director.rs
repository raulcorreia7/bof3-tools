//! Adaptive Dragon Trial Director state machine.

use serde::{Deserialize, Serialize};

use super::{DIRECTOR_COOLDOWN_BATTLES, DIRECTOR_GRUELING_STREAK, DRAGON_TRIALS_MAX, DRAGON_TRIALS_MIN, DragonTrialDirectorMode};

/// Phase reported by the Dragon Trial Director.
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

fn reset_director_disabled(state: &mut DragonTrialDirectorState) {
    state.active_tier = state.baseline_tier.clamp(DRAGON_TRIALS_MIN, DRAGON_TRIALS_MAX);
    state.stomp_streak = 0;
    state.struggle_streak = 0;
    state.cooldown_battles = 0;
    state.phase = DirectorPhase::Disabled;
}

fn apply_tier_shift(state: &mut DragonTrialDirectorState, delta: i32, phase: DirectorPhase) {
    state.active_tier = (state.active_tier + delta).clamp(DRAGON_TRIALS_MIN, DRAGON_TRIALS_MAX);
    state.stomp_streak = 0;
    state.struggle_streak = 0;
    state.cooldown_battles = DIRECTOR_COOLDOWN_BATTLES;
    state.phase = phase;
}

fn classify_battle_outcome(sample: DirectorBattleSample) -> (bool, bool, bool) {
    let immediate_relief = sample.party_wiped || sample.escaped_struggle;
    let grueling_win = sample.ko_count >= 2 || sample.avg_party_hp_pct < 25 || sample.turns >= 10;
    let clean_stomp = sample.turns <= 3 && sample.avg_party_hp_pct >= 75 && sample.ko_count == 0 && !sample.party_wiped;
    (immediate_relief, grueling_win, clean_stomp)
}

fn advance_outcome(state: &mut DragonTrialDirectorState, mode: DragonTrialDirectorMode, sample: DirectorBattleSample) {
    let (immediate_relief, grueling_win, clean_stomp) = classify_battle_outcome(sample);
    if immediate_relief {
        apply_tier_shift(state, -1, DirectorPhase::Relief);
    } else if grueling_win {
        state.struggle_streak += 1;
        state.stomp_streak = 0;
        if state.struggle_streak >= DIRECTOR_GRUELING_STREAK {
            apply_tier_shift(state, -1, DirectorPhase::Relief);
        } else {
            state.phase = DirectorPhase::Calibrating;
        }
    } else if clean_stomp {
        state.stomp_streak += 1;
        state.struggle_streak = 0;
        if state.stomp_streak >= mode.stomp_streak_threshold() {
            apply_tier_shift(state, 1, DirectorPhase::Escalating);
        } else {
            state.phase = DirectorPhase::Calibrating;
        }
    } else {
        state.stomp_streak = 0;
        state.struggle_streak = 0;
        state.phase = DirectorPhase::Steady;
    }
}

/// Advances the Dragon Trial Director after one completed battle.
pub fn step_dragon_trial_director(state: &mut DragonTrialDirectorState, mode: DragonTrialDirectorMode, sample: DirectorBattleSample) {
    if mode == DragonTrialDirectorMode::Off {
        reset_director_disabled(state);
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
    advance_outcome(state, mode, sample);
}
