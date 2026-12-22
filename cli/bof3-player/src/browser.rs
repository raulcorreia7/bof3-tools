// SPDX-License-Identifier: MIT
//! Shared browser state, catalog tree, export controller, meter tick and key help used by both
//! `bof3player-tui` and `bof3player-gui`.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bof3player::catalog::{Filter, Item, MediaType};
use bof3player::player::Loop;
use bof3player::save::{ExportFormat, ExportOptions, Format, OggQuality, Save, Step, export_failed, export_path, saved_message};
use bof3player::{Library, PlayerOptions};

use crate::deck::Deck;
use crate::spectrum::Spectrum;

/// Seconds a seek key moves.
pub const SEEK_STEP: f64 = 5.0;
/// Volume change per key press.
pub const VOLUME_STEP: f32 = 0.05;
/// Rows a page key moves.
pub const PAGE: isize = 15;
/// Most search hits listed.
const MAX_HITS: usize = 5000;

/// The keys listed by the help overlay in both browsers.
pub const HELP: [(&str, &str); 19] = [
    ("Space", "Play or pause"),
    ("Enter", "Play the item, or open or close a group"),
    ("Up Down  j k", "Move"),
    ("PgUp PgDn  d u", "Move a page"),
    ("g G  Home End", "First or last row"),
    ("Right Left  l h", "Open a group, or close it and move to its parent"),
    ("n N", "Next or previous playable item"),
    ("[ ]", "Seek 5 s back or forward"),
    ("+ -", "Volume"),
    ("m", "Loop the track"),
    ("M", "Mute or unmute"),
    ("c", "Play on when an item ends"),
    ("/", "Filter (Enter keeps it, Esc clears it)"),
    ("a", "All items, or playable items only"),
    ("D", "Group duplicates, or show all copies"),
    ("s  Esc", "Stop"),
    ("w", "Save the item as WAV"),
    ("e  x X", "Export menu, native file, or sequence package"),
    ("?  q", "Help, quit"),
];

/// The display label of an item: its title or name, else its id.
pub fn item_label(item: &Item) -> &str {
    [&item.title, &item.name, &item.id].into_iter().find(|text| !text.is_empty()).map_or("", |text| text.as_str())
}

/// One visible row in the catalog tree.
#[derive(Clone, PartialEq, Eq)]
pub enum Row {
    /// A media type heading with playable and total counts.
    MediaType { media_type: MediaType, playable: usize, total: usize },
    /// A family heading under a media type.
    Family { media_type: MediaType, family: String, playable: usize, total: usize },
    /// A catalog item by index into `Catalog::items()`, with nesting depth (1 for XA sub-items).
    Item { index: usize, depth: usize },
}

impl Row {
    /// A stable key that identifies the row across tree rebuilds.
    pub fn key(&self, library: &Library<'static>) -> String {
        match self {
            Row::MediaType { media_type, .. } => media_type_key(*media_type),
            Row::Family { media_type, family, .. } => family_key(*media_type, family),
            Row::Item { index, .. } => library.catalog().items()[*index].id.clone(),
        }
    }
}

fn media_type_key(media_type: MediaType) -> String {
    media_type.name().to_string()
}

fn family_key(media_type: MediaType, family: &str) -> String {
    format!("{}/{family}", media_type.name())
}

#[derive(Default)]
struct FamilyGroup {
    items: Vec<usize>,
    playable: usize,
}

/// Catalog tree, filter, duplicate grouping and selection state shared by TUI and GUI.
pub struct Browser {
    library: Arc<Library<'static>>,
    groups: BTreeMap<MediaType, BTreeMap<String, FamilyGroup>>,
    expanded: HashSet<String>,
    rows: Vec<Row>,
    selected: usize,
    /// Number of playable items in the catalog.
    pub playable: usize,
    /// Current search query.
    pub query: String,
    /// Hide non-playable items when true.
    pub playable_only: bool,
    /// Show every duplicate copy when true; otherwise show only canonical copies.
    pub show_all_dupes: bool,
    /// Group search results under media-type headings (GUI) or list them flat (TUI).
    group_search: bool,
}

impl Browser {
    /// Build a tree over `library`. Music and its families start expanded.
    pub fn new(library: Arc<Library<'static>>, group_search: bool) -> Self {
        let mut groups: BTreeMap<MediaType, BTreeMap<String, FamilyGroup>> = BTreeMap::new();
        for (index, item) in library.catalog().items().iter().enumerate() {
            let family = groups.entry(item.media_type).or_default().entry(item.family.clone()).or_default();
            family.items.push(index);
            if item.playable {
                family.playable += 1;
            }
        }
        let mut expanded = HashSet::new();
        if let Some(families) = groups.get(&MediaType::Music) {
            expanded.insert(media_type_key(MediaType::Music));
            for family in families.keys() {
                expanded.insert(family_key(MediaType::Music, family));
            }
        }
        let playable = library.catalog().playable_count();
        let mut browser = Self { library, groups, expanded, rows: Vec::new(), selected: 0, playable, query: String::new(), playable_only: true, show_all_dupes: false, group_search };
        browser.rebuild();
        browser.selected = browser.rows.iter().position(|row| matches!(row, Row::Item { .. })).unwrap_or(0);
        browser
    }

