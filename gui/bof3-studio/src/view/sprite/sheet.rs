//! Frame composition, sprite sheet canvas rendering, and PNG/Aseprite JSON export and import.

use std::path::{Path, PathBuf};

use bof3_assets::sprites::{self, SpriteSizes};
use bof3_formats::clut::color_rgba;
use bof3_formats::sprite::{self as format, Animation, Bounds, COLOURS, Frame, Image, Palette, Player, Section, animation_bounds, cell_rect, compose, frame_bounds};
use gpui::{Context, Div, div, prelude::*, px};

use super::{Colours, State};
use crate::app::Editor;
use crate::widgets::{GAP, GAP_SMALL, muted};

/// The colour of an index the staged palette does not give: opaque magenta, as the sprite sheet marks it.
const MARKER: [u8; 4] = [0xFF, 0x00, 0xFF, 0xFF];
/// The colour of a pixel that draws nothing.
const CLEAR: [u8; 4] = [0, 0, 0, 0];
/// The brightest grey level, and the alpha of a grey pixel.
const GREY_MAX: usize = 255;
const OPAQUE: u8 = 255;
/// The outline colours: every cell, the frame's box, and the actor's position.
const CELL_LINE: u32 = 0x4ec9b0ff;
const FRAME_LINE: u32 = 0xffe650ff;
const ORIGIN_LINE: u32 = 0xff5050ff;

use crate::view::canvas::{PixelCanvas, framed, paint_cross, paint_outline};

/// The frame on screen over the box of every frame, and the sheet with the frame's cells outlined.
pub(super) fn stage_view(state: &State, section: &Section, animation: &Animation, player: Player, sizes: &SpriteSizes) -> Div {
    let row = div().flex().flex_wrap().items_start().gap(px(GAP));
    let Some(frame) = animation.frames.get(player.frame()) else {
        return row.child(muted(format!("Step {} shows frame {}, which the animation lacks.", player.step(), player.frame())));
    };
    let Some(staged) = state.staged.as_ref() else {
        return row.child(muted("No record plays this animation, so its frame sheet is unknown."));
    };
    let Some(bounds) = animation_bounds(animation, sizes, state.mirror) else {
        return row.child(muted("The animation has no cells."));
    };

    let colours = state.colours();
    let clear = always_clear(section);
    let composite = compose(&staged.stage, frame, sizes, state.mirror, bounds);
    let pixels: Vec<[u8; 4]> = composite.pixels.iter().map(|pixel| pixel.map_or(CLEAR, |pixel| pixel_colour(pixel.texel, colours, &clear))).collect();
    let mut outlines = Vec::new();
    if state.outlines {
        for &cell in &frame.cells {
            outlines.push((offset(cell_rect(cell, sizes, state.mirror).0, bounds), CELL_LINE));
        }
        if let Some(box_) = frame_bounds(frame, sizes, state.mirror) {
            outlines.push((offset(box_, bounds), FRAME_LINE));
        }
    }
    let origin = (-bounds.left, -bounds.top);
    let zoom = state.zoom as f32;
    let (width, height) = (bounds.width(), bounds.height());
    let frame_canvas = PixelCanvas::new(pixels, width, height, zoom)
        .overlay(move |window, area| {
            for (rect, line) in &outlines {
                paint_outline(window, area, [rect.left as f32, rect.top as f32, rect.width() as f32, rect.height() as f32], zoom, *line);
            }
            paint_cross(window, area, origin, zoom, ORIGIN_LINE);
        })
        .build();

    let sheet = &section.images[staged.key.1];
    let sheet_view = sheet_canvas(sheet, section, frame, sizes, colours, &clear, state.zoom);
    let mut report = format!("Frame {} of sheet {} ({}×{} texels, {}); actor position marked in red.", player.frame(), staged.key.1, sheet.texel_width(), sheet.height, sheet.encoding.label());
    if composite.outside > 0 {
        report.push_str(&format!(" {} cell texels fall past the sheet: what VRAM holds there depends on the running game.", composite.outside));
    }
    let unresolved = composite.unresolved_colours();
    if unresolved > 0 {
        report.push_str(&format!(" {unresolved} pixels use an index past the palette (marked magenta)."));
    }

    div().flex().flex_col().gap(px(GAP_SMALL)).child(muted(report)).child(row.child(framed(frame_canvas)).child(framed(sheet_view)))
}

