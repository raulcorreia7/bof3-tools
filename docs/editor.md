# Asset editor and modern studio (`bof3-edit`)

What `bof3-studio` (`gui/bof3-studio`, binary `bof3-edit`) offers for each EMI entry format that
`bof3_formats::classify` knows.

## Cross-platform Axum Studio (default)

By default, `bof3-edit` runs headless with zero GPU or Vulkan requirement and serves an Axum 0.8
HTTP + binary WebSocket (`B3FR`) + SSE Studio API (`/api/v1/studio/*`) consumed by the converged
Svelte 5 Studio workbench in [BOF3 Previews](https://raulcorreia7.github.io/bof3-previews/). It
covers Catalog & Dedup, 2D Sprite & PBR, 3D Area Viewport, Data Tables, Text & L10n, Lighting &
Weather, Audio & Media (XA/STR/CD-DA), Save / MemCard (`.mcr`/`.mcd`/`.srm`), Luau (`full_moon` AST
validation) & Hex, and Live Engine (`EngineHostFactory::auto_connect()`):

```sh
# Zero-friction launch using one unified data folder (auto-discovers disc/, mods/, saves/, vfs/, slices/, projects/)
bin/bof3-edit serve --data-dir ./bof3-data --open

# Or set BOF3_DATA_DIR once in your shell
export BOF3_DATA_DIR=./bof3-data
bin/bof3-edit serve --open

# Explicit flags always override --data-dir / BOF3_DATA_DIR
bin/bof3-edit serve --disc build/disc --workspace my-workspace --bind 127.0.0.1:8765 --open

# Convert legacy EMI/TIM archives into a SHA-256 content-addressed deduplicated workspace
bin/bof3-edit export build/disc my-workspace

# Audit or compact orphan blobs in the deduplicated workspace
bin/bof3-edit dedup my-workspace --compact

# Author an unrestricted modern spritesheet (zero 16-color, VRAM, or frame caps)
bin/bof3-edit spritesheet new my-workspace/sprites/ryu_hd ryu_hd 256 256 30 16

# Generate ComfyUI API prompt JSON or chaiNNer .chn batch templates
bin/bof3-edit workflow comfyui upscale input.png 4x-AnimeSharp.pth
bin/bof3-edit workflow chainner pbr_maps assets/ model.pth

# Export the workspace directly into a schema = 1 .zip mod pack (blocks 60fps opening movies)
bin/bof3-edit pack my-workspace dist/custom-pack.zip custom-pack "Custom Pack" 1.0.0
```

## Optional C11 live editor FFI host

Enable `--features editor-ffi` to dynamically load an external C11 `engine_editor_*` ABI v1 shared
library via `OPENBOF_EDITOR_HOST`, falling back automatically to `BOF3_DEV_HOST_EXE` or the
offline mock host:

```sh
cargo build --release --locked -p bof3-studio --features editor-ffi
```

The legacy GPUI desktop window has been retired in favor of the headless Axum server and the
converged browser Studio workbench (plus pure-Rust `bof3-studio-wasm` modpack cookers).

The row is
finished when it has a view, an edit where the format allows one, a byte-exact save, and a test that
proves the round trip, or a stated reason why one of them is missing.

Every format has the Info and Hex views. Hex edits any byte, and every edit goes through the
project, so saving writes `edits/<archive>/<index>.bin` and **Export** rebuilds the archive and reads
it back. A move in the Layout view is saved as `edits/<archive>/<index>.load`, the entry's load
argument in hex. An entry no view changes keeps its stored bytes and its disc load argument.

## Run and views

```sh
bin/bof3-edit build/disc my-mod
```

The first argument is an extracted disc (the folder that holds `BIN/`), the second a project folder. The
editor only reads the disc. Edits are saved to `my-mod/edits/`, and **Project → Export** rebuilds each
edited archive into `my-mod/disc/`, then reads it back to confirm that it holds exactly the edited
payloads.

The left panel has two trees, switched at its top (**Game** and **Disc**) and remembered in the project
folder. **Game** is the catalog: characters, enemies and bosses, areas and maps, battle, interface,
audio, text, data tables, movies and other, each with its entry count, in the game's own order (area
number, enemy bank, boss, spell effect). Every entry of every archive is in it once, and a name no rule
places is under Unsorted with the reason. **Disc** is the file tree. The filter works in both, and
each line opens the views below. [Game catalog](#game-catalog) says how the catalog files an entry.

| View | Entries | What you can do |
| --- | --- | --- |
| Info | every entry | type, load address, size, format and what is known about it |
| Hex | every entry | edit bytes; read and write the value at the cursor as any int width |
| Texture | VRAM uploads | view at 4, 8 or 16 bits with a palette row a draw rule joins in the scene that loads it, or pick one; a ranked depth and row suggestion when no rule joins; paint |
| VRAM | VRAM uploads, palette banks | the whole 1024×512 VRAM of a field, world-map, menu, battle or effect scene, replayed from its archives; each region outlined with the entry that wrote it; decode any region at any depth with any CLUT row; export PNG |
| Palette | palette banks | edit any color's 5-bit channels and semi-transparency bit |
| Tables | `ETC/GAME.EMI` entry 0, `ETC/START.EMI` entry 8, area encounter blocks, actor definitions, cue tables, VAB headers | spreadsheets of items, equipment, shops, abilities, level growth, party members, encounters, enemies and their AI blocks, actor definitions, sound cues, and a sound bank's programs and tones; drops, equipment, skills and encounter slots show the name they point at |
| Text | message banks, any strings | rewrite a string in place (it must fit its old bytes); preview it as message windows with pages, lines and colours |
| Sound | VAB banks, sequence packages | play samples, tones at a chosen note and sequences through the audio library's SPU, in stereo (with the archive's own bank and your edits); export a raw sample as WAVE, SoundFont and MIDI; replace a sample from WAVE; edit a sequence's resolution, tempo and time signature; import a sequence from MIDI |
| Map | area map bundles | the map from above, textured from its area's replayed VRAM or coloured by tile bank and height; export the textured map as PNG; edit a cell's corner heights |
| 3D | area map bundles | the area as the field renderer draws it, through a free or the game's camera, drawn with OpenGL ES or in software; layers for exits, cell codes, the battle grid, encounter zones and actors; paint codes and battle values, raise cells, edit tile descriptors, move and turn actors, edit encounter rows; export and import glTF |
| Sprite bank | character sprite banks, raw or LZ77 | play each section's animations at the game's tick (loop, once, reverse; step by tick or step) with the frame stitched through VRAM and its cells outlined; the frame sheet; edit any palette colour; export and import a PNG sprite sheet with Aseprite JSON |
| Formation | area encounter blocks | each encounter's enemies placed as the field places them for battle, drawn through the area's VRAM and animated, for each scroll direction |
| Cell grid | area 4-bit cell grids | the grid over the map's width and height; paint any cell's value |
| Script | area, battle and magic-effect script banks | each record's animation stream one op per line: `show` a frame for its ticks, `jump` to a labelled step; edit any operand or cell; add or remove a step at the end of a stream; export and import the bank as text |
| Decoded | cue, scene, area, battle and magic-effect script, palette, LZ77 | the decoder's structured reading |

