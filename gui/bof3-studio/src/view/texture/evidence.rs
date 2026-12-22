//! Palette evidence for the texture view: observed route runs, scene joins, suggestions, and
//! evidence/status formatting.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bof3_emi::replay::Writer;
use bof3_emi::texture::{ResidentClutBlock, suggest};
use bof3_formats::vram::{RowUse, texture_words};
use bof3_observe::{Observation, ObserveInput, Palette, Progress, Route, cache};
use gpui::{Context, Div, div, prelude::*, px};
use psx_formats::gfx::texture::{Clut, Depth};

use super::{Bits, Row, Source, State, label};
use crate::app::Editor;
use crate::project::ArchivePath;
use crate::view::scene::Replayed;
use crate::widgets::{GAP, button, mono, muted};

/// The suggested rows the chooser lists.
const SUGGESTIONS: usize = 5;
/// How often the view redraws a running route's progress.
const PROGRESS_TICK: Duration = Duration::from_millis(250);

/// The cached observations of the open project's disc, and the route running for it.
#[derive(Default)]
pub(super) struct Observations {
    /// The project folder the lookup started for; set during a draw, so it is a cell.
    looked_up: RefCell<Option<PathBuf>>,
    lookup: Lookup,
    /// Every fresh cached route of the disc.
    pub(super) cached: Vec<Observation>,
    job: Option<Job>,
    /// How the last run ended.
    message: Option<String>,
}

/// Where the disc image and its cache key stand.
#[derive(Clone, Debug, Default)]
enum Lookup {
    #[default]
    Looking,
    Ready {
        image: PathBuf,
        sha: String,
    },
    Failed(String),
}

/// A route running in the background.
struct Job {
    route: String,
    frames: u64,
    frame: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
}

/// What a finished run hands back.
type Finished = Arc<Mutex<Option<Result<Observation, String>>>>;

/// Reads the current words of a named palette's CLUT row.
type PaletteRow<'a> = dyn FnMut(&Palette, Clut, Depth) -> Option<Vec<u16>> + 'a;

impl Observations {
    /// Why no route covers the texture, as a clause.
    pub(super) fn status(&self) -> String {
        match &self.lookup {
            Lookup::Looking => "the route cache is still being read".into(),
            Lookup::Failed(reason) => format!("no route can run ({reason})"),
            Lookup::Ready { .. } if self.cached.is_empty() => "no route has run for this disc".into(),
            Lookup::Ready { .. } => {
                let routes: Vec<&str> = self.cached.iter().map(|observation| observation.route.as_str()).collect();
                format!("route {} never drew it", routes.join(", "))
            }
        }
    }
}

/// The rows the replayed scene's joins give the texture `me`.
pub(super) fn scene_rows(replayed: &Replayed, me: Writer) -> Vec<Row> {
    replayed
        .joins
        .iter()
        .filter(|join| join.texture == me)
        .map(|join| Row {
            clut: join.clut,
            depth: join.depth,
            words: replayed.vram.clut_words(join.clut, join.depth),
            palette: join.palette.to_string(),
            evidence: format!("{}; scene {}", join.rule.evidence(), replayed.scene.name),
        })
        .collect()
}

/// The best palette rows the scene's VRAM offers a texture no rule names, as listed suggestions.
pub(super) fn suggestion_rows(replayed: &Replayed, hint: &suggest::Suggestion) -> Vec<Row> {
    hint.cluts
        .iter()
        .take(SUGGESTIONS)
        .map(|candidate| Row {
            clut: candidate.clut,
            depth: candidate.depth,
            words: replayed.vram.clut_words(candidate.clut, candidate.depth),
            palette: candidate.palette.to_string(),
            evidence: format!("suggestion, score {:.2}, scene {}; no rule names this row", candidate.score, replayed.scene.name),
        })
        .collect()
}

/// A suggested depth as the view's choice and its score.
pub(super) fn depth_choice(score: &suggest::DepthScore) -> (Bits, f64) {
    let bits = match score.depth {
        Some(Depth::Four) => Bits::Four,
        Some(Depth::Eight) => Bits::Eight,
        None => Bits::Sixteen,
    };
    (bits, score.score)
}

/// The rows the archive-only rule gives a texture.
pub(super) fn archive_rows(rows: Vec<RowUse>) -> Vec<Row> {
    rows.into_iter().map(|row| Row { clut: row.clut, depth: row.depth, words: row.words, palette: format!("{} #{}", row.palette_archive, row.palette), evidence: row.evidence }).collect()
}

