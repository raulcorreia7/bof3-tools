// SPDX-License-Identifier: MIT
//! The terminal browser: a tree of types, families and items on the left, the
//! selected item's details on the right, and a now-playing panel with position,
//! loop window, level meters and a spectrum.

use std::process::ExitCode;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use crate::browser::{Browser, ExportController, HELP, PAGE, Row, SEEK_STEP, VOLUME_STEP, is_animating, tick_meters};
use crate::theme;
use bof3player::Library;
use bof3player::catalog::{Item, MediaType};
use bof3player::player::Loop;
use ratatui::Frame;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Direction, Flex, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, Clear, Gauge, List, ListItem, ListState, Padding, Paragraph, Wrap};

use crate::cli::Global;
use crate::cli::audio::Deck;
use crate::cli::commands::{clock, music_length, open_library};
use crate::spectrum::Spectrum;
use bof3player::catalog::Naming;
use bof3player::save::{ExportFormat, OggQuality, absolute};

/// Frame interval of the extract browser's loop.
pub const TICK: Duration = Duration::from_millis(50);
/// Frame interval of the library browser while something moves: about 60 frames per second.
const FRAME: Duration = Duration::from_millis(16);
/// Redraw interval of the library browser when nothing moves.
const IDLE_FRAME: Duration = Duration::from_millis(250);
/// Levels fall this much per tick.
pub const METER_FALL: f32 = 0.06;
/// Levels fall this much per second, the rate `METER_FALL` gives at `TICK`.
const METER_FALL_PER_SECOND: f32 = METER_FALL / TICK.as_secs_f32();

pub const ACCENT: Color = Color::Cyan;
pub const DIM: Color = Color::DarkGray;

struct App {
    browser: Browser,
    global: Global,
    /// Set by `E`; the run loop then shows the folder picker.
    choose_folder: bool,
    deck: Deck,
    state: ListState,
    typing: bool,
    current: Option<usize>,
    looping: bool,
    continuous: bool,
    message: String,
    help: bool,
    export: ExportController,
    meters: (f32, f32),
    spectrum: Spectrum,
    last_tick: Instant,
    quit: bool,
}

/// The heading of a type with its glyph.
fn label(media_type: MediaType) -> String {
    let glyph = match media_type {
        MediaType::Music => "♫",
        MediaType::Bank => "▤",
        MediaType::Sample => "◈",
        MediaType::Xa => "≋",
        MediaType::Cdda => "◉",
    };
    format!("{glyph} {}", media_type.label())
}

impl App {
    fn new(library: Arc<Library<'static>>, global: &Global) -> Self {
        let browser = Browser::new(library, false);
        let mut state = ListState::default();
        state.select(browser.selected_opt());
        Self {
            browser,
            global: global.clone(),
            choose_folder: false,
            deck: Deck::new(global.mute),
            state,
            typing: false,
            current: None,
            looping: true,
            continuous: true,
            message: String::new(),
            help: false,
            export: ExportController::default(),
            meters: (0.0, 0.0),
            spectrum: Spectrum::new(0),
            last_tick: Instant::now(),
            quit: false,
        }
    }

    fn item(&self, index: usize) -> &Item {
        self.browser.item(index)
    }

    fn sync_selection(&mut self) {
        self.state.select(self.browser.selected_opt());
    }

    fn rebuild(&mut self) {
        self.browser.rebuild();
        self.sync_selection();
    }

    fn move_by(&mut self, delta: isize) {
        self.browser.move_by(delta);
        self.sync_selection();
    }

    fn toggle(&mut self, open: Option<bool>) {
        self.browser.toggle(open);
        self.sync_selection();
    }

    fn collapse_or_parent(&mut self) {
        self.browser.collapse_or_parent();
        self.sync_selection();
    }

    fn play_index(&mut self, index: usize) {
        match self.browser.play(index, self.global.player_options(), self.looping, &self.deck) {
            Ok(()) => {
                self.current = Some(index);
                self.message = format!("playing {}", self.item(index).id);
            }
            Err(error) => self.message = error,
        }
    }

    fn activate(&mut self) {
        match self.browser.selected_row().cloned() {
            Some(Row::Item { index, .. }) => self.play_index(index),
            Some(_) => self.toggle(None),
            None => {}
        }
    }

    fn step_item(&mut self, forward: bool) {
        if let Some(index) = self.browser.step_playable(self.current, forward) {
            self.sync_selection();
            self.play_index(index);
        }
    }

    fn toggle_loop(&mut self) {
        self.looping = !self.looping;
        let mode = if self.looping { Loop::Forever } else { Loop::Off };
        self.deck.set_loop(mode);
        self.message = format!("loop {}", if self.looping { "on" } else { "off" });
    }

    fn start_save(&mut self, format: ExportFormat, loops: Option<u32>, quality: OggQuality) {
        let Some(index) = self.browser.selected_item() else { return };
        let directory = self.global.exports();
        let fade = self.global.fade.unwrap_or(10.0);
        self.message = self.export.start_save(self.browser.library(), self.browser.item(index), self.global.player_options(), &directory, fade, format, loops, quality);
    }

    fn export_native(&mut self, sequence: bool) {
        let Some(index) = self.browser.selected_item() else { return };
        self.message = self.export.export_native(self.browser.library(), self.browser.item(index), &self.global.exports(), sequence);
    }