/// The sheet's texels in the shown colours, with the frame's cells outlined at their `u`, `v`.
fn sheet_canvas(sheet: &Image, section: &Section, frame: &Frame, sizes: &SpriteSizes, colours: Colours, clear: &[bool; COLOURS], zoom: u32) -> impl IntoElement {
    let palette = match colours {
        Colours::Palette(palette) => section.palettes.get(palette).copied(),
        Colours::Grey => None,
    };
    let pixels: Vec<[u8; 4]> = sheet.texels().iter().map(|&index| sheet_colour(index, palette.as_ref(), clear)).collect();
    let width = sheet.texel_width();
    let height = usize::from(sheet.height);
    let cells: Vec<Bounds> = frame
        .cells
        .iter()
        .map(|&cell| {
            let (cell_width, cell_height) = sizes.size(cell);
            let (left, top) = (i32::from(cell.u), i32::from(cell.v));
            Bounds { left, top, right: left + cell_width as i32, bottom: top + cell_height as i32 }
        })
        .collect();
    let zoom = (zoom as f32 / 2.0).max(1.0);
    PixelCanvas::new(pixels, width, height, zoom)
        .overlay(move |window, area| {
            for rect in &cells {
                paint_outline(window, area, [rect.left as f32, rect.top as f32, rect.width() as f32, rect.height() as f32], zoom, CELL_LINE);
            }
        })
        .build()
}

/// The colour of a composed texel.
fn pixel_colour(texel: format::Texel, colours: Colours, clear: &[bool; COLOURS]) -> [u8; 4] {
    match colours {
        Colours::Grey if !texel.in_sheet || clear.get(usize::from(texel.index)).copied().unwrap_or(false) => CLEAR,
        Colours::Grey => grey(texel.index),
        Colours::Palette(_) if !texel.drawn() => CLEAR,
        Colours::Palette(_) if !texel.in_palette => MARKER,
        Colours::Palette(_) => color_rgba(texel.word),
    }
}

/// The colour of a sheet texel read straight from the sheet.
fn sheet_colour(index: u8, palette: Option<&Palette>, clear: &[bool; COLOURS]) -> [u8; 4] {
    let index = usize::from(index);
    match palette {
        Some(palette) => palette.get(index).map_or(MARKER, |&word| color_rgba(word)),
        None if clear.get(index).copied().unwrap_or(false) => CLEAR,
        None => grey(index as u8),
    }
}

/// The indices every palette of the section leaves transparent (`0x0000`), the ones grey leaves clear.
fn always_clear(section: &Section) -> [bool; COLOURS] {
    let mut clear = [true; COLOURS];
    for palette in &section.palettes {
        for (slot, &word) in clear.iter_mut().zip(palette) {
            *slot &= word == format::TRANSPARENT;
        }
    }
    clear
}

/// Index `index` of a ramp from black to white over a palette's colours.
fn grey(index: u8) -> [u8; 4] {
    let level = (usize::from(index).min(COLOURS - 1) * GREY_MAX / (COLOURS - 1)) as u8;
    [level, level, level, OPAQUE]
}

/// `rect` moved so `bounds` starts at 0, 0.
fn offset(rect: Bounds, bounds: Bounds) -> Bounds {
    Bounds { left: rect.left - bounds.left, top: rect.top - bounds.top, right: rect.right - bounds.left, bottom: rect.bottom - bounds.top }
}