`Ctrl+Z` and `Ctrl+Y` undo and redo; `Ctrl+S` saves and `Ctrl+E` exports. The editor uses the system's fonts; set `BOF3_EDIT_FONT` (and `BOF3_EDIT_MONO`) to the name of an installed font
family to use another one.

## Game catalog

The left panel's **Game** tree files every entry of the disc once, the way the developers keep their
assets. `crates/bof3-catalog/src/catalog.rs` holds the rules (re-exported by
`gui/bof3-studio/src/catalog.rs`); each cites its decomp symbol
(`include/sys/cd_format.h` `EMI_SLOT_*`, `EMI_FAMILY_*`) or format doc. An entry goes to the first match:

1. A fixed game table (`ETC/GAME.EMI` entry 0, `ETC/START.EMI` entry 8, found by the editor's table
   sheets) goes to **Data tables**; the line names the sheets and, for the party, the characters.
2. Its format, when the archive that holds it is not its owner: encounter tables to Enemies and bosses
   (formations), auxiliary windows to Interface, shared resource tables to Text.
3. Its archive's family: `PL`, `PLP`, `BPLD`, `BPLU` and the other `BPLCHAR` banks to Characters;
   `ENEMY` and `BOSS` to Enemies and bosses; `AREA` to Areas and maps; the `BATTLE` block, `MAGIC` and
   `KAIZAR` to Battle; `START`, `STATUS`, `SHOP`, `FIRST`, `ENDKANJI` and `GAME` to Interface; `BGM*` and
   the area sound banks to Audio; `DEMO`, `SCENA*` and the ETC programs to Movies and other.