    fn open_export(&mut self) {
        let Some(index) = self.browser.selected_item() else {
            self.message = "select an item to export".to_string();
            return;
        };
        let directory = self.global.exports();
        match self.export.open(index, self.browser.item(index), &directory, self.global.loops) {
            Ok(()) => self.help = false,
            Err(error) => self.message = error,
        }
    }

    fn choose_export(&mut self) {
        let directory = self.global.exports();
        let fade = self.global.fade.unwrap_or(10.0);
        self.message = self.export.choose(self.browser.library(), self.global.player_options(), &directory, fade);
    }

    fn on_key(&mut self, key: KeyEvent) {
        if key.kind == KeyEventKind::Release {
            return;
        }
        if self.typing {
            match key.code {
                KeyCode::Esc => {
                    self.browser.query.clear();
                    self.typing = false;
                    self.rebuild();
                }
                KeyCode::Enter => self.typing = false,
                KeyCode::Backspace => {
                    self.browser.query.pop();
                    self.rebuild();
                }
                KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.browser.query.push(c);
                    self.rebuild();
                }
                _ => {}
            }
            return;
        }
        if self.help {
            self.help = false;
            return;
        }
        if self.export.menu().is_some() {
            match key.code {
                KeyCode::Esc | KeyCode::Char('q') => self.message = self.export.cancel_menu(),
                KeyCode::Enter => self.choose_export(),
                KeyCode::Char('j') | KeyCode::Down => self.export.move_by(1),
                KeyCode::Char('k') | KeyCode::Up => self.export.move_by(-1),
                KeyCode::Char(']') => self.export.change_loops(1),
                KeyCode::Char('[') => self.export.change_loops(-1),
                KeyCode::Char('+') | KeyCode::Char('=') => self.export.change_quality(1),
                KeyCode::Char('-') => self.export.change_quality(-1),
                _ => {}
            }
            return;
        }
        match key.code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => self.quit = true,
            KeyCode::Char('j') | KeyCode::Down => self.move_by(1),
            KeyCode::Char('k') | KeyCode::Up => self.move_by(-1),
            KeyCode::PageDown | KeyCode::Char('d') => self.move_by(PAGE),
            KeyCode::PageUp | KeyCode::Char('u') => self.move_by(-PAGE),
            KeyCode::Char('g') | KeyCode::Home => {
                self.browser.select(0);
                self.sync_selection();
            }
            KeyCode::Char('G') | KeyCode::End => {
                self.browser.select(usize::MAX);
                self.sync_selection();
            }
            KeyCode::Char('l') | KeyCode::Right => self.toggle(Some(true)),
            KeyCode::Char('h') | KeyCode::Left => self.collapse_or_parent(),
            KeyCode::Enter => self.activate(),
            KeyCode::Char(' ') => {
                if self.deck.is_loaded() {
                    let paused = self.deck.paused();
                    self.deck.set_paused(!paused);
                } else if let Some(i) = self.browser.selected_item() {
                    self.play_index(i);
                }
            }
            KeyCode::Char('e') => self.open_export(),
            KeyCode::Char('E') => self.choose_folder = true,
            KeyCode::Char('w') => self.start_save(ExportFormat::Wav, self.global.loops, OggQuality::Normal),
            KeyCode::Char('x') => self.export_native(false),
            KeyCode::Char('X') => self.export_native(true),
            KeyCode::Char('s') => {
                self.deck.unload();
                self.current = None;
            }
            KeyCode::Char(']') => {
                let (pos, _) = self.deck.times();
                self.deck.seek(pos + SEEK_STEP);
            }
            KeyCode::Char('[') => {
                let (pos, _) = self.deck.times();
                self.deck.seek((pos - SEEK_STEP).max(0.0));
            }
            KeyCode::Char('+') | KeyCode::Char('=') => self.deck.set_volume(self.deck.volume() + VOLUME_STEP),
            KeyCode::Char('-') => self.deck.set_volume(self.deck.volume() - VOLUME_STEP),
            KeyCode::Char('m') => self.toggle_loop(),
            KeyCode::Char('M') => self.deck.set_muted(!self.deck.muted()),
            KeyCode::Char('c') => {
                self.continuous = !self.continuous;
                self.message = format!("play on: {}", if self.continuous { "on" } else { "off" });
            }
            KeyCode::Char('n') | KeyCode::Char('>') => self.step_item(true),
            KeyCode::Char('N') | KeyCode::Char('<') | KeyCode::Char('b') => self.step_item(false),
            KeyCode::Char('a') => {
                self.browser.playable_only = !self.browser.playable_only;
                self.rebuild();
                self.message = (if self.browser.playable_only { "playable items only" } else { "all items" }).to_string();
            }
            KeyCode::Char('D') => {
                self.browser.show_all_dupes = !self.browser.show_all_dupes;
                self.rebuild();
                self.message = (if self.browser.show_all_dupes { "show all duplicates" } else { "group duplicates" }).to_string();
            }
            KeyCode::Char('/') => self.typing = true,
            KeyCode::Esc => {
                if let Some(message) = self.export.cancel_running() {
                    self.message = message;
                } else if !self.browser.query.is_empty() {
                    self.browser.query.clear();
                    self.rebuild();
                } else {
                    self.deck.unload();
                    self.current = None;
                }
            }
            KeyCode::Char('?') => self.help = true,
            _ => {}
        }
    }

    /// Whether the next frame differs from this one without any input: audio plays, bars or
    /// meters are still falling, or an export runs.
    fn animating(&self) -> bool {
        is_animating(&self.deck, self.meters, &self.spectrum, self.export.is_running())
    }

    /// Advance the meters, the spectrum, exports and the end of the track. The motion follows
    /// the time since the last call, so it looks the same at any frame rate.
    fn tick(&mut self) {
        let now = Instant::now();
        let seconds = now.duration_since(std::mem::replace(&mut self.last_tick, now)).as_secs_f32().min(0.1);
        let fall = METER_FALL_PER_SECOND * seconds;
        if let Some(error) = tick_meters(&self.deck, &mut self.meters, &mut self.spectrum, fall) {
            self.message = format!("audio stream: {error}");
        }
        if let Some(message) = self.export.step() {
            self.message = message;
        }
        if self.deck.finished() {
            self.deck.unload();
            if self.continuous && self.current.is_some() {
                self.step_item(true);
            } else {
                self.current = None;
            }
        }
    }
}

