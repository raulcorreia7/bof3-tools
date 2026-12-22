//! Area camera presets, transforms, and interactive orbit, pan, and zoom controls.

use bof3_formats::map::draw::{CELL_UNITS, GAME_CAMERA, actor_position};
use gpui::{Context, Div, prelude::*};
use psx_render::Camera;
use psx_render::math::{self, rot_matrix};

use super::model::Area;
use super::{Target, shown_area};
use crate::app::Editor;
use crate::widgets::tab;

/// Radians of turn per pixel of drag, the zoom per wheel pixel, and the pitch the free camera keeps
/// within.
const TURN_PER_PIXEL: f32 = 0.01;
const ZOOM_PER_PIXEL: f32 = 0.004;
const PITCH_LIMIT: f32 = 1.5;
/// The nearest and farthest the free camera orbits, in renderer units.
const NEAREST: f32 = 64.0;
const FARTHEST: f32 = 40_000.0;
/// Half cells the game camera moves per pixel of a pan.
const HALF_CELLS_PER_PIXEL: f32 = 0.1;
/// The near plane of the game camera, in view units.
const GAME_NEAR: f32 = 16.0;
/// The horizontal field of view of the free camera, in radians.
const ORBIT_FOV: f32 = 0.9;
/// Distance divisor converting pan drag pixels into ground-plane motion.
const PAN_SCALE: f32 = 600.0;
/// Elevation angle of a true isometric view: `atan(1 / sqrt(2))` (~35.26 degrees).
const ISOMETRIC_PITCH: f32 = 0.615_479_7;
/// Low side-front elevation pitch, in radians.
const ELEVATION_PITCH: f32 = 0.15;

/// Named camera angles offered in the area view toolbar.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CameraPreset {
    /// Free orbit starting at the overview angle.
    #[default]
    Free,
    /// Classic isometric angle over the map centre.
    Isometric,
    /// Near-vertical plan view looking down at the map.
    TopDown,
    /// Low side elevation view along the ground plane.
    Elevation,
    /// The game's own fixed-perspective field camera.
    Game,
}

impl CameraPreset {
    pub const ALL: [CameraPreset; 5] = [CameraPreset::Free, CameraPreset::Isometric, CameraPreset::TopDown, CameraPreset::Elevation, CameraPreset::Game];

    pub(super) fn id(self) -> &'static str {
        match self {
            CameraPreset::Free => "area-cam-free",
            CameraPreset::Isometric => "area-cam-iso",
            CameraPreset::TopDown => "area-cam-top",
            CameraPreset::Elevation => "area-cam-elev",
            CameraPreset::Game => "area-cam-game",
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            CameraPreset::Free => "Free 3D",
            CameraPreset::Isometric => "Isometric",
            CameraPreset::TopDown => "Top-Down",
            CameraPreset::Elevation => "Elevation",
            CameraPreset::Game => "Game Camera",
        }
    }

    /// Computes the camera [`View`] for this preset over `area` and optional picked target.
    pub(super) fn view(self, area: &Area, picked: Option<Target>) -> View {
        let span = area.width().max(area.height()) as f32 * CELL_UNITS as f32;
        let target = area.centre();
        match self {
            CameraPreset::Free => View::overview(area),
            CameraPreset::Isometric => View::Orbit { target, yaw: std::f32::consts::FRAC_PI_4, pitch: ISOMETRIC_PITCH, distance: span * 1.1 },
            CameraPreset::TopDown => View::Orbit { target, yaw: 0.0, pitch: PITCH_LIMIT, distance: span },
            CameraPreset::Elevation => View::Orbit { target, yaw: 0.0, pitch: ELEVATION_PITCH, distance: span * 0.95 },
            CameraPreset::Game => follow(area, picked),
        }
    }
}

/// The camera the view looks through.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum View {
    /// The game's own camera ([`GAME_CAMERA`]) on a point in half cells.
    Game { x2: u16, y2: u16 },
    /// A free camera turning about a model point.
    Orbit { target: [f32; 3], yaw: f32, pitch: f32, distance: f32 },
}

impl View {
    /// A free camera that sees the whole map.
    pub fn overview(area: &Area) -> Self {
        let span = area.width().max(area.height()) as f32 * CELL_UNITS as f32;
        Self::Orbit { target: area.centre(), yaw: std::f32::consts::FRAC_PI_4, pitch: 0.8, distance: span * 0.9 }
    }