/// The ways the cached routes drew entry `slot` of `archive`, most-drawn first: each indexed way as
/// a palette row in drawing order, and the most-drawn way with its evidence. `words` reads a named
/// palette's row from the project, so an edited bank shows its edit; a row nothing names keeps the
/// words the draw found.
pub(super) fn observed_rows(cached: &[Observation], archive: &str, slot: usize, words: &mut PaletteRow<'_>) -> (Vec<Row>, Option<(Bits, String)>) {
    let mut uses: Vec<(&Observation, &bof3_observe::Texture)> = cached.iter().flat_map(|observation| observation.of(archive, slot).map(move |used| (observation, used))).collect();
    uses.sort_by_key(|(_, used)| std::cmp::Reverse(used.draws));
    let mut rows = Vec::new();
    let mut seen = None;
    for (observation, used) in uses {
        let evidence = format!("{}; {} draws", used.evidence(&observation.route), used.draws);
        let (bits, row) = match (used.depth(), used.clut()) {
            (Some(depth), Some(clut)) => {
                let palette = match &used.palette {
                    Some(palette) => format!("{} #{}", palette.archive, palette.slot),
                    None => "no entry (the words the draw found)".to_string(),
                };
                let words = used.palette.as_ref().and_then(|palette| words(palette, clut, depth)).unwrap_or(used.words.clone());
                let bits = if depth == Depth::Four { Bits::Four } else { Bits::Eight };
                let evidence = format!("{evidence}; CLUT {},{} written by {palette}", clut.x, clut.y);
                (bits, Some(Row { clut, depth, words, palette, evidence }))
            }
            _ => (Bits::Sixteen, None),
        };
        if seen.is_none() {
            let line = row.as_ref().map_or(format!("{evidence}; 15-bit, no CLUT"), |row| row.evidence.clone());
            seen = Some((bits, line));
        }
        rows.extend(row);
    }
    (rows, seen)
}

/// The current words of the CLUT row a named palette entry holds: an arena bank's row, or the words a
/// type-3 entry uploads at the row's place.
pub(super) fn live_row(project: &mut crate::project::Project, palette: &Palette, clut: Clut, depth: Depth) -> Option<Vec<u16>> {
    let loaded = project.load(&ArchivePath(palette.archive.clone())).ok()?;
    let payload = project.payload(&loaded, palette.slot);
    let load_arg = project.load_arg(&loaded, palette.slot);
    match palette.via.as_str() {
        "arena" => ResidentClutBlock::new(palette.archive.clone(), palette.slot, load_arg, payload)?.row(clut, depth).map(<[u16]>::to_vec),
        _ => {
            let grid = texture_words(load_arg, payload).ok()?;
            let column = usize::from(clut.x).checked_sub(grid.x as usize)?;
            let row = usize::from(clut.y).checked_sub(grid.y as usize)?;
            let start = row * grid.width + column;
            (column + depth.colors() <= grid.width).then(|| grid.words.get(start..start + depth.colors())).flatten().map(<[u16]>::to_vec)
        }
    }
}

/// Starts reading the project's route cache once per project folder: find the disc image, hash its
/// data track and read every fresh cache file, off the window's thread.
pub(super) fn look_up(editor: &Editor, cx: &mut Context<Editor>) {
    let Some(project) = editor.project.as_ref() else { return };
    let state = &editor.views.texture.observations;
    if state.looked_up.borrow().as_ref() == Some(&project.folder) {
        return;
    }
    *state.looked_up.borrow_mut() = Some(project.folder.clone());
    let Some(disc) = project.disc.clone() else { return };
    let root = project.folder.clone();
    let task = cx.background_executor().spawn(async move {
        let image = bof3_observe::find_image(&disc, std::env::var_os(bof3_observe::IMAGE_VARIABLE)).map_err(|error| error.to_string())?;
        let sha = bof3_observe::disc_sha(&image).map_err(|error| error.to_string())?;
        let cached = cache::load_all(&root, &sha);
        Ok::<_, String>((image, sha, cached))
    });
    let folder = project.folder.clone();
    cx.spawn(async move |this, cx| {
        let found = task.await;
        let _ = this.update(cx, |editor, cx| {
            if editor.project.as_ref().map(|project| &project.folder) != Some(&folder) {
                return;
            }
            let state = &mut editor.views.texture;
            match found {
                Ok((image, sha, cached)) => {
                    state.observations.lookup = Lookup::Ready { image, sha };
                    state.observations.cached = cached;
                }
                Err(reason) => state.observations.lookup = Lookup::Failed(reason),
            }
            state.key = None;
            cx.notify();
        });
    })
    .detach();
}

