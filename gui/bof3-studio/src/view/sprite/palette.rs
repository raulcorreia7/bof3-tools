//! Sprite palette chooser, swatch editor, and in-place colour rewriting.

use bof3_assets::sprites;
use bof3_formats::clut::color_rgba;
use bof3_formats::sprite::{self as format, COLOURS, Reader, Section};
use gpui::{Context, Div, div, prelude::*, px};

use super::{Colours, LIST_WIDTH, State};
use crate::app::Editor;
use crate::theme::{MUTED, color};
use crate::view::Entry;
use crate::view::canvas::{PaletteBar, Swatch};
use crate::view::palette::{SWATCH, SWATCH_GAP, picker};
use crate::widgets::{GAP, mono, muted, strong, tab};

/// The palette chooser, with the ranked suggestion when the reader's palette is not traced.
pub(super) fn palette_line(state: &State, section: &Section, reader: Reader, cx: &mut Context<Editor>) -> Div {
    let shown = state.colours();
    let mut line = div().flex().flex_wrap().items_center().gap(px(GAP)).child("Palette");
    for palette in 0..section.palettes.len() {
        let label = if reader.palettes().contains(&palette) { format!("{palette} (loaded)") } else { palette.to_string() };
        line = line.child(tab(("palette", palette), label, shown == Colours::Palette(palette)).on_click(cx.listener(move |editor, _, _, cx| {
            editor.views.sprite.palette = Some(palette);
            cx.notify();
        })));
    }
    if reader.palette().is_none() {
        line = line.child(tab("grey", "grey by index", shown == Colours::Grey).on_click(cx.listener(|editor, _, _, cx| {
            editor.views.sprite.palette = None;
            cx.notify();
        })));
        if shown == Colours::Grey {
            line = line.child(muted(suggestion(section)));
        }
    }
    line
}

/// The ranked palette suggestion for a reader that is not traced.
fn suggestion(section: &Section) -> String {
    let rest = (1..section.palettes.len()).map(|palette| palette.to_string()).collect::<Vec<_>>().join(", ");
    let rest = if rest.is_empty() { String::new() } else { format!(", then {rest} in table order") };
    format!("Suggested, not applied: palette {} (the one Party_LoadMemberSprite loads){rest}.", format::FIELD_PALETTE)
}

/// Every palette of the section as swatches, and the picker of the chosen colour.
pub(super) fn palette_editor(state: &State, section: &Section, entry: &Entry<'_>, cx: &mut Context<Editor>) -> Div {
    let original = sprites::unpack(entry.original()).ok().and_then(|(_, bytes)| format::decode(&bytes).ok()).and_then(|sprites| sprites.sections.into_iter().nth(state.section));
    let (palette, colour) = state.colour;
    let word = section.palettes.get(palette).and_then(|colours| colours.get(colour)).copied().unwrap_or_default();

    let mut rows = div().flex().flex_col().gap(px(SWATCH_GAP));
    for (number, colours) in section.palettes.iter().enumerate() {
        let swatches = colours
            .iter()
            .enumerate()
            .map(|(index, &value)| {
                let stored = original.as_ref().and_then(|section| section.palettes.get(number)).map(|stored| stored[index]);
                Swatch {
                    rgba: color_rgba(value),
                    tooltip: format!("palette {number} colour {index}: {value:#06X}"),
                    selected: (number, index) == state.colour,
                    edited: stored.is_some_and(|stored| stored != value),
                }
            })
            .collect();
        let label = mono(format!("palette {number}")).w(px(LIST_WIDTH / 3.0)).text_color(color(MUTED));
        rows = rows.child(PaletteBar::new("sprite-colour", label, swatches, SWATCH, SWATCH_GAP).nowrap().id_base(number * COLOURS).build(cx, move |editor, index| {
            editor.views.sprite.colour = (number, index);
        }));
    }
    div()
        .flex()
        .flex_col()
        .gap(px(GAP))
        .child(strong("Palettes"))
        .child(muted(format!("Palette {palette} colour {colour}")))
        .child(picker(word, palette * COLOURS + colour, &state.sliders, set_colour, cx))
        .child(rows)
}