4. Otherwise **Unsorted**, with the reason as the section title (`MTEST` and `RTEST` have no caller in
   the decomp).

Archives sort in the disc's order, which is the order of the slot ids, and numbered series count up.
Area message tables stay with their area. The digits of the character sprites' name (`PL012`) are read as
`CharacterId` values (`include/game/character.h`) to name its party; the name is the only evidence, so
the catalog does not claim more than the title. The retail test `tests/catalog.rs` pins 6,344 entries in
880 archives, each filed once.

## Formats

The counts are the US disc's 6,344 entries in 880 archives. "Retail" tests skip without
`BOF3_DISC_DIR` (and fail under `BOF3_REQUIRE_RETAIL=1`).

| Format | Entries | View | Edit | Round-trip test | Gap or reason |
| --- | ---: | --- | --- | --- | --- |
| VRAM texture upload (type 3) | 593 | Texture: 4, 8 or 16 bpp, opened at the depth and row a route saw the game draw it with, else a row a rule joins in the scene that loads it, else 16 bpp with the reason; a ranked suggestion or a chosen row; export and import a TIM; VRAM: the scene's whole frame buffer, each region labelled by its entry, any region decoded at any depth with any CLUT row of the scene, exported as PNG | paint texels | retail: words back to the payload, 593/593; every upload of an archive a default scene loads shows in VRAM, except FIRST entry 4 | 464 of 593 are joined with the built-in routes cached (452 with `new-game` alone). The rules: every area scene record names its actors' sheet (`Area_SceneSelectRecord` copies the page, sheet row, CLUT selector and palette type that `Area_DrawObjectSprite` and `Area_BuildClut` draw with), which joins the actor sheet of 198 of the 200 areas; the literal sites, among them `BATL_DRA` entry 0, `BATL_OVR` entry 1, 32 `BMAGIC` effects (a literal page and CLUT in the effect's overlay) and the menu portrait sheets (`Menu_DrawPortrait`'s atlas, read from the overlay); the battle icon page (256, 256) of `func_801D7D10` is written by no upload, and the scenario controllers' sites (`SCENA00`) draw over whichever area is loaded, so neither joins; the built-in routes draw 267 (see [Observed draws](#observed-draws); `bof3 observe --coverage` lists the rest with the reason); the rest show a suggestion, never applied. FIRST entry 12 covers all of entry 4. `SCENA17` and `ENDKANJI` replay in the two Ending scenes (`Scene_EnterSaveArea`, then `func_801F77B4`'s stream); palettes actors stage with `GFX_LoadPalette` are not replayed |
| CLUT block | 620 | Palette, Decoded; VRAM: where the scene's palette upload puts it | colour channels and STP bit | retail: an edit rewrites only its colour word, 620/620 blocks | none |
| VRAM layout (type 3 and CLUT block) | 593 + 620 | Layout: the scene's texture and palette placements as labelled rectangles in the frame buffer, with each entry's depth, the draw sites that read it and its collisions in red | move a texture by column and row (its load argument), or a bank by its palette-arena address; back to the disc's value | retail: AREA024 lays out, and a move and its reverse rebuild the archive byte for byte; synthetic: moves, undo, save and rebuild | a placement the game sets in code cannot move and is shown grey with its reason: palette words of a compressed bank, uploads by named code. Draw sites in the executable and overlays name pages and rows as literals; a move changes the data only |
| VAB header (type 6) | 1,020 | Sound: samples, programs and tones; Tables: bank, programs, tones | master volume and pan, every program and tone field | retail: every sheet rewrites its bytes | none; the counts and sizes that lay out the header are not editable |
| VAB body (type 7) | 1,020 | Sound: play a sample as the audio library auditions it; play a tone alone or its program at a chosen note, held one pass of the sample (1 to 20 s) then released; all through the library's sound driver and SPU, in stereo at 44.1 kHz; export the raw sample as WAVE, and SoundFont | replace a sample from a mono 16-bit 44.1 kHz WAVE file; the header's size table and bank size follow, in one undo step | retail: every sample put back in place keeps the header and body, 8,330/8,330; every sample and tone of `BATL_SE.EMI` plays in stereo at 44.1 kHz | none; ADPCM is lossy, so a WAVE export imported back is close, not exact |
| SEP sequence package (type 10) | 119 | Sound: play with the archive's bank through the library's sound driver, in stereo, export MIDI | each sequence's resolution, tempo and time signature; import a sequence from MIDI | retail: playback; every sequence's MIDI imports back to its bytes, 476/476 | none |
| Character sprites, LZ77 (type 1) | 65 | Character sprites: each section's animations played at the game's tick (33.4 ms) with play, pause, tick, step, restart, loop, once and reverse; each frame stitched through the VRAM model with its cells, frame box and actor position outlined; the frame sheet with the cells it cuts; the steps with their times and jumps; the palettes | palette colours; import a PNG sprite sheet with Aseprite JSON, exported from the view or `bof3 assets export sprite-sheet` | retail: every bank decodes and encodes to its bytes; every section's sheet imports back to the stored section, 273/273; a colour edit keeps the rest of the bank, 141/141 | a battle bank (`BPLD`, `BPLU`) is placed by `Party_LoadMemberSprite` through `Party_BuildBattlers(PARTY_ORDER_BATTLE)` and drawn with palette 0, as a field bank; the battle slot, a run-time choice, moves the sheet row and CLUT, not the colours. All 141 banks draw with the palette the game stages: 38 battle and 19 field entries through `Party_LoadMemberSprite` (palette 0; a field bank's palette 1 is the leader's, staged by `func_8019C664`), the 83 form banks of `BPLCHAR` (`DRG`, `RYU`, `REI`, `PAPY`, `BRT`, `CRYU`, `RT`), which `Battle_StartCharacterLoad` (`emi/battle/battle/03@0x801E7948`) streams and `func_801E7634` stages at palette 0 of the battler's section, and `ETC/START.EMI` entry 7, which the camp menu's `func_801E3EC4` places through `Party_LoadMemberSprite`. Cell texels past the sheet and indices past the palette depend on the running game's VRAM and are counted, not drawn |
| Character sprites, raw | 76 | Character sprites, as above | as above | retail, as above | as above |
| Area message table | 200 | Text: records, message-window preview; Compose: each message in the game's font and window frame, page by page, with the choice panel, the window's placement from `{BOX}` and warnings for text past the window, lines below it and glyphs the font lacks | rewrite a string in place; Compose rewrites a message and rebuilds the bank, refused for text that does not encode, an empty message or a bank past `0xA000` bytes | retail: 165 banks, 10,510 messages and 18,540 pages lay out and render; every bank rebuilds from its messages and from its PO catalogue, 165/165; every drawn glyph but byte `FF` has a picture in the font | text a name or variable code reads at run time (`{INSERT}`, `{GOTO}`, `{VAR}`, `{LINK}`) is drawn as a placeholder as wide as the game could print it; `{OFFSET}` text is drawn at its cursor, not its animated place; no portrait, because no message code selects a face sheet; the window is drawn over black, not the field |
| Area cell grid | 191 | Cell grid over the map size | paint a cell's nibble | retail: a repaint keeps the payload | none; the values have no names yet |
| Area script table | 200 | Script: each section's records, each record's ops (`show` a frame for its ticks, `jump` to a labelled step, a click on the label picks the step), its frames' cells and its padding; Decoded tree; export and import the bank as text | every op operand and cell field in place; a step added or removed at the end of a stream, with its jumps checked | retail: the ops encode to the stored bytes and the text imports to them, 200/200; an operand edit rewrites one byte and undone gives the stored bytes, 282/282 banks of the three formats | a record is an animation stream (`Actor_SeekScript`), not event bytecode. Steps change at the end of a stream only, because game code names stream positions; no edit may grow the bank past its stored size |
| Battle script table | 42 | Script and Decoded, as the area script table | as the area script table | retail: as the area script table, 42/42 | as the area script table; 84 shows name a frame past their frame table, whose cells the game reads from past the bank |
| Area actor definitions | 200 | Tables, Decoded | every sheet cell | retail: every sheet rewrites its bytes | none |
| Area encounters and enemies | 200 | Tables: encounters, enemies, enemy AI; Formation: each encounter's enemies at the cells `Area_PlaceEncounterEnemies` gives them for a chosen scroll direction, drawn from the scene record `Battle_InitEnemy` looks up through the area's replayed VRAM and played at the game's tick | every sheet cell | retail: every sheet rewrites its bytes; 599 formations place their 1,872 enemies, 1,780 find a scene record and a stream, and all 16,322 frames of those streams draw with no texel past an upload | the spawn roll, a blocked cell and the record the battle plays (`func_801E2314`) are run-time choices: every slot is kept, the first cell is shown and the script entry is picked; 92 enemies name a scene id the area's table lacks |
| Area map bundle | 200 | Map: cells textured from the area's replayed VRAM, or by texture page and height; 3D: the terrain with its walls, grey levels and blend modes (`func_801530D0`, `func_80155560`) through a free or the game's camera, with layers for exits, cell codes, the battle grid, encounter zones and actor markers, each record and its reader shown under the pointer | corner heights, raise and lower, cell codes, battle grid values, descriptor fields (shared by every cell that names the descriptor); an actor's cell, facing and scene id in the area program; encounter rows; export glTF with `cells`, `actors` and `encounters` nodes and vertex colours, import its heights and actor places | retail: decode and encode, 200/200; all 688,118 cells with a tile find their page and CLUT row; 200/200 areas read, draw and texture in 3D, 5,280 actors, 666 zone rows; 32,220 unchanged edits rebuild byte for byte; 200/200 glTF exports import back byte for byte; a code and a facing edit change one byte each and undo restores them | actors are markers: the field sprite draw (`Area_DrawObjectSprite`) is not decoded. Encounter zones are in `SLUS_004.22`, which the project does not rebuild, so they are read only. Exit targets (`AreaLoad` +0x20) are not decoded. A position stays inside the map and a scene id must be a row of the area's scene table |
| Area auxiliary module window | 9 | Info: module id and body size | Hex only | n/a | area049's window is code, changed in the decompilation; the other eight hold data whose layout is not traced |
| Shared resource table | 44 | Text, Info: id groups | strings in place | retail: strings | none |
| Type-8 cue table | 904 | Tables, Decoded | every sheet cell | retail: every sheet rewrites its bytes | none |
| Magic-effect script table (`0x800C3800` or `0x8003B800`) | 40 | Script and Decoded, as the area script table, with one section | as the area script table | retail: as the area script table, 40/40 | as the area script table; 23 records are empty and show as raw |
| Code image | 548 | Info and Hex; `ETC/GAME.EMI` entry 0 also Tables | Hex; the game tables | retail: sheets | code is changed in the decompilation and rebuilt, not here |
| Reserve (all-zero payload) | 53 | Info and Hex | Hex only | n/a | the payload carries no data; the loader only reserves the space |
| Unclassified | 0 | Info and Hex | Hex only | n/a | no retail entry; types 2 and 9 never occur on the disc |

