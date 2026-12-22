//! Animation playback clock, transport controls, step list, and player readout.

use std::time::{Duration, Instant};

use bof3_formats::sprite::{Animation, Playback, Player, TICK_MICROS, duration_ms, ticks_of};
use gpui::{Context, Div, div, prelude::*, px};

use super::sheet::{export_sheet, import_sheet};
use super::{Colours, EXECUTABLE, State};
use crate::app::Editor;
use crate::view::Entry;
use crate::widgets::{GAP, GAP_SMALL, button, checkbox, mono, separator, slider, strong, tab, tip};

const ZOOM_MIN: u32 = 1;
const ZOOM_MAX: u32 = 8;
/// The most ticks one timer wake plays, so a window that stalled does not run the animation on for long.
const CATCH_UP_TICKS: u64 = 64;
/// The most ticks a step or a seek plays looking for its step: every step's longest delay, twice over.
const SEEK_TICKS_PER_STEP: usize = 2 * 256;
/// Ticks a step with delay byte 0 lasts: the step function decrements the byte before it tests
/// for zero, so 0 wraps through 255.
const ZERO_DELAY_TICKS: u32 = 256;

/// When playback started: the instant and the ticks played since, and the play it belongs to.
#[derive(Clone, Copy)]
pub(super) struct Clock {
    started: Instant,
    ticks: u64,
    generation: u64,
}

impl State {
    pub(super) fn player(&self) -> Option<Player> {
        self.player.filter(|(section, animation, _)| (*section, *animation) == (self.section, self.animation)).map(|(_, _, player)| player)
    }

    /// One tick of the shown animation. Returns false when there is none.
    pub(super) fn tick(&mut self) -> bool {
        let Some(mut player) = self.player() else { return false };
        let playback = self.playback;
        let Some(animation) = self.animation() else { return false };
        player.tick(animation, playback);
        self.player = Some((self.section, self.animation, player));
        true
    }

    /// The shown animation from its first step.
    pub(super) fn restart(&mut self) {
        self.player = self.animation().map(|animation| (self.section, self.animation, Player::start(animation)));
    }

    /// Plays ticks until the step on screen is `target`, or until a bound when the stream never shows it.
    pub(super) fn seek(&mut self, target: usize) {
        self.restart();
        let bound = self.animation().map_or(0, |animation| animation.steps.len() * SEEK_TICKS_PER_STEP);
        for _ in 0..bound {
            if self.player().is_none_or(|player| player.step() == target) {
                return;
            }
            self.tick();
        }
    }

    /// Plays ticks until the step on screen changes.
    pub(super) fn step(&mut self) {
        let Some(start) = self.player() else { return };
        for _ in 0..SEEK_TICKS_PER_STEP {
            if !self.tick() {
                return;
            }
            let player = self.player().unwrap_or(start);
            if player.step() != start.step() || player.ended() {
                return;
            }
        }
    }
}