    /// The opened library.
    pub fn library(&self) -> &Arc<Library<'static>> {
        &self.library
    }

    /// Total catalog items.
    pub fn total(&self) -> usize {
        self.library.catalog().len()
    }

    /// Look up an item by its catalog index.
    pub fn item(&self, index: usize) -> &Item {
        &self.library.catalog().items()[index]
    }

    /// Visible rows.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Current selected row index (0 when empty).
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Selected row index as `Option` for widgets that distinguish empty lists.
    pub fn selected_opt(&self) -> Option<usize> {
        (!self.rows.is_empty()).then_some(self.selected)
    }

    /// Currently selected row.
    pub fn selected_row(&self) -> Option<&Row> {
        self.rows.get(self.selected)
    }

    /// Catalog index of the selected item, if the selected row is an item.
    pub fn selected_item(&self) -> Option<usize> {
        match self.selected_row() {
            Some(Row::Item { index, .. }) => Some(*index),
            _ => None,
        }
    }

    /// Select a row index, clamped to the visible list.
    pub fn select(&mut self, index: usize) {
        self.selected = index.min(self.rows.len().saturating_sub(1));
    }

    /// Move selection by `delta` rows, clamped to the visible list.
    pub fn move_by(&mut self, delta: isize) {
        if self.rows.is_empty() {
            return;
        }
        self.selected = (self.selected as isize + delta).clamp(0, self.rows.len() as isize - 1) as usize;
    }

    /// Whether `row` is expanded.
    pub fn is_open(&self, row: &Row) -> bool {
        self.expanded.contains(&row.key(&self.library))
    }

    /// Expand or collapse the selected row; `open` forces the state.
    pub fn toggle(&mut self, open: Option<bool>) {
        let key = match self.selected_row() {
            Some(Row::MediaType { media_type, .. }) => media_type_key(*media_type),
            Some(Row::Family { media_type, family, .. }) => family_key(*media_type, family),
            Some(Row::Item { index, depth: 0 }) if !self.group_search && self.item(*index).media_type == MediaType::Xa && !self.item(*index).id.contains('@') => self.item(*index).id.clone(),
            _ => return,
        };
        let now = self.expanded.contains(&key);
        let want = open.unwrap_or(!now);
        if want == now {
            return;
        }
        if want {
            self.expanded.insert(key);
        } else {
            self.expanded.remove(&key);
        }
        self.rebuild();
    }

    /// Collapse the selected group if open, otherwise jump to its parent row.
    pub fn collapse_or_parent(&mut self) {
        let Some(row) = self.selected_row().cloned() else { return };
        let collapsible = match &row {
            Row::MediaType { .. } | Row::Family { .. } => true,
            Row::Item { depth: 0, .. } => !self.group_search,
            Row::Item { .. } => false,
        };
        if collapsible && self.is_open(&row) {
            self.toggle(Some(false));
            return;
        }
        let above = &self.rows[..self.selected];
        let parent = match row {
            Row::Item { .. } => above.iter().rposition(|r| matches!(r, Row::Family { .. })),
            _ => None,
        }
        .or_else(|| above.iter().rposition(|r| matches!(r, Row::MediaType { .. })));
        if let Some(parent) = parent {
            self.select(parent);
        }
    }

    /// Rebuild the visible rows while keeping selection on the same row when still listed.
    pub fn rebuild(&mut self) {
        let keep = self.selected_row().map(|row| row.key(&self.library));
        self.rows.clear();
        let catalog = self.library.catalog();
        let groups = catalog.groups();
        let mut seen = BTreeSet::new();
        let query = self.query.trim();
        if !query.is_empty() {
            let filter = Filter { playable_only: self.playable_only, ..Filter::default() };
            let hits = catalog.search(query, &filter);
            if self.group_search {
                for media_type in MediaType::LIST {
                    let mut indices = Vec::new();
                    for hit in hits.iter().copied().filter(|item| item.media_type == media_type).take(MAX_HITS) {
                        if !self.show_all_dupes && groups.is_repeat(&hit.id, &mut seen) {
                            continue;
                        }
                        if let Some(index) = catalog.index_of(&hit.id) {
                            indices.push(index);
                        }
                    }
                    if !indices.is_empty() {
                        let count = indices.len();
                        self.rows.push(Row::MediaType { media_type, playable: count, total: count });
                        self.rows.extend(indices.into_iter().map(|index| Row::Item { index, depth: 0 }));
                    }
                }
            } else {
                for hit in hits.into_iter().take(MAX_HITS) {
                    if !self.show_all_dupes && groups.is_repeat(&hit.id, &mut seen) {
                        continue;
                    }
                    if let Some(index) = catalog.index_of(&hit.id) {
                        self.rows.push(Row::Item { index, depth: 0 });
                    }
                }
            }
        } else {
            for media_type in MediaType::LIST {
                let Some(families) = self.groups.get(&media_type) else { continue };
                let total: usize = families.values().map(|f| f.items.len()).sum();
                let playable: usize = families.values().map(|f| f.playable).sum();
                if self.group_search && ((self.playable_only && playable == 0) || total == 0) {
                    continue;
                }
                self.rows.push(Row::MediaType { media_type, playable, total });
                if !self.expanded.contains(&media_type_key(media_type)) {
                    continue;
                }
                for (family, group) in families {
                    if self.group_search && ((self.playable_only && group.playable == 0) || group.items.is_empty()) {
                        continue;
                    }
                    self.rows.push(Row::Family { media_type, family: family.clone(), playable: group.playable, total: group.items.len() });
                    if !self.expanded.contains(&family_key(media_type, family)) {
                        continue;
                    }
                    for &index in &group.items {
                        let item = &catalog.items()[index];
                        if self.playable_only && !item.playable {
                            continue;
                        }
                        if !self.show_all_dupes && groups.is_repeat(&item.id, &mut seen) {
                            continue;
                        }
                        if self.group_search {
                            self.rows.push(Row::Item { index, depth: 0 });
                        } else {
                            match item.id.split_once('@') {
                                None => self.rows.push(Row::Item { index, depth: 0 }),
                                Some((parent, _)) if self.expanded.contains(parent) => self.rows.push(Row::Item { index, depth: 1 }),
                                Some(_) => {}
                            }
                        }
                    }
                }
            }
        }
        self.selected =
            keep.and_then(|key| self.rows.iter().position(|row| row.key(&self.library) == key)).unwrap_or_else(|| self.rows.iter().position(|row| matches!(row, Row::Item { .. })).unwrap_or(0));
    }

    /// Find the next or previous playable item relative to `current` (or the selection), select it,
    /// and return its catalog index.
    pub fn step_playable(&mut self, current: Option<usize>, forward: bool) -> Option<usize> {
        if self.rows.is_empty() {
            return None;
        }
        let from = current.and_then(|c| self.rows.iter().position(|row| matches!(row, Row::Item { index, .. } if *index == c))).unwrap_or(self.selected);
        let is_playable = |&at: &usize| matches!(self.rows[at], Row::Item { index, .. } if self.item(index).playable);
        let next = if forward { (from + 1..self.rows.len()).find(is_playable) } else { (0..from).rev().find(is_playable) }?;
        self.select(next);
        match self.rows[next] {
            Row::Item { index, .. } => Some(index),
            _ => None,
        }
    }

    /// Load item `index` into `deck`.
    pub fn play(&self, index: usize, options: PlayerOptions, looping: bool, deck: &Deck) -> Result<(), String> {
        let item = self.item(index);
        if !item.playable {
            return Err(format!("{} carries no audio: {}", item.id, item.detail));
        }
        let mut player = self.library.player_owned(item, options).map_err(|error| format!("Cannot play {}: {error}.", item.id))?;
        if looping {
            player.set_loop(Loop::Forever);
        }
        deck.load(player);
        Ok(())
    }
}

