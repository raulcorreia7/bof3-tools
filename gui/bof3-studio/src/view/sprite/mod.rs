//! A character sprites as the game shows it (`bof3_formats::sprite`, `wiki: formats/character`): each section's
//! animations played at the game's tick, every frame stitched through the VRAM model, the frame sheet
//! the cells cut from, and the palettes.
//!
//! The frame is drawn from a [`Stage`]: the sheet and the palette written into VRAM where the character sprites'
//! reader puts them, then read back through the texture page and CLUT the draw sets. The palette is
//! the one the reader loads when the reader is traced ([`Reader::palette`]); otherwise the frame is
//! drawn in grey by texel index and the palettes are listed as a ranked suggestion that the user
//! applies. A pixel whose colour the staged palette does not give is drawn in the marker colour, and
//! cell texels outside the sheet are counted, not guessed.
//!
//! A palette edit writes the colour in place; an imported sprite sheet rewrites the section. Both go
//! back through `bof3_assets::sprites`, so an unchanged sprites keeps its stored bytes and an LZ77
//! entry is packed again only when it changed.

mod palette;
mod playback;
mod sheet;

use std::cell::Cell as Shared;
use std::path::PathBuf;
use std::rc::Rc;

use bof3_assets::sprites::{self, SpriteSizes};
use bof3_emi::replay::Vram;
use bof3_formats::sprite::{self as format, Animation, CharacterSprites, Placement, Playback, Player, Reader, Section, Stage};
use gpui::{AnyElement, Bounds as Area, Context, Pixels, div, prelude::*, px};

use self::playback::Clock;
use super::Entry;
use super::palette::Sliders;
use crate::app::Editor;
use crate::theme::{MUTED, color};
use crate::widgets::{GAP, mono, muted, selectable, separator, tab};

/// The executable in the disc folder that holds `g_SpriteSizes`.
pub(super) const EXECUTABLE: &str = "SLUS_004.22";
const ZOOM_DEFAULT: u32 = 3;
/// The width of the animation list.
pub(super) const LIST_WIDTH: f32 = 330.0;

/// A palette the frame is drawn with.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Colours {
    /// Palette `n` of the section.
    Palette(usize),
    /// Grey by texel index, for a reader whose palette is not traced.
    Grey,
}

/// The sprites of the shown entry, decoded once per entry and project revision.
struct Loaded {
    key: (String, usize, u64),
    sprites: Result<CharacterSprites, String>,
    reader: Reader,
}

/// The sheet and palette staged into VRAM, once per section, sheet and palette.
pub(super) struct Staged {
    pub(super) key: (usize, usize, usize),
    pub(super) stage: Stage,
}

pub struct State {
    pub(super) section: usize,
    pub(super) animation: usize,
    /// The palette the user picked; `None` draws with the reader's palette, or grey without one.
    pub(super) palette: Option<usize>,
    pub(super) mirror: bool,
    pub(super) outlines: bool,
    pub(super) zoom: u32,
    pub(super) zoom_slider: Rc<Shared<Area<Pixels>>>,
    pub(super) playback: Playback,
    /// The stream state of the shown animation, and the section and animation it plays.
    pub(super) player: Option<(usize, usize, Player)>,
    /// Set while the animation plays.
    clock: Option<Clock>,
    /// Counts plays, so a timer of an earlier play stops.
    pub(super) generation: u64,
    /// The colour the picker edits: a palette of the section and a colour of it.
    pub(super) colour: (usize, usize),
    pub(super) sliders: Sliders,
    loaded: Option<Rc<Loaded>>,
    pub(super) staged: Option<Rc<Staged>>,
    /// `g_SpriteSizes`, read once per disc folder.
    sizes: Option<(PathBuf, Result<SpriteSizes, String>)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            section: 0,
            animation: 0,
            palette: None,
            mirror: false,
            outlines: true,
            zoom: ZOOM_DEFAULT,
            zoom_slider: Rc::default(),
            playback: Playback::default(),
            player: None,
            clock: None,
            generation: 0,
            colour: (0, 0),
            sliders: Sliders::default(),
            loaded: None,
            staged: None,
            sizes: None,
        }
    }
}

impl State {
    /// The sprites, when it decodes.
    fn sprites(&self) -> Option<&CharacterSprites> {
        self.loaded.as_ref()?.sprites.as_ref().ok()
    }

    /// The shown section.
    fn section(&self) -> Option<&Section> {
        self.sprites()?.sections.get(self.section)
    }