## Observed draws

The Texture view uses the game's own draws as evidence. **Routes → Run NAME** boots the disc image
in `psx-machine` and plays a route (`crates/bof3-observe/routes/*.toml`) in a background
thread, with its progress and **Cancel** on the Routes line; the window keeps working. While it runs,
`bof3-observe` follows the files the game reads (`Setloc`), names the type-3 entry each 32×32 upload
came from, and joins every textured draw to the entry whose uploads wrote all the VRAM words its page
and UVs sample. Such a draw proves the entry's depth; its CLUT attribute names the palette row, and the
entry that wrote the row is named when its words match (a type-3 upload, or a type-0 bank in the
palette arena).

The view opens an entry at the most-drawn depth and row a cached route saw, with the evidence line
`Observed: route new-game, frame N, GP0(2Ch); D draws; CLUT X,Y written by ARCHIVE #SLOT`. Every
observed row is in the colour chooser beside the joined rows. A named bank's row is read from the
project, so a palette edit shows; an unnamed row keeps the words the draw found. A rule that names
another row is shown on the same line, not silently dropped. With no observation the order stays:
a joined row, then 16 bpp with the reason and the suggestion.

The disc image is the one `BOF3_DISC_IMAGE` names, else the image in `inputs/external/` or `disk/`
of the nearest folder above the disc folder. Results are a cache, never project edits:
`<project>/build/cache/observe/<disc data-track sha256>/<route>.json`. A cache made by another
`psx-machine` revision or workspace version (from `Cargo.lock`), another route text or another file layout is not read.
`bof3 observe` writes the same file ([command line](cli.md#observe)).

A route is a button script, and a route that must reach many scenes also sweeps the game's own
requests through RAM: at each step it writes the fields field code writes before a request (an area
id and `GAME_REQUEST_AREA_CHANGE`, an encounter and `GAME_REQUEST_BATTLE`, a menu request), every
frame until a game variable shows the request taken. A step the game does not take, or one that
stops the machine, is played again from a new boot that replays the frames before the sweep, then
skipped; the cache lists the steps never reached. An evidence line names the step
(`route areas step 37`).

| Route | Frames | Time | What it reaches | Entries drawn |
| --- | ---: | ---: | --- | ---: |
| `new-game` | 8,100 | 25 s | the opening, AREA024 and the first boss battle (`BOSS001`) | 14 |
| `areas` | 98,400 | 8 min | every area id 0-199 from the opening's first field, 480 frames each; 37 new boots | 257 in 192 archives |
| `menus` | 8,400 | 1 min | the camp menu, a shop, the ability and the master's menus (`STATUS`, `SHOP`, `BATE`, `SHISU`) | 17 |
| `bosses` | 68,400 | 18 min | one scripted battle per boss archive (40), each from a new boot | 15 |

The times are a release build running the four routes at once. With all four cached, 464 of the
593 type-3 uploads are joined, 267 of them by a draw; where an area scene record and a draw both
name an actor sheet, the depths agree everywhere. A boss archive's upload (64×256 words at
(832, 256)) is never drawn alone: every boss battle samples it together with words other uploads
wrote.

`bof3 observe --coverage` lists every type-3 upload with the draw or rule that joins it, from every
cached route, and the reason for each one nothing joins ([command line](cli.md#observe)).

## Shell

Undo and redo cover every view; a drag, a typed field or an import is one step. The status line says
`unsaved`, and closing the project or the window asks to save or discard. Each view reports a decoder
error for a malformed entry; a test draws every view of every format over an empty, a short and a
noise payload.

Playback opens the output device at 44.1 kHz when it offers that, else resamples the clip with
[rubato](https://crates.io/crates/rubato). XA audio, STR video and CD-DA tracks are not EMI entries
and stay with the `bof3` command line.