/// The open export menu: the item index, supported formats, target files and render settings.
pub struct ExportMenu {
    /// Catalog index of the item being exported.
    pub item: usize,
    /// Selected format row.
    pub selected: usize,
    /// Offered formats and their resolved output paths.
    pub rows: Vec<(Format, PathBuf)>,
    /// Number of loop plays for rendered formats.
    pub loops: Option<u32>,
    /// Ogg Vorbis quality preset.
    pub quality: OggQuality,
}

/// Owns the export menu and any running background-ticked audio export.
#[derive(Default)]
pub struct ExportController {
    menu: Option<ExportMenu>,
    save: Option<Save>,
}

impl ExportController {
    /// Currently open export menu, if any.
    pub fn menu(&self) -> Option<&ExportMenu> {
        self.menu.as_ref()
    }

    /// Currently running audio export, if any.
    pub fn save(&self) -> Option<&Save> {
        self.save.as_ref()
    }

    /// Whether an export is actively rendering.
    pub fn is_running(&self) -> bool {
        self.save.is_some()
    }

    /// Open the export menu for `item_index`.
    pub fn open(&mut self, item_index: usize, item: &Item, dir: &Path, loops: Option<u32>) -> Result<(), String> {
        if self.save.is_some() {
            return Err("An export is running.".to_string());
        }
        let rows = Format::for_media_type(item.media_type).iter().map(|&format| (format, export_path(dir, item, format.extension()))).collect();
        self.menu = Some(ExportMenu { item: item_index, selected: 0, rows, loops, quality: OggQuality::Normal });
        Ok(())
    }