/// Runs `route` on the disc in a thread of its own, redraws its progress, and on success stores the
/// cache file and opens the texture again with what the route saw.
fn run_route(editor: &mut Editor, route: Route, cx: &mut Context<Editor>) {
    let Some(project) = editor.project.as_ref() else { return };
    let Lookup::Ready { image, sha } = editor.views.texture.observations.lookup.clone() else { return };
    let root = project.folder.clone();
    let frame = Arc::new(AtomicU64::new(0));
    let cancel = Arc::new(AtomicBool::new(false));
    let finished: Finished = Arc::default();
    let observations = &mut editor.views.texture.observations;
    observations.message = None;
    observations.job = Some(Job { route: route.name.clone(), frames: route.frames, frame: frame.clone(), cancel: cancel.clone() });

    let result = finished.clone();
    std::thread::spawn(move || {
        let started = std::time::Instant::now();
        let run = bof3_observe::run(ObserveInput { image: &image, route: &route, disc_sha: &sha }, |progress: Progress| {
            frame.store(progress.frame, Ordering::Relaxed);
            !cancel.load(Ordering::Relaxed)
        })
        .map(|observation| Observation { seconds: started.elapsed().as_secs_f64(), ..observation })
        .and_then(|observation| cache::store(&root, &observation).map(|_| observation))
        .map_err(|error| error.to_string());
        if let Ok(mut slot) = result.lock() {
            *slot = Some(run);
        }
    });

    cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor().timer(PROGRESS_TICK).await;
            let done = finished.lock().ok().and_then(|mut slot| slot.take());
            let Ok(()) = this.update(cx, |editor, cx| {
                if let Some(run) = &done {
                    finish(editor, run.clone());
                }
                cx.notify();
            }) else {
                break;
            };
            if done.is_some() {
                break;
            }
        }
    })
    .detach();
}

/// Takes a finished run into the view: its observation replaces the route's old one.
fn finish(editor: &mut Editor, run: Result<Observation, String>) {
    let state = &mut editor.views.texture;
    let Some(job) = state.observations.job.take() else { return };
    match run {
        Ok(observation) => {
            state.observations.message = Some(format!(
                "Route {} ran {} frames in {:.1} s and saw {} entries drawn.",
                observation.route,
                observation.frames,
                observation.seconds,
                observation.coverage().values().sum::<usize>()
            ));
            state.observations.cached.retain(|old| old.route != observation.route);
            state.observations.cached.push(observation);
            state.key = None;
        }
        Err(error) => state.observations.message = Some(format!("Route {}: {error}.", job.route)),
    }
}

/// The evidence for what the view shows: the route that drew it, the rule that joins it, or why it
/// is at 16 bits. A suggestion has its own line.
pub(super) fn evidence(state: &State) -> Option<String> {
    let rule = |at: usize| state.joined.get(at).map(|row| format!("Rule: {}.", row.evidence));
    match &state.source {
        Source::Observed(at) => {
            let row = state.observed.get(*at)?;
            let mut line = format!("{}.", capitalized(&row.evidence));
            if let Some(joined) = state.joined.first()
                && (joined.depth != row.depth || joined.clut != row.clut)
            {
                line.push_str(&format!(" A rule names {} instead ({}).", label(joined, "a row"), joined.evidence));
            }
            Some(line)
        }
        Source::Joined(at) => rule(*at),
        Source::Grey if state.bits == Bits::Sixteen => match &state.seen {
            Some((Bits::Sixteen, line)) => Some(format!("{}.", capitalized(line))),
            _ => state.reason.clone(),
        },
        _ => None,
    }
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or(String::new(), |first| first.to_uppercase().chain(chars).collect())
}