/// Play and pause, tick, step, restart, the playback mode, mirror, outlines, zoom, export and import.
pub(super) fn transport(state: &State, entry: &Entry<'_>, cx: &mut Context<Editor>) -> Div {
    let playing = state.clock.is_some();
    let mut row = div().flex().flex_wrap().items_center().gap(px(GAP));
    row = row
        .child(button("play", if playing { "Pause" } else { "Play" }, true).on_click(cx.listener(move |editor, _, _, cx| {
            if editor.views.sprite.clock.is_some() {
                editor.views.sprite.clock = None;
            } else {
                play(editor, cx);
            }
            cx.notify();
        })))
        .child(button("tick", "Tick", !playing).tooltip(tip("One game tick (two video fields).")).on_click(cx.listener(|editor, _, _, cx| {
            editor.views.sprite.tick();
            cx.notify();
        })))
        .child(button("step", "Step", !playing).tooltip(tip("Play ticks until the next step shows.")).on_click(cx.listener(|editor, _, _, cx| {
            editor.views.sprite.step();
            cx.notify();
        })))
        .child(button("restart", "Restart", true).on_click(cx.listener(|editor, _, _, cx| {
            editor.views.sprite.restart();
            if editor.views.sprite.clock.is_some() {
                play(editor, cx);
            }
            cx.notify();
        })))
        .child(separator(true));
    for playback in Playback::ALL {
        row = row.child(tab(("playback", playback as usize), playback.label(), state.playback == playback).tooltip(tip(playback_rule(playback))).on_click(cx.listener(move |editor, _, _, cx| {
            editor.views.sprite.playback = playback;
            cx.notify();
        })));
    }
    let zoom = slider("sprite-zoom", state.zoom, ZOOM_MIN..=ZOOM_MAX, &state.zoom_slider, cx, |editor, zoom| {
        editor.views.sprite.zoom = zoom;
    });
    let exe_label = entry.project.disc.as_ref().map_or_else(|| EXECUTABLE.to_string(), |d| d.join(EXECUTABLE).display().to_string());
    let can_export = state.sizes().is_some() && matches!(state.colours(), Colours::Palette(_));
    row.child(separator(true))
        .child(checkbox("mirror", "Mirror", state.mirror).on_click(cx.listener(|editor, _, _, cx| {
            editor.views.sprite.mirror = !editor.views.sprite.mirror;
            cx.notify();
        })))
        .child(checkbox("outlines", "Cell outlines", state.outlines).on_click(cx.listener(|editor, _, _, cx| {
            editor.views.sprite.outlines = !editor.views.sprite.outlines;
            cx.notify();
        })))
        .child("Zoom")
        .child(zoom)
        .child(mono(format!("{}×", state.zoom)))
        .child(separator(true))
        .child(
            button("export-sheet", "Export sheet…", can_export)
                .tooltip(tip("The section as a PNG sprite sheet and Aseprite JSON, drawn with the shown palette."))
                .on_click(cx.listener(move |editor, _, _, cx| export_sheet(editor, cx))),
        )
        .child(
            button("import-sheet", "Import sheet…", state.sizes().is_some())
                .tooltip(tip(format!("Read an edited sheet back into its section; needs {exe_label}.")))
                .on_click(cx.listener(|editor, _, _, cx| import_sheet(editor, cx))),
        )
}

/// The step function a playback mode stands for.
fn playback_rule(playback: Playback) -> &'static str {
    match playback {
        Playback::Loop => "Actor_StepAnimLoop: wraps to the first step and follows jumps.",
        Playback::Once => "Actor_StepAnimOnce: holds the last step and follows jumps.",
        Playback::Reverse => "Actor_StepAnimReverse: plays the steps backwards and ignores jumps.",
    }
}

/// The position in the stream, in ticks and milliseconds.
pub(super) fn readout(animation: &Animation, player: Player) -> String {
    let ms = |ticks: f64| (ticks * TICK_MICROS / 1000.0).round();
    let left = if player.delay() == 0 { ZERO_DELAY_TICKS } else { u32::from(player.delay()) };
    format!(
        "tick {} ({} ms)   step {} of {}   frame {} of {}   {left} ticks left ({} ms){}",
        player.ticks(),
        ms(player.ticks() as f64),
        player.step(),
        animation.steps.len(),
        player.frame(),
        animation.frames.len(),
        ms(f64::from(left)),
        if player.ended() { "   end of stream" } else { "" }
    )
}

/// The steps of the stream: each one's frame and time, or its jump. A click shows that step.
pub(super) fn step_list(animation: &Animation, player: Option<Player>, cx: &mut Context<Editor>) -> Div {
    let mut list = div().flex().flex_wrap().gap(px(GAP_SMALL));
    for (index, step) in animation.steps.iter().enumerate() {
        let (label, rule) = match step.jump() {
            Some(target) => (format!("{index}: jump to {target}"), format!("delay byte {:#04X}", step.delay)),
            None => (format!("{index}: frame {}", step.frame), format!("{} ticks, {} ms", ticks_of(step.delay), duration_ms(step.delay))),
        };
        let on_screen = player.is_some_and(|player| player.step() == index);
        list = list.child(tab(("step", index), label, on_screen).tooltip(tip(rule)).on_click(cx.listener(move |editor, _, _, cx| {
            editor.views.sprite.clock = None;
            editor.views.sprite.seek(index);
            cx.notify();
        })));
    }
    div().flex().flex_col().gap(px(GAP_SMALL)).child(strong("Steps")).child(list)
}