/// Rewrites colour `index` (palette `index / 32`, colour `index % 32`) of the shown section.
fn set_colour(editor: &mut Editor, index: usize, change: &dyn Fn(u16) -> u16) {
    let section = editor.views.sprite.section;
    let Some(entry) = editor.current() else { return };
    match with_colour(entry.payload(), section, index / COLOURS, index % COLOURS, change) {
        Ok(payload) => editor.set_payload(payload),
        Err(error) => editor.status = error,
    }
}

/// The stored payload with colour `colour` of palette `palette` of section `section` changed by `change`.
pub fn with_colour(payload: &[u8], section: usize, palette: usize, colour: usize, change: &dyn Fn(u16) -> u16) -> Result<Vec<u8>, String> {
    let (_, bytes) = sprites::unpack(payload).map_err(|error| error.to_string())?;
    let mut sprites = format::decode(&bytes).map_err(|error| error.to_string())?;
    let word = sprites.sections.get_mut(section).and_then(|section| section.palettes.get_mut(palette)).and_then(|colours| colours.get_mut(colour)).ok_or("the colour is not in the sprites")?;
    *word = change(*word);
    let encoded = format::encode(&sprites).map_err(|error| error.to_string())?;
    sprites::pack(payload, &encoded).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use bof3_emi::lz77;

    use super::*;

    #[test]
    fn a_colour_edit_survives_the_lz77_round_trip() {
        let sprites = sprites::minimal_section();
        let raw = with_colour(&sprites, 0, 0, 3, &|_| 0x7FFF).expect("edits");
        assert_eq!(format::decode(&raw).expect("decodes").sections[0].palettes[0][3], 0x7FFF);
        assert_eq!(raw.len(), sprites.len());

        let packed = with_colour(&lz77::encode(&sprites), 0, 0, 3, &|_| 0x7FFF).expect("edits");
        assert_eq!(lz77::decode(&packed).expect("decodes"), raw);
        assert!(with_colour(&sprites, 0, 1, 0, &|word| word).is_err(), "palette 1 is not in the sprites");
    }

    /// Every retail character sprites takes a colour edit and keeps every other byte of the decoded sprites. Point
    /// `BOF3_DISC_DIR` at an extracted disc; without it the test skips.
    #[test]
    fn every_retail_character_sprites_take_a_colour_edit() {
        let Some(disc) = crate::retail_support::retail_disc() else { return };
        let folder = std::env::temp_dir().join(format!("bof3-edit-sprite-colour-{}", std::process::id()));
        let mut project = crate::project::Project::open(disc.as_ref(), &folder).expect("project opens");

        let (mut count, mut failures) = (0, Vec::new());
        for path in project.archives.clone() {
            let archive = project.load(&path).expect("archive loads");
            for index in 0..archive.entries().len() {
                let payload = archive.original(index);
                let Ok((_, bytes)) = sprites::unpack(payload) else { continue };
                count += 1;

                let edited = with_colour(payload, 0, 0, 1, &|word| word ^ 1).and_then(|bytes| sprites::unpack(&bytes).map_err(|error| error.to_string()));
                let decoded = format::decode(&bytes).expect("unpacked sprites decode");
                let at = bytes.len() - format::encode(&decoded).expect("encodes").len() + palette_offset(&bytes).expect("a palette");
                let mut expected = bytes.clone();
                expected[at] ^= 1;
                if edited.map(|(_, bytes)| bytes).as_ref() != Ok(&expected) {
                    failures.push(format!("{}#{index}", path.0));
                }
            }
        }

        let _ = std::fs::remove_dir_all(&folder);
        eprintln!("character sprites: {} of {count} fail a colour edit", failures.len());
        assert!(count > 0 && failures.is_empty(), "{:?}", failures.iter().take(8).collect::<Vec<_>>());
    }

    /// The sprites offset of colour 1 of palette 0 of section 0: the section's palette table offset, then
    /// the palette's offset from the table.
    fn palette_offset(sprites: &[u8]) -> Option<usize> {
        let word = |at: usize| Some(u32::from_le_bytes(sprites.get(at..at + 4)?.try_into().ok()?) as usize);
        let section = if word(0)? == format::CONTAINER_HEAD as usize { word(0)? } else { 0 };
        let table = section + word(section + 4)?;
        Some(table + word(table)? + 2)
    }
}