/// Asks where to write the shown section's sprite sheet, then writes the JSON there and the PNG beside it.
pub(super) fn export_sheet(editor: &mut Editor, cx: &mut Context<Editor>) {
    let state = &editor.views.sprite;
    let (Some(sizes), Colours::Palette(palette)) = (state.sizes().copied(), state.colours()) else { return };
    let section = state.section;
    let Some(entry) = editor.current() else { return };
    let payload = entry.payload().to_vec();
    let name = crate::view::export_name(&entry, &format!("-section{section}.json"));
    let folder = editor.project.as_ref().map_or_else(|| PathBuf::from("."), |project| project.folder.clone());
    let picked = cx.prompt_for_new_path(&folder, Some(&name));
    cx.spawn(async move |this, cx| {
        let Ok(Ok(Some(json_path))) = picked.await else { return };
        let status = write_sheet(&json_path, &payload, section, palette, &sizes);
        let _ = this.update(cx, |editor, cx| {
            editor.status = status;
            cx.notify();
        });
    })
    .detach();
}

/// Writes the sheet's JSON to `json_path` and its PNG next to it. Returns the status line.
fn write_sheet(json_path: &Path, payload: &[u8], section: usize, palette: usize, sizes: &SpriteSizes) -> String {
    let png_path = json_path.with_extension("png");
    let image = png_path.file_name().map_or("sheet.png".into(), |name| name.to_string_lossy().into_owned());
    let written = sprites::sprite_sheet(payload, section, palette, sizes, &image).map_err(|error| error.to_string()).and_then(|sheet| {
        std::fs::write(&png_path, &sheet.png).map_err(|error| format!("{}: {error}", png_path.display()))?;
        std::fs::write(json_path, &sheet.json).map_err(|error| format!("{}: {error}", json_path.display()))
    });
    match written {
        Ok(()) => format!("Wrote {} and {}", json_path.display(), png_path.display()),
        Err(error) => format!("Export: {error}"),
    }
}

/// Asks for a sprite sheet's JSON, reads the PNG it names from the same folder, and puts the sheet back
/// into the shown entry.
pub(super) fn import_sheet(editor: &mut Editor, cx: &mut Context<Editor>) {
    let Some(sizes) = editor.views.sprite.sizes().copied() else { return };
    let picked = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Sprite sheet JSON to import".into()) });
    cx.spawn(async move |this, cx| {
        let Ok(Ok(Some(paths))) = picked.await else { return };
        let Some(json_path) = paths.into_iter().next() else { return };
        let files = read_sheet(&json_path);
        let _ = this.update(cx, |editor, cx| {
            editor.status = match files.and_then(|(json, png)| import_into(editor, &json, &png, &sizes)) {
                Ok(()) => format!("Imported {}", json_path.display()),
                Err(error) => format!("Import: {error}"),
            };
            cx.notify();
        });
    })
    .detach();
}

/// A sheet's JSON and the PNG it names.
fn read_sheet(json_path: &Path) -> Result<(Vec<u8>, Vec<u8>), String> {
    let json = std::fs::read(json_path).map_err(|error| format!("{}: {error}", json_path.display()))?;
    let image = sprites::image_name(&json).map_err(|error| error.to_string())?;
    let png_path = json_path.parent().unwrap_or(Path::new(".")).join(image);
    let png = std::fs::read(&png_path).map_err(|error| format!("{}: {error}", png_path.display()))?;
    Ok((json, png))
}

/// Reads a sheet back into the shown entry.
fn import_into(editor: &mut Editor, json: &[u8], png: &[u8], sizes: &SpriteSizes) -> Result<(), String> {
    let entry = editor.current().ok_or("no entry is shown")?;
    let payload = sprites::import_sprite_sheet(json, png, entry.payload(), sizes).map_err(|error| error.to_string())?;
    editor.set_payload(payload);
    Ok(())
}