    /// The shown animation.
    pub(super) fn animation(&self) -> Option<&Animation> {
        self.section()?.animations.get(self.animation)
    }

    pub(super) fn sizes(&self) -> Option<&SpriteSizes> {
        self.sizes.as_ref()?.1.as_ref().ok()
    }

    /// The palette the frame is drawn with: the user's pick, else the reader's, else grey.
    pub(super) fn colours(&self) -> Colours {
        let reader = self.loaded.as_ref().map_or(Reader::Unknown, |loaded| loaded.reader);
        match self.palette.or(reader.palette()) {
            Some(palette) => Colours::Palette(palette),
            None => Colours::Grey,
        }
    }

    /// What the view shows, in one line, once it is drawn.
    #[cfg(all(test, feature = "gpui-test"))]
    pub fn summary(&self) -> Option<String> {
        let section = self.section()?;
        let player = self.player()?;
        Some(format!("section {} of {}, animation {} of {}, frame {}, tick {}", self.section, self.sprites()?.sections.len(), self.animation, section.animations.len(), player.frame(), player.ticks()))
    }
}

/// Decodes the shown sprites, reads `g_SpriteSizes` and stages the shown sheet and palette, each when what
/// it reads changed.
pub fn prepare(editor: &mut Editor) {
    let Some(entry) = editor.current() else { return };
    let Some(project) = editor.project.as_ref() else { return };
    let key = (entry.archive.path.0.clone(), entry.index, project.revision());
    let disc = project.disc.clone();
    let fresh = editor.views.sprite.loaded.as_ref().is_none_or(|loaded| loaded.key != key).then(|| {
        let sprites = sprites::unpack(entry.payload()).and_then(|(_, bytes)| Ok(format::decode(&bytes)?)).map_err(|error| error.to_string());
        let reader = Reader::of(&key.0);
        Rc::new(Loaded { key, sprites, reader })
    });
    let state = &mut editor.views.sprite;

    if let Some(fresh) = fresh {
        let same_entry = state.loaded.as_ref().is_some_and(|loaded| (&loaded.key.0, loaded.key.1) == (&fresh.key.0, fresh.key.1));
        if !same_entry {
            *state = State { sizes: state.sizes.take(), ..State::default() };
        }
        state.loaded = Some(fresh);
        state.staged = None;
    }
    if let Some(disc) = disc
        && state.sizes.as_ref().is_none_or(|(folder, _)| *folder != disc)
    {
        let sizes = std::fs::read(disc.join(EXECUTABLE)).map_err(|error| format!("{EXECUTABLE}: {error}")).and_then(|exe| sprites::sprite_sizes(&exe).map_err(|error| error.to_string()));
        state.sizes = Some((disc, sizes));
    }

    let Some(loaded) = state.loaded.clone() else { return };
    let Some(section) = loaded.sprites.as_ref().ok().and_then(|sprites| sprites.sections.get(state.section)) else {
        return;
    };
    state.animation = state.animation.min(section.animations.len().saturating_sub(1));
    if state.palette.is_some_and(|palette| palette >= section.palettes.len()) {
        state.palette = None;
    }
    if state.player().is_none() {
        state.restart();
    }
    let palette = match state.colours() {
        Colours::Palette(palette) => palette,
        // Grey still stages a palette, so the stage knows which CLUT words are the character sprites'.
        Colours::Grey => 0,
    };
    let (Some(sheet), Some(colours)) = (section.image_of(state.animation), section.palettes.get(palette)) else {
        state.staged = None;
        return;
    };
    let staged_key = (state.section, sheet, palette);
    if state.staged.as_ref().is_none_or(|staged| staged.key != staged_key) {
        let stage = Stage::new(Vram::new(), (sheet, &section.images[sheet]), (palette, colours), Placement::default());
        state.staged = Some(Rc::new(Staged { key: staged_key, stage }));
    }
}

