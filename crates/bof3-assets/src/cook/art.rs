// SPDX-License-Identifier: LicenseRef-MITNC-1.0
use bof3_formats::clut::color_rgba;
use bof3_formats::sprite::{Section, Sizes, ticks_of};
use bof3_formats::vram::{RowUse, texture_words};
use psx_formats::gfx::texture::texel_indices;
use serde::{Deserialize, Serialize};

use super::{Cooked, decode};
use crate::{Error, Result};

/// One byte per texel after unpacking a 4-bit or 8-bit image. Words retain the mask bit.
#[derive(Clone, Copy)]
pub struct Indexed<'a> {
    pub width: usize,
    pub height: usize,
    pub indices: &'a [u8],
    pub palette: &'a [u16],
}

#[derive(Serialize, Deserialize)]
struct Placement {
    version: u8,
    bits: u32,
    word_x: u32,
    y: u32,
    clut: [u16; 2],
}

/// Apply one draw site's proven palette row to a type-3 texture upload.
pub fn upload(id: &str, load_arg: u32, payload: &[u8], row: &RowUse) -> Result<Cooked> {
    if row.words.len() != row.depth.colors() {
        return Err(Error::Job(format!("{id}: palette does not match the texture depth")));
    }
    let grid = texture_words(load_arg, payload)?;
    let indices = texel_indices(&grid.words, row.depth);
    let mut output = indexed(id, Indexed { width: grid.width * row.depth.texels_per_word(), height: grid.height, indices: &indices, palette: &row.words })?;
    output.metadata("placement.json", &Placement { version: 1, bits: row.depth.bits(), word_x: grid.x, y: grid.y, clut: [row.clut.x, row.clut.y] })?;
    Ok(output)
}

/// Cook a proven texture and palette pair under its catalog id.
pub fn indexed(id: &str, image: Indexed<'_>) -> Result<Cooked> {
    let mut output = Cooked::new(id)?;
    add_image(&mut output, "image", image)?;
    Ok(output)
}

pub(super) fn add_image(output: &mut Cooked, stem: &str, image: Indexed<'_>) -> Result<()> {
    let Indexed { width, height, indices, palette } = image;
    let id = &output.id;
    if width == 0 || height == 0 || width.checked_mul(height) != Some(indices.len()) || u32::try_from(indices.len()).is_err() {
        return Err(Error::Job(format!("{id}: invalid {stem} dimensions {width}x{height}")));
    }
    if !(1..=256).contains(&palette.len()) {
        return Err(Error::Job(format!("{id}: invalid palette size {}", palette.len())));
    }
    if let Some(index) = indices.iter().find(|&&index| usize::from(index) >= palette.len()) {
        return Err(Error::Job(format!("{id}: {stem} index {index} exceeds palette")));
    }

    let mut data = b"IDX1".to_vec();
    for field in [width, height, palette.len()] {
        data.extend((field as u32).to_le_bytes());
    }
    data.extend(palette.iter().flat_map(|word| word.to_le_bytes()));
    data.extend(indices);
    output.files.insert(format!("{stem}.idx"), data);

    let colors: Vec<_> = palette.iter().copied().map(color_rgba).collect();
    let rgba = indices.iter().map(|&index| colors[usize::from(index)]);
    output.files.insert(format!("{stem}.tex"), texture(width as u32, height as u32, rgba));
    Ok(())
}

pub(super) fn texture(width: u32, height: u32, rgba: impl IntoIterator<Item = [u8; 4]>) -> Vec<u8> {
    let mut data = b"TEX1".to_vec();
    data.extend(width.to_le_bytes());
    data.extend(height.to_le_bytes());
    data.extend(rgba.into_iter().flatten());
    data
}

/// Keep each source sheet separate. Records select the sheet, animation and mirror state.
pub fn sprites(id: &str, section: &Section, sizes: &Sizes, palette: usize) -> Result<Cooked> {
    let mut output = Cooked::new(id)?;
    let row = section.palettes.get(palette).ok_or_else(|| Error::Job(format!("{id}: missing palette {palette}")))?;
    let mut sheets = Vec::new();
    for (index, image) in section.images.iter().enumerate() {
        let stem = format!("sheet-{index}");
        add_image(&mut output, &stem, Indexed { width: image.texel_width(), height: usize::from(image.height), indices: image.texels(), palette: row })?;
        sheets.push(stem);
    }

    let mut records = Vec::new();
    for record in &section.records {
        if record.mirror > 1 {
            return Err(Error::Job(format!("{id}: invalid mirror flag")));
        }
        records.push(Record { sheet: record.image.into(), animation: record.animation.into(), mirror: record.mirror == 1 });
    }
    let mut clips = Vec::new();
    for animation in &section.animations {
        let steps = animation.steps.iter().map(|step| Step { frame: step.frame.into(), ticks: ticks_of(step.delay), jump: step.jump().is_some() }).collect();
        let mut frames = Vec::new();
        for frame in &animation.frames {
            let mut cells = Vec::new();
            for cell in &frame.cells {
                let (w, h) = sizes.size(*cell);
                cells.push(Cell { x: cell.x, y: cell.y, u: cell.u, v: cell.v, w, h, flip: cell.flipped() });
            }
            frames.push(cells);
        }
        clips.push(Clip { steps, frames });
    }
    let sprite = Sprite { version: 1, tick_seconds: [1001, 30000], sheets, palette, palettes: section.palettes.clone(), records, clips };
    sprite.validate(&output)?;
    output.metadata("sprite.json", &sprite)?;
    Ok(output)
}