/// The routes line: a button per built-in route, or the running route's progress and Cancel.
pub(super) fn routes(observations: &Observations, cx: &mut Context<Editor>) -> Div {
    let mut line = div().flex().flex_wrap().items_center().gap(px(GAP)).child("Routes");
    if let Some(job) = &observations.job {
        let frame = job.frame.load(Ordering::Relaxed);
        let cancel = job.cancel.clone();
        return line.child(mono(format!("{}: frame {frame} of {}", job.route, job.frames))).child(button("cancel-route", "Cancel", true).on_click(cx.listener(move |_, _, _, cx| {
            cancel.store(true, Ordering::Relaxed);
            cx.notify();
        })));
    }
    let ready = matches!(observations.lookup, Lookup::Ready { .. });
    for (at, name) in Route::built_in_names().enumerate() {
        let cached = observations.cached.iter().find(|observation| observation.route == name);
        let label = match cached {
            Some(observation) => {
                format!("Run {name} again ({} entries seen)", observation.coverage().values().sum::<usize>())
            }
            None => format!("Run {name}"),
        };
        line = line.child(button(("run-route", at), label, ready).on_click(cx.listener(move |editor, _, _, cx| {
            if editor.views.texture.observations.job.is_none()
                && let Some(route) = Route::built_in(name)
            {
                run_route(editor, route, cx);
            }
            cx.notify();
        })));
    }
    let status = match &observations.lookup {
        Lookup::Looking => Some("reading the route cache…".to_string()),
        Lookup::Failed(reason) => Some(reason.clone()),
        Lookup::Ready { .. } => observations.message.clone(),
    };
    if let Some(status) = status {
        line = line.child(muted(status));
    }
    line
}

/// The suggestion line for a texture no rule joins, or `None` when one does.
pub(super) fn suggestion(state: &State) -> Option<String> {
    let (bits, score) = state.depth_hint?;
    let depth = Bits::ALL.iter().find(|(choice, _)| *choice == bits).map_or("?", |(_, label)| label);
    let row = state.suggested.first().map_or(String::new(), |row| format!(", then clut {},{} from {} at {}-bit", row.clut.x, row.clut.y, row.palette, row.depth.bits()));
    Some(format!("No rule joins this texture. Suggested, not applied: {depth} (score {score:.2}){row}."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(slot: usize, bits: u32, clut: Option<[u16; 2]>, draws: u64, palette: Option<Palette>) -> bof3_observe::Texture {
        bof3_observe::Texture {
            archive: "BIN/BATTLE/BATL_DRA.EMI".into(),
            slot,
            bits,
            clut,
            palette,
            words: vec![0x1234; if bits == 4 { 16 } else { 256 }],
            frame: 7000 + draws,
            step: None,
            opcode: 0x2C,
            draws,
            area: [896, 256, 960, 512],
        }
    }

    fn observation(textures: Vec<bof3_observe::Texture>) -> Observation {
        Observation {
            version: bof3_observe::FORMAT_VERSION,
            route: "new-game".into(),
            route_sha: String::new(),
            disc_sha: String::new(),
            player_revision: bof3_observe::PLAYER_REVISION.into(),
            frames: 8100,
            seconds: 0.0,
            files: Vec::new(),
            uploads: 0,
            attributed_uploads: 0,
            textured_draws: 0,
            missed: Vec::new(),
            restarts: 0,
            textures,
        }
    }

    #[test]
    fn the_most_drawn_way_opens_the_texture() {
        let bank = Palette { archive: "BIN/BATTLE/BATL_DRA.EMI".into(), slot: 1, via: "arena".into() };
        let cached = [observation(vec![drawn(0, 8, Some([0, 506]), 3, None), drawn(0, 4, Some([0, 507]), 40, Some(bank)), drawn(2, 4, Some([0, 506]), 99, None)])];
        let mut live = |_: &Palette, _: Clut, depth: Depth| Some(vec![0x7FFF; depth.colors()]);
        let (rows, seen) = observed_rows(&cached, "BIN/BATTLE/BATL_DRA.EMI", 0, &mut live);
        assert_eq!(rows.len(), 2, "both indexed ways are rows; slot 2 is another entry");
        assert_eq!((rows[0].depth, rows[0].clut), (Depth::Four, Clut { x: 0, y: 507 }));
        assert_eq!(rows[0].words, vec![0x7FFF; 16], "a named bank's row is read from the project");
        assert_eq!(rows[1].words, vec![0x1234; 256], "an unnamed row keeps the words the draw found");
        let (bits, evidence) = seen.expect("the entry was drawn");
        assert_eq!(bits, Bits::Four);
        assert!(evidence.starts_with("observed: route new-game, frame 7040, GP0(2Ch); 40 draws"), "{evidence}");
        assert!(evidence.contains("BIN/BATTLE/BATL_DRA.EMI #1"), "{evidence}");

        let (rows, seen) = observed_rows(&cached, "BIN/BATTLE/BATL_DRA.EMI", 3, &mut live);
        assert!(rows.is_empty() && seen.is_none(), "an entry no route drew keeps the rules and the suggestion");
    }
}