    /// The game's camera on the map's centre.
    pub fn game(area: &Area) -> Self {
        Self::Game { x2: area.bundle.width.into(), y2: area.bundle.height.into() }
    }

    /// The camera transform. The game camera is `RotMatrix(angle)` over the GTE's world axes
    /// (`to_gte`: model `x`, model `z`, minus model `y`), translated so the followed point sits on the
    /// axis at the view distance, as `Area_UpdateCamera` places it.
    pub fn camera(&self, area: &Area) -> Camera {
        match *self {
            View::Orbit { target, yaw, pitch, distance } => Camera::orbit(target, yaw, pitch, distance, ORBIT_FOV),
            View::Game { x2, y2 } => {
                let model_to_gte = [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]];
                let rotation = math::multiply(&rot_matrix(GAME_CAMERA.angle), &model_to_gte);
                let target = actor_position(&area.bundle, x2, y2).map(|value| value as f32);
                let mut translation = math::scale(math::apply(&rotation, target), -1.0);
                translation[2] += GAME_CAMERA.distance as f32;
                Camera { rotation, translation, focal: GAME_CAMERA.focal as f32, frame_width: (2 * GAME_CAMERA.offset[0]) as f32, near: GAME_NEAR }
            }
        }
    }
}

/// The game camera on the picked actor or cell, else on the map's centre.
pub(super) fn follow(area: &Area, picked: Option<Target>) -> View {
    match picked {
        Some(Target::Actor(index)) if index < area.actor_list().len() => {
            let placement = area.actor_list()[index].placement;
            View::Game { x2: placement.x2, y2: placement.y2 }
        }
        Some(Target::Face { cell, .. }) => {
            let (column, row) = area.column_row(cell);
            View::Game { x2: (2 * column) as u16, y2: (2 * row) as u16 }
        }
        _ => View::game(area),
    }
}

/// Appends the camera preset buttons to the control bar.
pub(super) fn preset_controls(mut row: Div, active: CameraPreset, cx: &mut Context<Editor>) -> Div {
    for preset in CameraPreset::ALL {
        row = row.child(tab(preset.id(), preset.label(), active == preset).on_click(cx.listener(move |editor, _, _, cx| {
            if let Some(area) = shown_area(editor) {
                let state = &mut editor.views.area;
                state.camera_preset = preset;
                state.view = Some(preset.view(&area, state.picked));
            }
            cx.notify();
        })));
    }
    row
}

/// Turns the free camera, returning the active preset to Free 3D.
pub(super) fn turn(editor: &mut Editor, dx: f32, dy: f32) {
    if let Some(View::Orbit { yaw, pitch, .. }) = editor.views.area.view.as_mut() {
        *yaw -= dx * TURN_PER_PIXEL;
        *pitch = (*pitch + dy * TURN_PER_PIXEL).clamp(-PITCH_LIMIT, PITCH_LIMIT);
        editor.views.area.camera_preset = CameraPreset::Free;
    }
}

/// Moves what the camera looks at, along the ground.
pub(super) fn pan(editor: &mut Editor, dx: f32, dy: f32) {
    match editor.views.area.view.as_mut() {
        Some(View::Orbit { target, yaw, distance, .. }) => {
            let scale = *distance / PAN_SCALE;
            let (sin, cos) = yaw.sin_cos();
            target[0] -= (dx * cos - dy * sin) * scale;
            target[2] -= (-dx * sin - dy * cos) * scale;
        }
        Some(View::Game { x2, y2 }) => {
            let step = |value: &mut u16, by: f32| {
                *value = (f32::from(*value) - by * HALF_CELLS_PER_PIXEL).clamp(0.0, f32::from(u16::MAX)) as u16;
            };
            step(x2, dx);
            step(y2, dy);
        }
        None => {}
    }
}

/// Zooms the orbit camera by scroll-wheel pixel `delta`.
pub(super) fn zoom(editor: &mut Editor, delta: f32) {
    if let Some(View::Orbit { distance, .. }) = editor.views.area.view.as_mut() {
        *distance = (*distance * (1.0 - delta * ZOOM_PER_PIXEL)).clamp(NEAREST, FARTHEST);
    }
}