fn row_line(app: &App, row: &Row, width: usize) -> Line<'static> {
    let open = app.browser.is_open(row);
    match row {
        Row::MediaType { media_type, playable, total } => {
            let count = if app.browser.playable_only { format!("{playable}/{total}") } else { total.to_string() };
            Line::from(vec![
                Span::styled(if open { "▾ " } else { "▸ " }, Style::new().fg(ACCENT)),
                Span::styled(label(*media_type), Style::new().add_modifier(Modifier::BOLD)),
                Span::styled(format!("  {count}"), Style::new().fg(DIM)),
            ])
        }
        Row::Family { family, playable, total, .. } => {
            let count = if app.browser.playable_only { format!("{playable}/{total}") } else { total.to_string() };
            Line::from(vec![
                Span::raw("  "),
                Span::styled(if open { "▾ " } else { "▸ " }, Style::new().fg(ACCENT)),
                Span::raw(family.clone()),
                Span::styled(format!("  {count}"), Style::new().fg(DIM)),
            ])
        }
        Row::Item { index, depth } => item_line(app, *index, *depth, open, width),
    }
}

fn item_line(app: &App, index: usize, depth: usize, open: bool, width: usize) -> Line<'static> {
    let item = app.item(index);
    let pad = if app.browser.query.is_empty() { 4 + depth * 2 } else { 0 };
    let playing = app.current == Some(index);
    let style = if !item.playable {
        Style::new().fg(DIM)
    } else if playing {
        Style::new().fg(Color::Green).add_modifier(Modifier::BOLD)
    } else {
        Style::new()
    };
    let mark = if playing { "♪ " } else { "  " };
    let fold = if item.media_type == MediaType::Xa && depth == 0 && !item.id.contains('@') { if open { "▾ " } else { "▸ " } } else { "" };
    let time = music_length(item.duration);
    // Columns: the id, the title filling the rest, then the duration at the right edge.
    let name_width = if width >= 50 { 12 } else { 0 };
    let time_width = 7;
    let fixed = pad + 4 + name_width + time_width;
    let (name, title) = match (item.title.as_str(), name_width) {
        ("", 0) => (String::new(), item.name.clone()),
        ("", _) => (format!("{:<name_width$}", item.name), String::new()),
        (title, 0) => (String::new(), format!("{title} · {}", item.name)),
        (title, _) => (format!("{:<name_width$}", item.name), title.to_string()),
    };
    let room = width.saturating_sub(fixed);
    let title = head_fit(title, room);
    let used = pad + 4 + name.chars().count() + title.chars().count();
    let gap = width.saturating_sub(used + time_width).max(1);
    Line::from(vec![
        Span::raw(" ".repeat(pad)),
        Span::styled(mark, Style::new().fg(Color::Green)),
        Span::styled(fold, Style::new().fg(ACCENT)),
        Span::styled(name, style),
        Span::styled(title, style),
        Span::styled(format!("{}{time:>time_width$}", " ".repeat(gap)), Style::new().fg(DIM)),
    ])
}

/// A section heading in the details panel.
fn heading(text: &str) -> Line<'static> {
    Line::styled(text.to_uppercase(), Style::new().fg(DIM).add_modifier(Modifier::BOLD))
}

/// The details panel text for the selected row.
fn details_lines(app: &App) -> Vec<Line<'static>> {
    match app.browser.selected_row() {
        Some(Row::Item { index, .. }) => item_details(app, *index),
        Some(Row::Family { media_type, family, total, .. }) => {
            vec![Line::raw(format!("{} / {family}", label(*media_type))), Line::raw(format!("{total} items"))]
        }
        Some(Row::MediaType { media_type, .. }) => vec![Line::raw(label(*media_type)), Line::raw("Enter or → to open")],
        None => vec![Line::raw("nothing selected")],
    }
}

