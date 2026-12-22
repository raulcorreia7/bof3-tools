//! An area in 3D, as the field renderer draws it, with the field data laid over it and edited in
//! place.
//!
//! The view reads the map bundle and its siblings (the battle grid, the area program's setup stream,
//! the scene table and the encounter block), the executable's field tables (`SLUS_004.22`) and the
//! VRAM of the area's own scene ([`model::Area::read`]). It builds a renderer scene
//! ([`layers::scene`]) and draws it offscreen with `psx_render` (OpenGL ES when a context opens,
//! else the software path), then paints the frame as one image (`docs/adr/0003-area-3d-rendering.md`).
//!
//! Every edit writes a whole new payload through [`Editor::rewrite_entry`], so it is one undo step and
//! saves like any other edit; a drag that paints or moves is one step from press to release.

mod camera;
mod edit;
mod gltf_io;
mod inspect;
mod layers;
mod model;

use std::cell::{Cell as Shared, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use bof3_emi::replay::scenes;
use bof3_formats::field::GAME_CODE;
use bof3_formats::map::draw::{Face, TileField};
use gpui::{AnyElement, Bounds, Context, Corners, Div, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, RenderImage, ScrollWheelEvent, canvas, div, prelude::*, px};
use psx_render::{Backend, Camera, Renderer, Scene};

use self::camera::{CameraPreset, View};
use self::edit::Drag;
pub use self::edit::field_changed;
use self::layers::{Hit, Layers};
use self::model::{Area, Sources};
use super::scene::Replayed;
use super::{Entry, Field, input};
use crate::app::Editor;
use crate::project::{ArchivePath, Project};
use crate::schema;
use crate::theme::{MUTED, color};
use crate::widgets::{GAP, GAP_SMALL, button, checkbox, mono, muted, separator, tab};

/// The executable the field tables are read from, in the disc folder.
const EXECUTABLE: &str = "SLUS_004.22";
/// The frame drawn before the view knows its size, and the largest it draws.
const FIRST_FRAME: (usize, usize) = (640, 480);
const LARGEST_FRAME: usize = 1600;

/// What a press on the view does.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Tool {
    /// Picks what is under the pointer; a drag turns the free camera.
    #[default]
    Select,
    /// Writes the code ink to each cell the drag passes.
    PaintCode,
    /// Writes the battle ink to each cell the drag passes.
    PaintBattle,
    /// Raises or lowers each cell the drag passes by one height step.
    Raise,
    Lower,
    /// Drags an actor from cell to cell.
    Move,
}

impl Tool {
    const ALL: [Tool; 6] = [Tool::Select, Tool::PaintCode, Tool::PaintBattle, Tool::Raise, Tool::Lower, Tool::Move];

    fn label(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::PaintCode => "Paint code",
            Tool::PaintBattle => "Paint battle",
            Tool::Raise => "Raise",
            Tool::Lower => "Lower",
            Tool::Move => "Move actor",
        }
    }
}

/// A value of the area view a field edits.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Part {
    /// A corner height, the byte code or the battle value of the picked cell.
    Corner(usize),
    Code,
    Battle,
    /// A field of the picked face's descriptor.
    Tile(TileField),
    /// The picked actor's position in cells (`3.5` is half a cell on), facing and scene id.
    ActorX,
    ActorY,
    Facing,
    Scene,
    /// An enemy slot (`0` to `7`) or the rate (`8`) of an encounter row.
    Encounter {
        row: usize,
        slot: usize,
    },
    /// What the paint tools write.
    CodeInk,
    BattleInk,
}

/// What is picked: a face of a cell, or an actor. A face outlives the rebuild an edit causes, where a
/// quad index would not.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Target {
    Face { cell: usize, face: Face },
    Actor(usize),
}

/// The area the view read, and what it was read from.
struct Read {
    key: (String, usize, u64),
    area: Result<Rc<Area>, String>,
}

