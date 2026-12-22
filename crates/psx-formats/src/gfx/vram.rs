// SPDX-License-Identifier: MIT
//! Type-3 VRAM upload codec.
//!
//! A type-3 payload is a sequence of `0x800`-byte chunks; the TOC load
//! argument is the descriptor that places them. Each chunk is one 32x32-word
//! VRAM rectangle, advanced `chunks_per_row` rectangles per row.
//! `decode` turns a payload into those rectangles, `encode` reproduces the payload, and
//! `Plane` is the 1024x512-word frame buffer used to place rectangles and to
//! dump them as a raw 16-bit PNG.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;

use super::png;
use crate::error::{Error, Result};

/// VRAM words per frame-buffer row.
pub const VRAM_WIDTH: usize = 1024;
/// Frame-buffer rows.
pub const VRAM_HEIGHT: usize = 512;
/// Side of one upload rectangle, in VRAM words and rows.
pub const RECTANGLE_SIDE: usize = 32;
/// Bytes one upload rectangle occupies in a payload (`32 * 32` words).
pub const RECTANGLE_BYTES: usize = RECTANGLE_SIDE * RECTANGLE_SIDE * 2;
/// Words one upload rectangle holds.
const RECTANGLE_WORDS: usize = RECTANGLE_SIDE * RECTANGLE_SIDE;

/// Packed type-3 load argument: the VRAM destination and row span of an
/// upload. The handler reads the fields as three masked bytes, so the
/// unmasked bits above them carry no meaning.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Descriptor {
    /// First rectangle's VRAM column, in 32-word units.
    pub column: u8,
    /// First rectangle's VRAM row, in 32-row units.
    pub row: u8,
    /// Rectangles per row before the destination advances one rectangle row.
    pub chunks_per_row: u8,
}

/// Where a type-3 upload lands, as a name for the three load-argument fields: the same value as
/// [`Descriptor`], read as a placement (`x`, `y`, `moved`).
pub type Placement = Descriptor;

impl Descriptor {
    /// The left edge in VRAM words.
    pub fn x(self) -> u16 {
        u16::from(self.column) * RECTANGLE_SIDE as u16
    }

    /// The top edge in VRAM rows.
    pub fn y(self) -> u16 {
        u16::from(self.row) * RECTANGLE_SIDE as u16
    }

    /// The same upload with its top-left rectangle at VRAM `column` and `row` (32-word and 32-row
    /// units), or `None` when `rectangles` of it would leave the frame buffer.
    pub fn moved(self, column: u8, row: u8, rectangles: usize) -> Option<Self> {
        let per_row = usize::from(self.chunks_per_row).max(1);
        let rows = rectangles.div_ceil(per_row);
        let fits = usize::from(column) + per_row <= VRAM_WIDTH / RECTANGLE_SIDE && usize::from(row) + rows <= VRAM_HEIGHT / RECTANGLE_SIDE;
        fits.then_some(Self { column, row, ..self })
    }
}

/// One 32x32-word upload rectangle: its VRAM destination and its words.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Rectangle {
    /// Destination column in VRAM words.
    pub x: usize,
    /// Destination row in VRAM rows.
    pub y: usize,
    /// Rectangle words, row-major.
    pub words: [u16; RECTANGLE_WORDS],
}

/// Decodes a type-3 payload into its VRAM rectangles, in payload order.
pub fn decode(payload: &[u8], descriptor: Descriptor) -> Result<Vec<Rectangle>> {
    if payload.is_empty() || !payload.len().is_multiple_of(RECTANGLE_BYTES) {
        return Err(Error::VramPayloadLength { bytes: payload.len() });
    }
    let per_row = descriptor.chunks_per_row as usize;
    let count = payload.len() / RECTANGLE_BYTES;
    if per_row == 0 || !count.is_multiple_of(per_row) {
        return Err(Error::VramRowShape { rectangles: count, chunks_per_row: descriptor.chunks_per_row });
    }

    let mut rectangles = Vec::with_capacity(count);
    for (index, chunk) in payload.as_chunks::<RECTANGLE_BYTES>().0.iter().enumerate() {
        let mut words = [0u16; RECTANGLE_WORDS];
        for (word, bytes) in words.iter_mut().zip(chunk.as_chunks::<2>().0.iter()) {
            *word = u16::from_le_bytes([bytes[0], bytes[1]]);
        }
        rectangles.push(Rectangle { x: (descriptor.column as usize + index % per_row) * RECTANGLE_SIDE, y: (descriptor.row as usize + index / per_row) * RECTANGLE_SIDE, words });
    }

    Ok(rectangles)
}

/// An upload laid out as one image: `chunks_per_row` rectangles across, each
/// word read as its RGBA view. This is the 16bpp reading; a 4bpp or 8bpp payload
/// shows as noise because no field names its texture mode or palette.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UploadImage {
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
    /// `width * height` RGBA pixels, row-major.
    pub rgba: Vec<u8>,
}

/// An upload's words as one row-major grid, `chunks_per_row` rectangles across.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WordGrid {
    /// Grid width in VRAM words.
    pub width: usize,
    /// Grid height in VRAM rows.
    pub height: usize,
    /// `width * height` words, row-major.
    pub words: Vec<u16>,
}