/// The details panel text for one item.
fn item_details(app: &App, index: usize) -> Vec<Line<'static>> {
    let item = app.item(index);
    let catalog = app.browser.library().catalog();
    let mut lines = vec![Line::styled(item.id.clone(), Style::new().fg(ACCENT).add_modifier(Modifier::BOLD)), Line::raw(item.name.clone())];
    if !item.title.is_empty() {
        lines.push(Line::raw(item.title.clone()));
    }
    if let Some(same) = catalog.same_as_text(item) {
        lines.push(Line::raw(format!("Same as   {same}")));
    }
    if let Some(members) = catalog.groups().group_members(&item.id) {
        lines.push(Line::raw(format!("Duplicates: {}", members.len())));
        for m in &members {
            if let Some(it) = catalog.find(m) {
                lines.push(Line::styled(format!("  {} {}", it.id, it.name), Style::new().fg(Color::Gray)));
            } else {
                lines.push(Line::styled(format!("  {}", m), Style::new().fg(Color::Gray)));
            }
        }
    }
    lines.push(Line::raw(""));
    lines.push(heading("Properties"));
    lines.push(Line::raw(format!("Family    {}", item.family)));
    lines.push(Line::raw(format!("Length    {}", music_length(item.duration))));
    lines.push(Line::raw(format!("Plays     {}", if item.playable { "yes" } else { "no" })));
    lines.push(Line::raw(format!("File      {}", item.path)));
    lines.push(Line::raw(""));
    lines.push(heading("Description"));
    lines.push(Line::styled(item.detail.clone(), Style::new().fg(Color::Gray)));
    lines
}

/// The save progress, else the last message.
fn status_line(app: &App) -> Line<'static> {
    if let Some(save) = app.export.save() {
        let duration = save.duration();
        let percent = if duration > 0.0 { (save.rendered() / duration * 100.0) as u32 } else { 0 };
        Line::styled(format!("saving {}  {} / {}  ({percent}%)", save.id(), clock(save.rendered()), clock(duration)), Style::new().fg(Color::Yellow))
    } else if app.message.is_empty() {
        Line::raw("")
    } else {
        Line::styled(app.message.clone(), Style::new().fg(Color::Yellow))
    }
}

fn draw(frame: &mut Frame<'_>, app: &mut App) {
    let area = frame.area();
    let rows = screen_rows(area);
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints(if area.width < DETAILS_MIN_WIDTH { [Constraint::Percentage(100), Constraint::Length(0)] } else { [Constraint::Percentage(62), Constraint::Fill(1)] })
        .split(rows[1]);

    let header = Line::from(vec![
        Span::styled("♫ Breath of Fire III", Style::new().add_modifier(Modifier::BOLD)),
        Span::styled(format!("   ·   {} playable / {} items", app.browser.playable, app.browser.total()), Style::new().fg(DIM)),
    ]);
    if roomy(area) {
        frame.render_widget(Paragraph::new(header).block(Block::default().borders(Borders::ALL).border_style(Style::new().fg(ACCENT)).padding(Padding::horizontal(2))), rows[0]);
    } else {
        frame.render_widget(Paragraph::new(header), rows[0]);
    }
    let title = if app.browser.query.is_empty() && !app.typing {
        " Library ".to_string()
    } else {
        format!(" Search: {}{} · {} hits ", app.browser.query, if app.typing { "▏" } else { "" }, app.browser.rows().len())
    };
    let block = Block::default().borders(Borders::ALL).padding(padding(area)).title(title).border_style(Style::new().fg(if app.typing { Color::Yellow } else { ACCENT }));
    let width = block.inner(columns[0]).width as usize;
    let spaced = roomy(area);
    let items: Vec<ListItem<'_>> = app
        .browser
        .rows()
        .iter()
        .enumerate()
        .map(|(at, r)| {
            let line = row_line(app, r, width);
            // A blank line separates the type groups.
            if spaced && at > 0 && matches!(r, Row::MediaType { .. }) { ListItem::new(Text::from(vec![Line::raw(""), line])) } else { ListItem::new(line) }
        })
        .collect();
    let list = List::new(items).block(block).highlight_style(Style::new().bg(Color::Rgb(31, 52, 112)).fg(Color::White).add_modifier(Modifier::BOLD));
    frame.render_stateful_widget(list, columns[0], &mut app.state);
    if app.browser.rows().is_empty() {
        let inner = Block::default().borders(Borders::ALL).padding(padding(area)).inner(columns[0]);
        let message = if app.browser.query.is_empty() { "Nothing to list." } else { "No matches. Esc clears the search." };
        frame.render_widget(Paragraph::new(Line::styled(message, Style::new().fg(DIM))), inner);
    }

    let details = details_lines(app);
    if columns[1].width > 0 {
        let [text, levels] = split_details(columns[1], area);
        frame.render_widget(Paragraph::new(details).wrap(Wrap { trim: false }).block(Block::default().borders(Borders::ALL).padding(padding(area)).title(" Details ")), text);
        if levels.height > 0 {
            draw_levels(frame, app.meters, &mut app.spectrum, levels);
        }
    }

    draw_now_playing(frame, app, rows[2]);

    let help = help_line(area.width as usize);
    let status = status_line(app);
    frame.render_widget(Paragraph::new(status), rows[3]);
    frame.render_widget(Paragraph::new(help), rows[4]);

    if app.help {
        draw_help(frame, area, &app.global.exports());
    }
    if app.export.menu().is_some() {
        draw_export_menu(frame, app, area);
    }
}

