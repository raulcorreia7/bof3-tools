# Cooked assets

The offline `bof3_assets::cook` functions take the catalog id and a decoded source.
The output keeps that id across edits. Its files sort by relative name and carry
no paths to the disc. Keep the original entry for edits and undo.

## Indexed art

Use `upload` with a palette row from `joined_rows`, or `indexed` for unpacked
texels and a known palette. The output has two representations. All integers
are little endian and texels run left to right from the top row.

- `image.idx` starts with `IDX1` and three u32 values for width, height and
  palette length. The u16 palette words include the mask bit. One byte per
  texel selects a word. An upload also gives the original bit depth, word
  position and palette coordinates in `placement.json` version 1.
- The interim `image.tex` starts with `TEX1` and u32 width and height in pixels.
  RGBA8 follows. Word zero has alpha 0, masked words have alpha 128 and
  other words have alpha 255. Actual blending depends on the draw call.

Call `sprites` once per section with the cell sizes and the selected palette.
Each sheet has its own pair of files. In `sprite.json` version 1, each record
selects a sheet, clip and mirror flag. Each clip has a step stream and frames.
Each step gives a frame and ticks. On forward advance, a jump uses the frame
as a step index once, then shows the target frame for its ticks. A jump to
itself therefore still displays a frame. One tick lasts 1001/30000 s.
Frames list cells in draw order. Each cell has an offset from the actor,
a source rectangle in texels and a horizontal flip. Clamp sampling to the
rectangle. Palettes are arrays of original words in source order. The cooker
rejects records that need texels outside their sheet or palette.