/// The frame on screen and what it was drawn from.
struct Drawn {
    key: DrawKey,
    image: Arc<RenderImage>,
    scene: Rc<Scene>,
    camera: Camera,
    size: (usize, usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct DrawKey {
    revision: u64,
    view: View,
    layers: Layers,
    picked: Option<Hit>,
    size: (usize, usize),
    software: bool,
}

pub struct State {
    /// The archive and entry the camera and pick belong to.
    owner: Option<(String, usize)>,
    view: Option<View>,
    camera_preset: CameraPreset,
    layers: Layers,
    tool: Tool,
    code_ink: u8,
    battle_ink: u8,
    picked: Option<Target>,
    hover: Option<Hit>,
    drag: Option<Drag>,
    /// Draw with the software path even when OpenGL ES is there.
    software: bool,
    renderer: Option<Renderer>,
    read: Option<Read>,
    drawn: Option<Drawn>,
    /// Frames no longer shown, which the next paint drops from the window's atlas.
    retired: Rc<RefCell<Vec<Arc<RenderImage>>>>,
    bounds: Rc<Shared<Bounds<Pixels>>>,
    sources: Cache,
}

impl Default for State {
    fn default() -> Self {
        Self {
            owner: None,
            view: None,
            camera_preset: CameraPreset::Free,
            layers: Layers::default(),
            tool: Tool::Select,
            code_ink: 0,
            battle_ink: 0,
            picked: None,
            hover: None,
            drag: None,
            software: false,
            renderer: None,
            read: None,
            drawn: None,
            retired: Rc::default(),
            bounds: Rc::default(),
            sources: Cache::default(),
        }
    }
}

/// What the view reads once and keeps: the executable, and the last scene replay with the revision
/// it holds for.
#[derive(Default)]
pub struct Cache {
    exe: Option<Option<Rc<Vec<u8>>>>,
    replay: Option<(Rc<Replayed>, u64)>,
}

impl State {
    /// What the shown area read, for the tests.
    #[cfg(all(test, feature = "gpui-test"))]
    pub fn summary(&self) -> Option<String> {
        let read = self.read.as_ref()?;
        Some(match &read.area {
            Ok(area) => summary(area),
            Err(error) => error.clone(),
        })
    }

    /// The size of the drawn frame, for the tests.
    #[cfg(all(test, feature = "gpui-test"))]
    pub fn drawn(&self) -> Option<(usize, usize)> {
        self.drawn.as_ref().map(|drawn| drawn.size)
    }
}

/// Reads area entry `index` of `archive` with every source beside it.
pub fn read_area(project: &mut Project, archive: &ArchivePath, index: usize, cache: &mut Cache) -> Result<Area, String> {
    let scene = scenes::home(&archive.0);
    let replayed = match (&scene, &cache.replay) {
        (Some(scene), Some((replayed, revision))) if replayed.scene == *scene && *revision == project.revision() => Some(Rc::clone(replayed)),
        (Some(scene), _) => Some(super::scene::replay(project, scene)),
        (None, _) => None,
    };
    if let Some(replayed) = &replayed {
        cache.replay = Some((Rc::clone(replayed), project.revision()));
    }
    let exe = cache.exe.get_or_insert_with(|| project.disc.as_deref().and_then(read_exe)).clone();
    let game = project.load(&ArchivePath(schema::GAME.into())).ok();
    let loaded = project.load(archive)?;

    let project = &*project;
    let entries: Vec<(u32, &[u8])> = (0..loaded.entries().len()).map(|entry| (project.load_arg(&loaded, entry), project.payload(&loaded, entry))).collect();
    let game_code = game.as_ref().and_then(|game| (0..game.entries().len()).find(|&entry| project.load_arg(game, entry) == GAME_CODE).map(|entry| project.payload(game, entry)));
    let bundle = entries.get(index).ok_or("no such entry")?.1;
    let sources = Sources {
        bundle,
        entries: entries.clone(),
        area: scenes::area_id(&archive.0).map(usize::from),
        exe: exe.as_deref().map(Vec::as_slice),
        game_code,
        vram: replayed.as_ref().map(|replayed| (&replayed.vram, replayed.scene.name.as_str())),
    };
    Area::read(&sources)
}

fn read_exe(disc: &Path) -> Option<Rc<Vec<u8>>> {
    std::fs::read(disc.join(EXECUTABLE)).ok().map(Rc::new)
}

/// Reads the shown area once per entry and revision, and draws it once per change of what is shown.
pub fn prepare(editor: &mut Editor) {
    if let Some(key) = refresh(editor) {
        draw(editor, &key);
    }
}

/// Reads the shown area again when its entry or the project changed, and returns what it read.
fn refresh(editor: &mut Editor) -> Option<(String, usize, u64)> {
    let entry = editor.current()?;
    let owner = (entry.archive.path.0.clone(), entry.index);
    let key = (owner.0.clone(), owner.1, entry.project.revision());
    let archive = entry.archive.path.clone();
    let state = &mut editor.views.area;
    if state.owner.as_ref() != Some(&owner) {
        state.owner = Some(owner.clone());
        state.view = None;
        state.camera_preset = CameraPreset::Free;
        state.picked = None;
        state.hover = None;
        state.drag = None;
    }

    if state.read.as_ref().is_none_or(|read| read.key != key) {
        let project = editor.project.as_mut()?;
        let area = read_area(project, &archive, owner.1, &mut editor.views.area.sources).map(Rc::new);
        editor.views.area.read = Some(Read { key: key.clone(), area });
    }
    Some(key)
}

/// Draws the read area, unless the frame on screen shows the same thing.
fn draw(editor: &mut Editor, key: &(String, usize, u64)) {
    let state = &mut editor.views.area;
    let Some(Read { area: Ok(area), .. }) = &state.read else {
        state.drawn = None;
        return;
    };
    let area = Rc::clone(area);
    let view = *state.view.get_or_insert_with(|| View::overview(&area));
    let bounds = state.bounds.get();
    let size = frame_size(f32::from(bounds.size.width), f32::from(bounds.size.height));
    let picked = state.picked.and_then(|target| hit_of(&area, target));
    let draw = DrawKey { revision: key.2, view, layers: state.layers, picked, size, software: state.software };
    if state.drawn.as_ref().is_some_and(|drawn| drawn.key == draw) {
        return;
    }

    let camera = view.camera(&area);
    let scene = layers::scene(&area, state.layers, &camera, picked);
    if state.renderer.as_ref().is_none_or(|renderer| (renderer.backend() == Backend::Gles) == state.software) {
        state.renderer = Some(Renderer::new(!state.software));
    }
    let Some(renderer) = state.renderer.as_mut() else { return };
    let frame = renderer.draw(&scene, &camera, size.0, size.1);
    let Some(image) = render_image(frame) else { return };
    if let Some(old) = state.drawn.take() {
        state.retired.borrow_mut().push(old.image);
    }
    state.drawn = Some(Drawn { key: draw, image, scene: Rc::new(scene), camera, size });
}

/// The frame size for a view of `width` by `height` pixels: the view's own size, no larger than
/// [`LARGEST_FRAME`] on its longer side.
fn frame_size(width: f32, height: f32) -> (usize, usize) {
    if width < 1.0 || height < 1.0 {
        return FIRST_FRAME;
    }
    let scale = (LARGEST_FRAME as f32 / width.max(height)).min(1.0);
    (((width * scale) as usize).max(1), ((height * scale) as usize).max(1))
}

/// A frame as an image gpui paints: BGRA rows.
fn render_image(frame: psx_render::Frame) -> Option<Arc<RenderImage>> {
    let mut bytes = frame.rgba;
    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(frame.width as u32, frame.height as u32, bytes)?;
    Some(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
}

fn hit_of(area: &Area, target: Target) -> Option<Hit> {
    match target {
        Target::Face { cell, face } => area.quads.iter().position(|quad| quad.cell == cell && quad.face == face).map(Hit::Quad),
        Target::Actor(index) => (index < area.actor_list().len()).then_some(Hit::Actor(index)),
    }
}

pub(super) fn target_of(area: &Area, hit: Hit) -> Option<Target> {
    match hit {
        Hit::Quad(index) => area.quads.get(index).map(|quad| Target::Face { cell: quad.cell, face: quad.face }),
        Hit::Actor(index) => Some(Target::Actor(index)),
    }
}

/// The area of the shown entry, read again first when an edit made it stale.
pub(super) fn shown_area(editor: &mut Editor) -> Option<Rc<Area>> {
    refresh(editor)?;
    editor.views.area.read.as_ref()?.area.as_ref().ok().cloned()
}

/// Keeps the scene replay current across an edit of this view: the view writes the bundle, the battle
/// grid, the area program and the encounter block, and the replay reads none of them for the VRAM.
pub(super) fn keep_replay(editor: &mut Editor, before: u64) {
    let after = editor.project.as_ref().map_or(before, |project| project.revision());
    if let Some((_, revision)) = editor.views.area.sources.replay.as_mut()
        && *revision == before
    {
        *revision = after;
    }
}

pub(super) fn revision(editor: &Editor) -> u64 {
    editor.project.as_ref().map_or(0, |project| project.revision())
}

/// What is under a window position.
pub(super) fn hit_at(editor: &Editor, position: Point<Pixels>) -> Option<Hit> {
    let drawn = editor.views.area.drawn.as_ref()?;
    let bounds = editor.views.area.bounds.get();
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    if width < 1.0 || height < 1.0 {
        return None;
    }
    let x = f32::from(position.x - bounds.origin.x) / width * drawn.size.0 as f32;
    let y = f32::from(position.y - bounds.origin.y) / height * drawn.size.1 as f32;
    let id = psx_render::pick(&drawn.scene, &drawn.camera, drawn.size, [x, y])?;
    Hit::of_id(id)
}

/// A one-line account of what the area read.
fn summary(area: &Area) -> String {
    let actors = match &area.actors {
        Ok(actors) => format!("{} actors", actors.len()),
        Err(error) => format!("actors unknown ({error})"),
    };
    let zones = match &area.zones {
        Ok(zones) => format!("{} zone rows", zones.len()),
        Err(error) => format!("zones unknown ({error})"),
    };
    let textured = match &area.scene_name {
        Some(name) => format!("textured from {name}, {} quads whose page or CLUT row it does not write", area.unwritten),
        None => "untextured: no scene loads this archive".into(),
    };
    format!(
        "{} x {} cells, {} quads, {textured}; {actors}; {zones}; battle grid {}; encounters {}.",
        area.width(),
        area.height(),
        area.quads.len(),
        if area.battle.is_some() { "read" } else { "absent" },
        if area.encounter_block().is_some() { "read" } else { "absent" },
    )
}

pub fn show(editor: &Editor, _entry: &Entry<'_>, cx: &mut Context<Editor>) -> AnyElement {
    let state = &editor.views.area;
    let area = match state.read.as_ref().map(|read| &read.area) {
        Some(Ok(area)) => Rc::clone(area),
        Some(Err(error)) => return muted(format!("The area does not read: {error}")).into_any_element(),
        None => return muted("Reading the area.").into_any_element(),
    };

    let hover = match state.hover {
        Some(hit) => inspect::describe(&area, hit).join(" "),
        None => "Point at a cell or an actor to read it. Drag to turn, right-drag to pan, scroll to zoom.".into(),
    };
    let body = div().flex().flex_1().min_h_0().gap(px(GAP)).child(viewport(editor, cx)).child(inspect::panel(editor, &area, cx));
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .gap(px(GAP))
        .child(muted(summary(&area)))
        .child(controls(editor, cx))
        .child(separator(false))
        .child(mono(hover).text_color(color(MUTED)))
        .child(body)
        .into_any_element()
}

/// The drawn frame, with the pointer's gestures.
fn viewport(editor: &Editor, cx: &mut Context<Editor>) -> impl IntoElement {
    let state = &editor.views.area;
    let measure = Rc::clone(&state.bounds);
    let retired = Rc::clone(&state.retired);
    let image = state.drawn.as_ref().map(|drawn| Arc::clone(&drawn.image));
    let frame = canvas(
        move |bounds, window, _| {
            if measure.get() != bounds {
                measure.set(bounds);
                window.refresh();
            }
        },
        move |bounds, (), window, _| {
            for old in retired.borrow_mut().drain(..) {
                let _ = window.drop_image(old);
            }
            if let Some(image) = image {
                let _ = window.paint_image(bounds, Corners::default(), image, 0, false);
            }
        },
    )
    .size_full();

    div()
        .id("area-view")
        .flex_1()
        .min_w_0()
        .min_h_0()
        .child(frame)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|editor, event: &MouseDownEvent, _, cx| {
                edit::press(editor, MouseButton::Left, event.position);
                cx.notify();
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|editor, event: &MouseDownEvent, _, cx| {
                edit::press(editor, MouseButton::Right, event.position);
                cx.notify();
            }),
        )
        .on_mouse_move(cx.listener(|editor, event: &MouseMoveEvent, _, cx| {
            edit::moved(editor, event);
            cx.notify();
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|editor, event: &MouseUpEvent, _, cx| {
                edit::release(editor, event.position);
                cx.notify();
            }),
        )
        .on_mouse_up(
            MouseButton::Right,
            cx.listener(|editor, event: &MouseUpEvent, _, cx| {
                edit::release(editor, event.position);
                cx.notify();
            }),
        )
        .on_scroll_wheel(cx.listener(|editor, event: &ScrollWheelEvent, _, cx| {
            let delta = f32::from(event.delta.pixel_delta(px(16.0)).y);
            camera::zoom(editor, delta);
            cx.notify();
        }))
}

/// The camera, layer, tool and renderer controls.
fn controls(editor: &Editor, cx: &mut Context<Editor>) -> Div {
    let state = &editor.views.area;
    let mut row = div().flex().flex_wrap().items_center().gap(px(GAP_SMALL));
    row = camera::preset_controls(row, state.camera_preset, cx).child(separator(true));
    row = layers::layer_controls(row, state.layers, cx).child(separator(true));
    for tool in Tool::ALL {
        row = row.child(tab(tool.label(), tool.label(), state.tool == tool).on_click(cx.listener(move |editor, _, _, cx| {
            editor.views.area.tool = tool;
            cx.notify();
        })));
    }
    row = row
        .child(muted("Code ink"))
        .child(input(editor, "area-code-ink", Field::Area(Part::CodeInk), &format!("{:#04X}", state.code_ink), "", Some(inspect::NUMBER_WIDTH), cx))
        .child(muted("Battle ink"))
        .child(input(editor, "area-battle-ink", Field::Area(Part::BattleInk), &state.battle_ink.to_string(), "", Some(inspect::NUMBER_WIDTH), cx))
        .child(separator(true));

    let backend = match state.renderer.as_ref().map(Renderer::backend) {
        Some(Backend::Gles) => "OpenGL ES".to_string(),
        Some(Backend::Software) => match state.renderer.as_ref().and_then(|renderer| renderer.fallback.clone()) {
            Some(reason) if !state.software => format!("software ({reason})"),
            _ => "software".into(),
        },
        None => "none yet".into(),
    };
    row.child(checkbox("area-software", "Software renderer", state.software).on_click(cx.listener(|editor, _, _, cx| {
        editor.views.area.software = !editor.views.area.software;
        cx.notify();
    })))
    .child(muted(format!("Drawn by {backend}.")))
    .child(separator(true))
    .child(button("area-export", "Export glTF", true).on_click(cx.listener(|editor, _, _, cx| {
        let Some(area) = shown_area(editor) else { return };
        let Some(entry) = editor.current() else { return };
        let name = format!("{}-{}", entry.archive.path.0.replace('/', "_"), entry.index);
        let glb = gltf_io::export(&area, &name).ok_or_else(|| "the area has no drawn cell".to_string());
        editor.save_file(format!("{name}.glb"), glb, cx);
    })))
    .child(button("area-import", "Import glTF", true).on_click(cx.listener(|editor, _, _, cx| {
        editor.open_file("glTF of this area to import", cx, |editor, glb| match gltf_io::import_into_editor(editor, &glb) {
            Ok(message) => message,
            Err(error) => error,
        });
    })))
}

#[cfg(test)]
mod tests;