pub fn show(editor: &Editor, entry: &Entry<'_>, cx: &mut Context<Editor>) -> AnyElement {
    let state = &editor.views.sprite;
    let Some(loaded) = state.loaded.as_ref() else { return muted("Reading the sprites…").into_any_element() };
    let sprites = match &loaded.sprites {
        Ok(sprites) => sprites,
        Err(error) => return muted(format!("Not a character sprites: {error}")).into_any_element(),
    };
    let Some(section) = sprites.sections.get(state.section) else {
        return muted("The sprites has no sections.").into_any_element();
    };

    let mut sections = div().flex().flex_wrap().items_center().gap(px(GAP)).child("Section");
    for number in 0..sprites.sections.len() {
        sections = sections.child(tab(("section", number), number.to_string(), number == state.section).on_click(cx.listener(move |editor, _, _, cx| {
            let state = &mut editor.views.sprite;
            (state.section, state.animation, state.colour, state.clock) = (number, 0, (0, 0), None);
            cx.notify();
        })));
    }
    sections = sections.child(separator(true)).child(muted(reader_note(loaded.reader)));

    let body = div().flex().flex_1().min_h_0().gap(px(GAP)).child(animation_list(state, section, cx)).child(separator(true)).child(player_panel(editor, entry, section, cx));
    div().flex().flex_col().flex_1().min_h_0().gap(px(GAP)).child(sections).child(palette::palette_line(state, section, loaded.reader, cx)).child(separator(false)).child(body).into_any_element()
}

/// What the reader of the sprites proves.
fn reader_note(reader: Reader) -> String {
    match reader {
        Reader::Field => "Party sprites: Party_LoadMemberSprite places it and loads palette 0; func_8019C664 loads the leader's palette 1.".into(),
        Reader::Battle => "Battle sprites: Battle_LoadPartySprites streams it and Party_BuildBattlers places it through \
                           Party_LoadMemberSprite, palette 0; the battle slot moves it in VRAM, not its colours."
            .into(),
        Reader::Form => "Form sprites: Battle_StartCharacterLoad streams it and func_801E7634 loads palette 0.".into(),
        Reader::Camp => "Camp menu sprites: func_801E3EC4 places it through Party_LoadMemberSprite, palette 0.".into(),
        Reader::Unknown => "No traced loader reads this archive; drawn with the field placement.".into(),
    }
}

/// Every animation of the section, with its sheet, frames, steps, loop point and the records that play it.
fn animation_list(state: &State, section: &Section, cx: &mut Context<Editor>) -> impl IntoElement {
    let mut list = div().id("sprite-animations").flex().flex_col().w(px(LIST_WIDTH)).flex_none().overflow_y_scroll();
    for (index, animation) in section.animations.iter().enumerate() {
        let records: Vec<String> = section.records.iter().enumerate().filter(|(_, record)| usize::from(record.animation) == index).map(|(record, _)| record.to_string()).collect();
        let sheet = section.image_of(index).map_or("no record plays it".to_string(), |sheet| format!("sheet {sheet}"));
        let looping = animation.loop_to().map_or(String::new(), |to| format!(", loops to {to}"));
        let records = if records.is_empty() { String::new() } else { format!(", records {}", records.join(" ")) };
        let line = format!("{index:>3}  {sheet}, {} frames, {} steps{looping}{records}", animation.frames.len(), animation.steps.len());
        list = list.child(selectable(("animation", index), index == state.animation).child(mono(line)).on_click(cx.listener(move |editor, _, _, cx| {
            editor.views.sprite.animation = index;
            editor.views.sprite.clock = None;
            cx.notify();
        })));
    }
    list
}

/// The transport, the readout, the frame and sheet, the steps and the palette editor.
fn player_panel(editor: &Editor, entry: &Entry<'_>, section: &Section, cx: &mut Context<Editor>) -> impl IntoElement {
    let state = &editor.views.sprite;
    let mut panel = div().id("sprite-player").flex().flex_col().flex_1().min_w_0().gap(px(GAP)).overflow_y_scroll().child(playback::transport(state, entry, cx));

    let sizes = match &state.sizes {
        Some((_, Ok(sizes))) => Some(*sizes),
        Some((_, Err(error))) => {
            panel = panel.child(muted(format!("Frames are not drawn: g_SpriteSizes does not read ({error}).")));
            None
        }
        None => None,
    };
    let animation = section.animations.get(state.animation);
    let player = state.player();
    if let (Some(animation), Some(player)) = (animation, player) {
        panel = panel.child(mono(playback::readout(animation, player)).text_color(color(MUTED)));
    }
    if let (Some(sizes), Some(animation), Some(player)) = (sizes, animation, player) {
        panel = panel.child(sheet::stage_view(state, section, animation, player, &sizes));
    }
    if let Some(animation) = animation {
        panel = panel.child(playback::step_list(animation, player, cx));
    }
    panel.child(separator(false)).child(palette::palette_editor(state, section, entry, cx))
}