/// Lays an upload's rectangles out in their own grid, without the VRAM clip.
pub fn word_grid(payload: &[u8], descriptor: Descriptor) -> Result<WordGrid> {
    let rectangles = decode(payload, descriptor)?;
    let per_row = usize::from(descriptor.chunks_per_row);
    let width = per_row * RECTANGLE_SIDE;
    let height = rectangles.len() / per_row * RECTANGLE_SIDE;
    let mut words = vec![0; width * height];
    for (index, rectangle) in rectangles.iter().enumerate() {
        let left = index % per_row * RECTANGLE_SIDE;
        let top = index / per_row * RECTANGLE_SIDE;
        for (row, line) in rectangle.words.as_chunks::<RECTANGLE_SIDE>().0.iter().enumerate() {
            let start = (top + row) * width + left;
            words[start..start + RECTANGLE_SIDE].copy_from_slice(line);
        }
    }
    Ok(WordGrid { width, height, words })
}

/// Lays an upload's rectangles out in their own grid, each word read as its RGBA
/// view (`clut::word_to_view`).
pub fn upload_image(payload: &[u8], descriptor: Descriptor) -> Result<UploadImage> {
    let grid = word_grid(payload, descriptor)?;
    let rgba = grid.words.iter().flat_map(|&word| super::clut::word_to_view(word)).collect();
    Ok(UploadImage { width: grid.width as u32, height: grid.height as u32, rgba })
}

/// Rebuilds a type-3 payload from a row-major word grid: the inverse of
/// [`word_grid`]. The grid is whole 32-by-32 rectangles, and they are written in
/// payload order.
pub fn payload_from_grid(width: usize, height: usize, words: &[u16]) -> Result<Vec<u8>> {
    let whole = width != 0 && height != 0 && width.is_multiple_of(RECTANGLE_SIDE) && height.is_multiple_of(RECTANGLE_SIDE);
    if !whole || words.len() != width * height {
        return Err(Error::VramGridShape { width, height, words: words.len() });
    }
    let mut payload = Vec::with_capacity(words.len() * 2);
    for top in (0..height).step_by(RECTANGLE_SIDE) {
        for left in (0..width).step_by(RECTANGLE_SIDE) {
            for row in top..top + RECTANGLE_SIDE {
                for &word in &words[row * width + left..][..RECTANGLE_SIDE] {
                    payload.extend_from_slice(&word.to_le_bytes());
                }
            }
        }
    }
    Ok(payload)
}

/// Reproduces a type-3 payload from its rectangles, in payload order.
pub fn encode(rectangles: &[Rectangle]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(rectangles.len() * RECTANGLE_BYTES);
    for rectangle in rectangles {
        for word in rectangle.words {
            payload.extend_from_slice(&word.to_le_bytes());
        }
    }

    payload
}

/// A 1024x512-word frame buffer.
pub struct Plane {
    words: Vec<u16>,
}

impl Plane {
    /// An all-zero frame buffer.
    pub fn new() -> Self {
        Self { words: vec![0; VRAM_WIDTH * VRAM_HEIGHT] }
    }

    /// Reads the word at column `x`, row `y`. Panics outside the plane.
    pub fn word(&self, x: usize, y: usize) -> u16 {
        self.words[y * VRAM_WIDTH + x]
    }

    /// Places rectangles that fit the frame buffer, in order, and returns how
    /// many it cannot place. A loader skips a rectangle whose 32x32
    /// extent leaves the frame buffer instead of clipping it.
    pub fn blit(&mut self, rectangles: &[Rectangle]) -> usize {
        let mut skipped = 0;
        for rectangle in rectangles {
            if rectangle.x + RECTANGLE_SIDE > VRAM_WIDTH || rectangle.y + RECTANGLE_SIDE > VRAM_HEIGHT {
                skipped += 1;
                continue;
            }
            for (row, line) in rectangle.words.as_chunks::<RECTANGLE_SIDE>().0.iter().enumerate() {
                let start = (rectangle.y + row) * VRAM_WIDTH + rectangle.x;
                self.words[start..start + RECTANGLE_SIDE].copy_from_slice(line);
            }
        }

        skipped
    }

    /// The plane as 16-bit grayscale PNG bytes, one sample per VRAM word
    /// (`0x0000` black to `0xffff` white).
    pub fn png(&self) -> Vec<u8> {
        let samples: Vec<u8> = self.words.iter().flat_map(|word| word.to_be_bytes()).collect();
        png::gray16_png(VRAM_WIDTH as u32, VRAM_HEIGHT as u32, &samples)
    }

    /// Writes the plane as a 16-bit grayscale PNG, one sample per VRAM word
    /// (`0x0000` black to `0xffff` white).
    pub fn write_png(&self, path: impl AsRef<Path>) -> io::Result<()> {
        let png = self.png();
        let mut output = BufWriter::new(File::create(path)?);
        output.write_all(&png)?;
        output.flush()
    }
}

impl Default for Plane {
    fn default() -> Self {
        Self::new()
    }
}