/// The key help for the footer, fitted to `width`.
fn help_line(width: usize) -> Line<'static> {
    hints(
        &[
            ("↑↓", "move"),
            ("Enter", "play"),
            ("Space", "pause"),
            ("[ ]", "seek"),
            ("m", "loop"),
            ("n/N", "next/prev"),
            ("e", "export"),
            ("E", "folder"),
            ("/", "search"),
            ("a", "all items"),
            ("+-", "vol"),
            ("D", "dupes"),
            ("?", "help"),
            ("q", "quit"),
        ],
        2,
        width,
    )
}

/// A row of key badges with their actions. Entries drop from the end until the row fits `width`,
/// except the last `keep`, which always stay.
pub fn hints(entries: &[(&str, &str)], keep: usize, width: usize) -> Line<'static> {
    let cost = |(key, action): &(&str, &str)| key.chars().count() + action.chars().count() + 2;
    let split = entries.len().saturating_sub(keep);
    let tail: usize = entries[split..].iter().map(cost).sum();
    let mut used = tail;
    let mut shown = 0;
    for entry in &entries[..split] {
        if used + cost(entry) > width {
            break;
        }
        used += cost(entry);
        shown += 1;
    }
    let spans = entries[..shown].iter().chain(&entries[split..]).flat_map(|(name, action)| [key(name), Span::raw(format!(" {action} "))]);
    Line::from(spans.collect::<Vec<_>>())
}

/// Terminals narrower than this hide the details panel and give the list the whole width.
const DETAILS_MIN_WIDTH: u16 = 72;

/// Whether the terminal is big enough for the generous layout: wide padding, a bordered header,
/// a tall now-playing bar with the spectrum. Smaller terminals get the compact layout.
pub fn roomy(area: Rect) -> bool {
    area.height >= 30 && area.width >= 100
}

/// The padding inside panels: 2 cells at the sides and 1 above and below where there is room,
/// otherwise 1 cell at the sides.
pub fn padding(area: Rect) -> Padding {
    if roomy(area) { Padding::new(2, 2, 1, 1) } else { Padding::horizontal(1) }
}

/// Now-playing rows narrower than this show only the position, leaving the room to the title.
const FULL_TIME_MIN_WIDTH: u16 = 40;
/// Terminals shorter than this drop the header, keeping the rows for the list and the playbar.
const HEADER_MIN_HEIGHT: u16 = 16;
/// Terminals shorter than this drop the message and key help rows, keeping the now-playing bar.
const FOOTER_MIN_HEIGHT: u16 = 8;
/// A list shorter than this (its border and one row) is left out.
const LIST_MIN_HEIGHT: u16 = 3;

/// Whether the compact layout shows the levels and spectrum under the details: the details
/// column is shown and tall enough. Otherwise the now-playing bar grows to hold them.
fn levels_beside(area: Rect) -> bool {
    !roomy(area) && area.width >= DETAILS_MIN_WIDTH && area.height >= 24
}

/// The browser's vertical split, top to bottom: the header (3 rows with a border, 1 when compact,
/// none when short), the list and details taking the remaining height (none when too short), the
/// now-playing bar, a row for messages and a row for the key help (none when very short). The
/// now-playing bar takes about 30% of the height when roomy; when compact it has 5 rows, plus a
/// few spectrum rows when the details column does not show the levels and the terminal has the
/// height. Each part has its own rows, so none hides another.
pub fn screen_rows(area: Rect) -> [Rect; 5] {
    let height = area.height;
    let header = if roomy(area) {
        3
    } else if height >= HEADER_MIN_HEIGHT {
        1
    } else {
        0
    };
    let footer = u16::from(height >= FOOTER_MIN_HEIGHT);
    let playbar = if roomy(area) {
        (height * 3 / 10).max(10)
    } else if !levels_beside(area) && height >= 18 {
        5 + (height / 5).clamp(2, 6)
    } else {
        5
    };
    let list = height.saturating_sub(header + playbar + 2 * footer);
    let list = if list >= LIST_MIN_HEIGHT { list } else { 0 };
    Layout::vertical([header, list, playbar, footer, footer].map(Constraint::Length)).flex(Flex::Start).areas(area)
}

/// Split the details column: the text above and, when [`levels_beside`] holds, the levels and
/// spectrum below. Otherwise the now-playing bar shows them.
pub fn split_details(area: Rect, full: Rect) -> [Rect; 2] {
    let levels = if levels_beside(full) { (area.height / 3).clamp(7, 16) } else { 0 };
    Layout::vertical([Constraint::Min(5), Constraint::Length(levels)]).areas(area)
}

/// A popup centered in `area`: `percent` of its width between `min` and `max` cells, `height` rows,
/// both limited to the area.
pub fn popup(area: Rect, percent: u16, min: u16, max: u16, height: u16) -> Rect {
    let width = (area.width * percent / 100).clamp(min, max).min(area.width);
    let height = height.min(area.height);
    Rect { x: area.x + (area.width - width) / 2, y: area.y + (area.height - height) / 2, width, height }
}