    /// Close the export menu without saving.
    pub fn cancel_menu(&mut self) -> String {
        self.menu = None;
        "Export cancelled.".to_string()
    }

    /// Abort a running save, returning a status message if one was running.
    pub fn cancel_running(&mut self) -> Option<String> {
        self.save.take().map(|_| "Export cancelled.".to_string())
    }

    /// Move selection in the open export menu.
    pub fn move_by(&mut self, delta: isize) {
        if let Some(menu) = &mut self.menu {
            let last = menu.rows.len().saturating_sub(1) as isize;
            menu.selected = (menu.selected as isize + delta).clamp(0, last) as usize;
        }
    }

    /// Adjust the loop count in the open export menu.
    pub fn change_loops(&mut self, delta: i32) {
        if let Some(menu) = &mut self.menu {
            let current = menu.loops.unwrap_or(1);
            menu.loops = Some((current as i32 + delta).clamp(1, 99) as u32);
        }
    }

    /// Adjust the Ogg quality preset in the open export menu.
    pub fn change_quality(&mut self, delta: i32) {
        if let Some(menu) = &mut self.menu {
            menu.quality = menu.quality.next(delta);
        }
    }

    /// Confirm the selected format in the export menu and start saving.
    pub fn choose(&mut self, library: &Library<'_>, options: PlayerOptions, dir: &Path, fade: f64) -> String {
        let Some(menu) = self.menu.take() else { return String::new() };
        let item = &library.catalog().items()[menu.item];
        let (format, _) = menu.rows[menu.selected];
        if let Some(export_format) = format.export_format() {
            self.start_save(library, item, options, dir, fade, export_format, menu.loops, menu.quality)
        } else {
            self.export_native(library, item, dir, format == Format::Sequence)
        }
    }

    /// Start a rendered audio export into `dir`.
    #[allow(clippy::too_many_arguments)]
    pub fn start_save(&mut self, library: &Library<'_>, item: &Item, options: PlayerOptions, dir: &Path, fade: f64, format: ExportFormat, loops: Option<u32>, quality: OggQuality) -> String {
        if self.save.is_some() {
            return "An export is running.".to_string();
        }
        let export = ExportOptions { loops, fade, format, quality: quality.quality(), seconds: None };
        match Save::start(library, item, options, dir, export) {
            Ok(save) => {
                self.save = Some(save);
                format!("Saving {}", item.id)
            }
            Err(error) => format!("Could not save: {error}. Choose another item or folder."),
        }
    }

    /// Write the native package (MIDI/VAG/VAB/SEQ) of `item` into `dir`.
    pub fn export_native(&self, library: &Library<'_>, item: &Item, dir: &Path, sequence: bool) -> String {
        bof3player::save::export_native(library, item, dir, sequence)
    }

    /// Advance a running export by one UI tick, returning a completion message when it finishes.
    pub fn step(&mut self) -> Option<String> {
        let done = self.save.as_mut().and_then(|save| match save.step() {
            Step::Progress => None,
            Step::Done => Some(saved_message(save.path())),
            Step::Failed(error) => Some(export_failed(save.path(), &error)),
        });
        if done.is_some() {
            self.save = None;
        }
        done
    }
}

/// Decay the L/R peak meters, update the spectrum analyzer, and return any audio stream error.
pub fn tick_meters(deck: &Deck, meters: &mut (f32, f32), spectrum: &mut Spectrum, fall: f32) -> Option<String> {
    let (left, right) = deck.peaks();
    *meters = ((meters.0 - fall).max(left), (meters.1 - fall).max(right));
    deck.analyze(spectrum);
    deck.take_error()
}

/// Whether audio, meters, spectrum or an export is actively moving.
pub fn is_animating(deck: &Deck, meters: (f32, f32), spectrum: &Spectrum, saving: bool) -> bool {
    saving || (deck.is_loaded() && !deck.paused()) || meters != (0.0, 0.0) || spectrum.levels.iter().chain(&spectrum.caps).any(|&v| v > 0.0)
}