/// Starts the play clock: a timer that wakes once a tick and plays the ticks the wall clock has passed.
fn play(editor: &mut Editor, cx: &mut Context<Editor>) {
    let state = &mut editor.views.sprite;
    if state.player().is_none() {
        state.restart();
    }
    state.generation += 1;
    let generation = state.generation;
    state.clock = Some(Clock { started: Instant::now(), ticks: 0, generation });
    let wake = Duration::from_micros(TICK_MICROS as u64);
    cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor().timer(wake).await;
            let Ok(playing) = this.update(cx, |editor, cx| {
                let playing = advance(editor, generation);
                cx.notify();
                playing
            }) else {
                break;
            };
            if !playing {
                break;
            }
        }
    })
    .detach();
}

/// Plays the ticks due since the clock of play `generation` started. Returns false once that play ended.
fn advance(editor: &mut Editor, generation: u64) -> bool {
    let state = &mut editor.views.sprite;
    let Some(mut clock) = state.clock.filter(|clock| clock.generation == generation) else { return false };
    let due = (clock.started.elapsed().as_secs_f64() * 1_000_000.0 / TICK_MICROS) as u64;
    for _ in 0..due.saturating_sub(clock.ticks).min(CATCH_UP_TICKS) {
        if !state.tick() {
            state.clock = None;
            return false;
        }
    }
    clock.ticks = due;
    let held = state.playback == Playback::Once && state.player().is_some_and(|player| player.ended());
    state.clock = (!held).then_some(clock);
    !held
}

#[cfg(all(test, feature = "gpui-test"))]
mod tests {
    use bof3_formats::sprite as format;
    use gpui::TestAppContext;

    use super::*;
    use crate::project::ArchivePath;
    use crate::view::Tab;

    /// A retail party sprites draws, plays and steps in the view. Point `BOF3_DISC_DIR` at an extracted
    /// disc; without it the test skips.
    #[gpui::test]
    fn a_retail_party_bank_plays(cx: &mut TestAppContext) {
        let Some(disc) = crate::retail_support::retail_disc() else {
            return;
        };
        let folder = std::env::temp_dir().join(format!("bof3-edit-sprite-{}", std::process::id()));
        let project = folder.clone();
        let (editor, cx) = cx.add_window_view(|_, cx| Editor::new(Some(disc), Some(project), cx));
        editor.update(cx, |editor, _| {
            editor.select_archive(&ArchivePath("BIN/PLCHAR/PL012.EMI".into()));
            let formats = &editor.archive.as_ref().expect("the archive loads").formats;
            let index = formats.iter().position(|format| matches!(format, bof3_formats::Format::CharacterSpritesLz77));
            editor.select_entry(index.expect("the archive has a character sprites"));
            editor.tab = Tab::Sprite;
        });
        cx.update(|window, cx| window.draw(cx).clear());

        let (before, after) = editor.update(cx, |editor, _| {
            let state = &mut editor.views.sprite;
            assert_eq!(state.colours(), Colours::Palette(format::FIELD_PALETTE), "party character sprites' palette is proven");
            assert!(state.staged.is_some(), "the first animation's sheet is staged");
            let before = state.summary().expect("the view shows a frame");
            state.step();
            (before, state.summary().expect("still shows a frame"))
        });
        assert!(before.starts_with("section 0 of 3") && before.ends_with("tick 0"), "{before}");
        assert_ne!(before, after);
        editor.update(cx, |editor, _| editor.views.sprite.section = 2);
        cx.update(|window, cx| window.draw(cx).clear());
        let _ = std::fs::remove_dir_all(&folder);
    }
}