pub fn key(text: &str) -> Span<'static> {
    Span::styled(text.to_string(), Style::new().fg(Color::Black).bg(ACCENT))
}

fn draw_now_playing(frame: &mut Frame<'_>, app: &mut App, area: Rect) {
    let now = app.current.filter(|_| app.deck.is_loaded()).map(|index| {
        let item = app.item(index);
        let label = match item.title.as_str() {
            "" => item.name.clone(),
            title => format!("{title} · {}", item.name),
        };
        (item.id.clone(), label)
    });
    draw_playbar(frame, &app.deck, now, app.looping, app.meters, &mut app.spectrum, area);
}

/// The now-playing bar shared by the library browser and the extract browser: the title (bold)
/// with the time at the right, a progress gauge, the loop and volume state, and, when it has the
/// rows, the level meters and the spectrum across the full width. `now` is the id and label of
/// what plays (None: nothing). It always has the same rows, so the layout does not jump.
pub fn draw_playbar(frame: &mut Frame<'_>, deck: &Deck, now: Option<(String, String)>, looping: bool, meters: (f32, f32), spectrum: &mut Spectrum, area: Rect) {
    let full = frame.area();
    let block = Block::default().borders(Borders::ALL).padding(padding(full)).title(" ♪ Now playing ");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let thick = if roomy(full) { 2 } else { 1 };
    let rows = Layout::vertical([Constraint::Length(1), Constraint::Length(thick), Constraint::Length(1), Constraint::Min(0)]).split(inner);

    let (pos, dur) = if now.is_some() { deck.times() } else { (0.0, 0.0) };
    let time = if rows[0].width >= FULL_TIME_MIN_WIDTH { format!("{} / {}", clock(pos), clock(dur)) } else { clock(pos) };
    let [left, right] = Layout::horizontal([Constraint::Fill(1), Constraint::Length(time.chars().count() as u16)]).spacing(1).areas(rows[0]);
    let title = match &now {
        Some((id, label)) => {
            let state = if deck.paused() { "❚❚ " } else { "▶ " };
            let media_type = format!("   {}", id.split([':', '/']).next().unwrap_or(""));
            let room = usize::from(left.width).saturating_sub(state.chars().count());
            let fits = label.chars().count() + media_type.chars().count() <= room;
            Line::from(vec![
                Span::styled(state, Style::new().fg(Color::Green)),
                Span::styled(head_fit(label.clone(), room), Style::new().add_modifier(Modifier::BOLD)),
                Span::styled(if fits { media_type } else { String::new() }, Style::new().fg(DIM)),
            ])
        }
        None => Line::styled("Nothing playing", Style::new().fg(DIM)),
    };
    frame.render_widget(Paragraph::new(title), left);
    frame.render_widget(Paragraph::new(Line::styled(time, Style::new().add_modifier(Modifier::BOLD))), right);

    let ratio = if dur > 0.0 { (pos / dur).clamp(0.0, 1.0) } else { 0.0 };
    let window = deck.loop_window().filter(|_| looping && dur > 0.0).map(|(a, b)| ((a / dur).clamp(0.0, 1.0), (b / dur).clamp(0.0, 1.0)));
    let bar = progress_line(rows[1].width as usize, ratio, window);
    frame.render_widget(Paragraph::new(vec![bar; usize::from(rows[1].height)]), rows[1]);

    let volume = if deck.muted() { Span::styled("muted", Style::new().fg(Color::Yellow)) } else { Span::styled(format!("vol {:>3}%", (deck.volume() * 100.0) as u32), Style::new().fg(DIM)) };
    let loop_text = match (now.is_some(), deck.loop_window()) {
        (true, Some((a, b))) => format!("loop window {} - {}", clock(a), clock(b)),
        (true, None) => "no loop window".to_string(),
        (false, _) => format!("output: {}", deck.device),
    };
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(if looping { "⟳ loop on   " } else { "  loop off  " }, Style::new().fg(if looping { Color::Yellow } else { DIM })),
            volume,
            Span::styled(format!("   {loop_text}"), Style::new().fg(DIM)),
        ])),
        rows[2],
    );

    if rows[3].height >= 2 {
        let [meter_area, bars] = Layout::horizontal([Constraint::Length(16), Constraint::Fill(1)]).spacing(2).areas(rows[3]);
        draw_meters(frame, meters, meter_area);
        draw_spectrum(frame, spectrum, bars);
    }
}

/// A theme color as a terminal color: the exact color where the terminal shows 24-bit color
/// (`COLORTERM` is `truecolor` or `24bit`), else the nearest of the 256-color cube.
fn themed(rgb: u32) -> Color {
    static TRUECOLOR: OnceLock<bool> = OnceLock::new();
    let truecolor = *TRUECOLOR.get_or_init(|| std::env::var("COLORTERM").is_ok_and(|value| matches!(value.as_str(), "truecolor" | "24bit")));
    if truecolor {
        let [_, r, g, b] = rgb.to_be_bytes();
        Color::Rgb(r, g, b)
    } else {
        cube(rgb)
    }
}

/// The nearest color of the 256-color palette's 6×6×6 cube, whose channel steps are 0, 95, 135,
/// 175, 215 and 255.
fn cube(rgb: u32) -> Color {
    let level = |shift: u32| match (rgb >> shift) & 0xff {
        0..48 => 0,
        48..115 => 1,
        channel => (channel - 35) / 40,
    };
    Color::Indexed((16 + 36 * level(16) + 6 * level(8) + level(0)) as u8)
}