#[derive(Serialize, Deserialize)]
struct Sprite {
    version: u8,
    tick_seconds: [u32; 2],
    sheets: Vec<String>,
    palette: usize,
    palettes: Vec<bof3_formats::sprite::Palette>,
    records: Vec<Record>,
    clips: Vec<Clip>,
}

#[derive(Serialize, Deserialize)]
struct Record {
    sheet: usize,
    animation: usize,
    mirror: bool,
}

#[derive(Serialize, Deserialize)]
struct Clip {
    steps: Vec<Step>,
    frames: Vec<Vec<Cell>>,
}

#[derive(Serialize, Deserialize)]
struct Step {
    frame: usize,
    ticks: u32,
    jump: bool,
}

#[derive(Serialize, Deserialize)]
struct Cell {
    x: i8,
    y: i8,
    u: u8,
    v: u8,
    w: usize,
    h: usize,
    flip: bool,
}

impl Sprite {
    fn validate(&self, output: &Cooked) -> Result<()> {
        let id = &output.id;
        if self.version != 1 || self.tick_seconds.contains(&0) || self.palette >= self.palettes.len() {
            return Err(Error::Job(format!("{id}: invalid sprite header")));
        }
        for (index, clip) in self.clips.iter().enumerate() {
            for step in &clip.steps {
                let staged = if step.jump { clip.steps.get(step.frame) } else { Some(step) };
                let valid = staged.is_some_and(|target| target.frame < clip.frames.len()) && (1..=256).contains(&step.ticks);
                if !valid {
                    return Err(Error::Job(format!("{id}: invalid step in animation {index}")));
                }
            }
        }
        for record in &self.records {
            let stem = self.sheets.get(record.sheet).ok_or_else(|| Error::Job(format!("{id}: missing sheet {}", record.sheet)))?;
            let clip = self.clips.get(record.animation).ok_or_else(|| Error::Job(format!("{id}: missing animation {}", record.animation)))?;
            let (width, height, _) = pixels(output.file(&format!("{stem}.tex"))?, b"TEX1")?;
            for cell in clip.frames.iter().flatten() {
                if cell.w == 0 || cell.h == 0 || usize::from(cell.u).saturating_add(cell.w) > width.min(256) || usize::from(cell.v).saturating_add(cell.h) > height.min(256) {
                    return Err(Error::Job(format!("{id}: animation {} reads outside sheet {}", record.animation, record.sheet)));
                }
            }
        }
        Ok(())
    }
}

fn pixels<'a>(data: &'a [u8], magic: &[u8; 4]) -> Result<(usize, usize, &'a [u8])> {
    let bad = || Error::Job("invalid image header".into());
    let data = data.strip_prefix(magic).ok_or_else(bad)?;
    let (width, data) = data.split_first_chunk().ok_or_else(bad)?;
    let (height, data) = data.split_first_chunk().ok_or_else(bad)?;
    let (w, h) = (u32::from_le_bytes(*width) as usize, u32::from_le_bytes(*height) as usize);
    if w == 0 || h == 0 || w.checked_mul(h).is_none() {
        return Err(bad());
    }
    Ok((w, h, data))
}

pub(super) fn validate(output: &Cooked, name: &str, data: &[u8]) -> Result<()> {
    let bad = || Error::Job(format!("{}: invalid {name}", output.id));
    match name {
        "sprite.json" => return decode::<Sprite>(data)?.validate(output),
        "placement.json" => {
            let placement: Placement = decode(data)?;
            if placement.version != 1 || !matches!(placement.bits, 4 | 8) {
                return Err(bad());
            }
        }
        _ if name.ends_with(".tex") => {
            let (w, h, bytes) = pixels(data, b"TEX1")?;
            if (w * h).checked_mul(4) != Some(bytes.len()) {
                return Err(bad());
            }
        }
        _ if name.ends_with(".idx") => {
            let (w, h, bytes) = pixels(data, b"IDX1")?;
            let (length, bytes) = bytes.split_first_chunk().ok_or_else(bad)?;
            let n = u32::from_le_bytes(*length) as usize;
            if !(1..=256).contains(&n) || bytes.len().checked_sub(2 * n) != Some(w * h) || bytes[2 * n..].iter().any(|&i| usize::from(i) >= n) {
                return Err(bad());
            }
        }
        _ => return Err(bad()),
    }
    Ok(())
}