/// One row of the progress bar, `width` cells wide: the played part in the accent with a
/// sub-cell edge, and, for a loop `window` (fractions of the track), a shaded span with thin
/// markers at its start and end. The markers and the span show over the played part.
fn progress_line(width: usize, ratio: f64, window: Option<(f64, f64)>) -> Line<'static> {
    const EIGHTHS: [char; 7] = ['▏', '▎', '▍', '▌', '▋', '▊', '▉'];
    let band = themed(theme::LOOP_BAND);
    let band_played = themed(theme::LOOP_BAND_PLAYED);
    let cells = width as f64;
    let filled = ratio.clamp(0.0, 1.0) * cells;
    let edges = window.map(|(a, b)| {
        let start = ((a * cells) as usize).min(width.saturating_sub(1));
        let end = ((b * cells).ceil() as usize).clamp(start + 1, width.max(1)) - 1;
        (start, end)
    });
    let spans: Vec<Span<'static>> = (0..width)
        .map(|cell| {
            let inside = edges.is_some_and(|(start, end)| (start..=end).contains(&cell));
            let covered = (filled - cell as f64).clamp(0.0, 1.0);
            let played = covered >= 1.0;
            let ground = match (inside, played) {
                (true, true) => band_played,
                (true, false) => band,
                (false, _) => Color::Black,
            };
            let is_edge = edges.is_some_and(|(start, end)| cell == start || cell == end);
            if is_edge {
                let glyph = if edges.is_some_and(|(start, _)| cell == start) { "▏" } else { "▕" };
                let mark = themed(if covered > 0.0 { theme::LOOP_MARK_PLAYED } else { theme::LOOP_MARK });
                Span::styled(glyph, Style::new().fg(mark).bg(ground).add_modifier(Modifier::BOLD))
            } else if played {
                Span::styled("█", Style::new().fg(if inside { band_played } else { ACCENT }).bg(ground))
            } else if covered > 0.0 {
                let step = ((covered * 8.0) as usize).clamp(1, 7) - 1;
                Span::styled(EIGHTHS[step].to_string(), Style::new().fg(ACCENT).bg(ground))
            } else {
                Span::styled(" ", Style::new().bg(ground))
            }
        })
        .collect();
    Line::from(spans)
}

/// The L and R level meters, one row each: the channel name, then the bar.
fn draw_meters(frame: &mut Frame<'_>, meters: (f32, f32), area: Rect) {
    let rows = Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).split(area);
    for (area, level, name) in [(rows[0], meters.0, "L"), (rows[1], meters.1, "R")] {
        let color = if level > 0.9 {
            Color::LightRed
        } else if level > 0.6 {
            Color::Yellow
        } else {
            Color::Green
        };
        let [label, bar] = Layout::horizontal([Constraint::Length(2), Constraint::Fill(1)]).areas(area);
        frame.render_widget(Paragraph::new(Line::styled(name, Style::new().fg(DIM))), label);
        frame.render_widget(Gauge::default().ratio(f64::from(level.clamp(0.0, 1.0))).label("").gauge_style(Style::new().fg(color)), bar);
    }
}

/// The level meters and the spectrum in a bordered block: the compact layout's visualizer.
pub fn draw_levels(frame: &mut Frame<'_>, meters: (f32, f32), spectrum: &mut Spectrum, area: Rect) {
    let block = Block::default().borders(Borders::ALL).padding(Padding::horizontal(1)).title(" Levels ");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let rows = Layout::vertical([Constraint::Length(2), Constraint::Min(1)]).split(inner);
    draw_meters(frame, meters, rows[0]);
    draw_spectrum(frame, spectrum, rows[1]);
}

/// The spectrum, one band per column: bars of eighth blocks colored by height and tinted by the
/// music, with a cap above each bar.
fn draw_spectrum(frame: &mut Frame<'_>, spectrum: &mut Spectrum, area: Rect) {
    const BLOCKS: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    /// Caps below this level are not drawn, so silence shows no stray marks.
    const CAP_MIN: f32 = 0.02;
    let tint = spectrum.tint;
    let rows = usize::from(area.height);
    let eighths = |level: f32| (level * (rows * 8) as f32).round() as usize;
    spectrum.resize(usize::from(area.width));
    let buffer = frame.buffer_mut();
    for (x, (&level, &cap)) in (area.left()..).zip(spectrum.levels.iter().zip(&spectrum.caps)) {
        let (fill, cap_row) = (eighths(level), eighths(cap).saturating_sub(1) / 8);
        for (row, y) in (area.top()..area.bottom()).rev().enumerate() {
            let fill = fill.saturating_sub(row * 8).min(8);
            let cell = &mut buffer[(x, y)];
            if fill == 0 && row == cap_row && cap > CAP_MIN {
                cell.set_char('▔').set_fg(themed(theme::SPECTRUM_PEAK));
            } else {
                cell.set_char(BLOCKS[fill]).set_fg(themed(tint.apply(theme::spectrum_at((row as f32 + 0.5) / rows as f32))));
            }
        }
    }
}

/// `text` cut to `width` columns with an ellipsis at the end where it is longer.
fn head_fit(text: String, width: usize) -> String {
    if text.chars().count() <= width { text } else { text.chars().take(width.saturating_sub(1)).chain(['…']).collect() }
}

/// The longest `text` that fits `width` columns: a long path keeps its end.
fn tail_fit(text: &str, width: usize) -> String {
    let count = text.chars().count();
    if count <= width {
        return text.to_string();
    }
    format!("…{}", text.chars().skip(count - width + 1).collect::<String>())
}

/// A popup as wide as its longest line plus the border and padding, centered in `area`.
fn popup_for(area: Rect, lines: &[Line<'_>]) -> Rect {
    let widest = lines.iter().map(Line::width).max().unwrap_or(0) as u16;
    let width = (widest + 6).max(40);
    popup(area, 100, width, width, lines.len() as u16 + 4)
}

fn draw_help(frame: &mut Frame<'_>, area: Rect, export_dir: &std::path::Path) {
    let folder = tail_fit(&export_dir.display().to_string(), 44);
    let mut lines: Vec<Line<'static>> = HELP.iter().map(|(keys, what)| Line::raw(format!("{keys:<16} {what}"))).collect();
    lines.push(Line::raw(format!("{:<16} {folder}", "Folder (E)")));
    let rect = popup_for(area, &lines);
    frame.render_widget(Clear, rect);
    frame.render_widget(Paragraph::new(lines).block(Block::default().borders(Borders::ALL).padding(Padding::uniform(1)).title(" Keys ")), rect);
}

/// The export menu: the item's name, the export folder and one row per format
/// it supports, with the file each row writes.
fn draw_export_menu(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let Some(menu) = app.export.menu() else { return };
    let item = app.item(menu.item);
    let mut lines = vec![
        Line::styled(
            match item.title.as_str() {
                "" => item.name.clone(),
                title => format!("{title} · {}", item.name),
            },
            Style::new().add_modifier(Modifier::BOLD),
        ),
        Line::raw(format!("Folder  {}", tail_fit(&absolute(&app.global.exports()).display().to_string(), 52))),
        Line::raw(format!("Loops   {}   [ ] change, 1 = one play", menu.loops.map_or_else(|| "auto (intro + 1 loop)".to_string(), |loops| loops.to_string()))),
        Line::raw(format!("Ogg     {}   - + change", menu.quality.label())),
        Line::raw(""),
    ];
    for (index, (format, path)) in menu.rows.iter().enumerate() {
        let selected = index == menu.selected;
        let name = path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned());
        lines.push(Line::from(vec![
            Span::styled(if selected { "> " } else { "  " }, Style::new().fg(ACCENT)),
            Span::styled(format!("{:<19}", format.label()), Style::new().fg(if selected { ACCENT } else { DIM })),
            Span::raw(name),
        ]));
    }
    lines.push(Line::raw(""));
    lines.push(Line::styled("Enter save   ↑↓ choose   [ ] loops   - + quality   Esc close", Style::new().fg(DIM)));
    let rect = popup_for(area, &lines);
    frame.render_widget(Clear, rect);
    frame.render_widget(Paragraph::new(lines).block(Block::default().borders(Borders::ALL).padding(Padding::uniform(1)).title(" Export ")), rect);
}

/// Run the browser until the user quits.
pub fn run(global: &Global, naming: &dyn Naming) -> Result<ExitCode, String> {
    let mut global = global.clone();
    let library = loop {
        match open_library(&global, naming) {
            Ok(library) => break library,
            Err(error) => match super::pick::pick_data(&error)? {
                Some(path) => global.dir = Some(path),
                None => return Ok(ExitCode::SUCCESS),
            },
        }
    };
    let mut app = App::new(library, &global);
    let mut terminal = ratatui::init();
    let result = (|| -> std::io::Result<()> {
        // Frames are paced from the last draw, so input waits at most until the next frame is due
        // and a key press draws at once. Idle, the loop wakes four times a second.
        while !app.quit {
            let drawn = Instant::now();
            terminal.draw(|f| draw(f, &mut app))?;
            let frame = if app.animating() { FRAME } else { IDLE_FRAME };
            // Wait for the next frame or a key, then take every event already queued before the
            // next draw, so held keys never fall behind. A resize draws at once.
            let mut wait = frame.saturating_sub(drawn.elapsed());
            while !app.quit && !app.choose_folder && event::poll(wait)? {
                wait = match event::read()? {
                    Event::Key(key) => {
                        app.message.clear();
                        app.on_key(key);
                        Duration::ZERO
                    }
                    Event::Resize(..) => Duration::ZERO,
                    _ => frame.saturating_sub(drawn.elapsed()),
                };
            }
            if std::mem::take(&mut app.choose_folder) {
                let start = absolute(&app.global.export_dir);
                if let Some(dir) = super::pick::pick_folder(&mut terminal, "Choose the folder exports are written into.", &start).map_err(std::io::Error::other)? {
                    app.global.export_dir = dir;
                }
            }
            app.tick();
        }
        Ok(())
    })();
    ratatui::restore();
    result.map_err(|e| e.to_string())?;
    Ok(ExitCode::SUCCESS)
}
