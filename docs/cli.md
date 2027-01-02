# The bof3 command line

`bof3` provides the `disc`, `emi` and `observe` commands, plus `assets`, `text` and `save` in the
default build (100% C++-free). Enabling `--features openbof-ffi` adds `openbof-verify
{memcard,emi,tim,vab}` for differential checks against a live C++23 `libopenbof_ffi.so`
([crates](crates.md#bof3-openbof-ffi)). The subcommands parse arguments and
print; the libraries hold the logic ([crates](crates.md)). `--help` lists each command's purpose,
every switch with its default, and runnable examples. A command with verbs (`disc extract`,
`emi pack`, `assets import texture`) has its own focused `--help`. Errors name what failed and the
next safe action.

Build the binary first ([build and test](build.md#build)); the examples run from the repository root with
`bin/bof3` and write below `build/`.

```sh
bin/bof3 --help
bin/bof3 disc extract -i "Breath of Fire III (USA).cue" -o build/disc
bin/bof3 emi list build/disc/BIN/BGM/BGM000.EMI
bin/bof3 assets extract-all -i "Breath of Fire III (USA).cue" -o build/extract
```

Switch names match across commands: `-i/--input`, `-o/--output`, `--list`, `--json`, `-q/--quiet`.
Without `-i`, a command that reads a disc image looks for one in `inputs/external`, then in `./disk`.

## disc

`disc` extracts, checksums, verifies and describes disc images.

```sh
bin/bof3 disc extract -i "Breath of Fire III (USA).cue" -o build/disc
bin/bof3 disc checksum -i dumps -o build/checksums.json
bin/bof3 disc verify -i dumps -o build/checksums.json
```

`extract` writes the folder's XML map to `DIR/IMAGE.xml`; `rebuild` writes a synthetic ISO of the top-level files, not a game disc; `checksum` hashes the `.bin`, `.cue`, `.img` and `.iso` files below `DIR`. `verify` exits 0 when every file matches, 1 on a mismatch and 2 on an
error.

## emi

`emi` lists and extracts EMI archives, packs an archive from files or a folder, and inspects image,
palette, bank and sequence entries. The container layout is in the
[EMI format](https://raulcorreia7.github.io/bof3-wiki/formats/emi/).

```sh
bin/bof3 emi list build/disc/BIN/BGM/BGM000.EMI
bin/bof3 emi extract build/disc/BIN/BGM/BGM000.EMI -o build/bgm000
bin/bof3 emi pack -o build/test.EMI build/src
bin/bof3 emi vram -i build/disc/BIN/BATTLE/BATL_DRA.EMI -o build/page.png
```

`bof3 emi ARCHIVE.EMI` extracts the archive. Every verb takes the archive as `-i/--input` or as the
first positional. `vram` decodes the type-3 uploads into one page set; `coverage` writes a JSONL table.

`extract` validates the header, the table bounds, the payload bounds and the entry index before it
writes. `-I` and `-X` filter the files of a folder pack (`-X` defaults to `emi.json`). A bare `-J` must be
the last argument, because the next argument is read as its path; without a value it means the
folder's `emi.json`.

### Manifest packing contract

`pack FOLDER -J [FILE]` loads and validates every named entry once, before it reads a payload or
creates the output. The manifest supplies each entry's type, RAM pointer and the archive version.
Without `-J`, `pack` guesses the type from the extension and loses the load addresses.
`extract -J` also writes each entry's `format` and `asset_type` from the format registry; `pack` ignores them.

- A name that is absolute, has a parent-directory component, is missing, is not a regular file, or
  resolves outside the canonical input folder (a symlink escape) fails the run with exit 2 and a
  message naming the entry. Two names that resolve to the same file inside the folder are both
  packed.
- `-d` runs the same validation, writes nothing and deletes nothing.
- An entry without a non-empty `name` is a metadata row and is not packed. Manifest order and
  duplicate names are kept, so a repeated name becomes a second archive entry with its own type and
  RAM pointer.
- Packing keeps its inputs by default. `-K/--no-keep` deletes the inputs that were validated and
  packed, once each. It resolves every path again first and refuses one that no longer resolves to
  itself inside the folder. A cleanup failure names the path, exits 2 and leaves the finished
  archive in place.
- `-i FILE...` keeps its caller-selected scope: those paths are validated as regular files and are
  the only ones cleanup deletes.

## assets

`assets` extracts assets from the disc and converts one asset between its stored bytes and an open
format. The types and the output layout are in [assets](assets.md).

```sh
bin/bof3 assets extract --only texture,palette -i "Breath of Fire III (USA).cue" -o build/art
bin/bof3 assets extract --only audio-sequence --audio-format ogg --mode modern -i "Breath of Fire III (USA).cue" -o build/music
bin/bof3 assets extract-all -i "Breath of Fire III (USA).cue" -o build/extract
bin/bof3 assets coverage -i "Breath of Fire III (USA).cue"
bin/bof3 assets coverage --ledger build/disc > ledger.json
```

`assets extract` writes to `build/game-assets` by default; `--mode raw` writes the stored bytes, `modern` the conversions, the default both; `--list` classifies everything and writes nothing; `--text-disc DIR` names the extracted disc the `text` type reads (default `build/disc`).

`assets types` lists every type and what it writes. `assets coverage [-i IMAGE]` reports which types
rebuild their own bytes ([round-trip coverage](assets.md#round-trip-coverage)).

`assets coverage --ledger DIR` reads an extracted disc and writes JSON to standard output.
Each entry has a disc-relative archive path, zero-based index, byte offset, size, SHA-256,
family and format. The path and index distinguish entries that share the same bytes.
The family totals count each flag separately.

- `raw_round_trip` means the whole archive repacks byte for byte, including padding.
- `typed_decoded` means the format codec reads and rebuilds the payload byte for byte.
  A codec can preserve fields whose meaning is unknown.
- `editable` means the typed entry has an asset import command for at least part of its format.
- `unknown` means no format rule matches. A recognized entry can still fail its codec check.

Add `--reconcile IMAGE` to `--ledger DIR` to compare each file against the original disc.
The JSON adds file slots in path order, LBAs, file hashes, audio track lengths in bytes and
half-open byte ranges. The inventory SHA-256 covers each path, a zero byte and the file's
lowercase SHA-256 in slot order. Archive ranges name the table, padding, a decoded resource
or an exclusion with its reason. Resource indices refer to entries in that file. Boot files
and streams have separate owners. Missing entries, overlaps, gaps and changed bytes fail the check.

The `text` type reads the extracted disc: it walks every `.EMI` archive below `--text-disc`, and each
payload that holds text writes `text/<disc path without .EMI>/<slot>.bin`, `<slot>.json` and
`<slot>.txt`, plus `text/index.jsonl`. `-i IMAGE` supplies the archive LBA for the JSON's disc offset.
`--list` prints the plan and every payload the scan drops. The file contents are in
[assets](assets.md#text).

### Converting one asset

`terrain`, `soundfont`, `tables` and `encounters` export; `export` and `import` take a type (`bof3 assets export --help` lists them). Each verb has focused help with its own switches and defaults, for example
`bof3 assets export texture --help` and `bof3 assets import disc --help`. Common export switches are
`-o/--output`, `--load-arg HEX`, `--depth 4|8`, `--palette CLUT_BLOCK`, `--palette-offset WORDS` and
`--index N`. Common import switches are `-o/--output`, `--payload PATH`, `--palette OUT`, `--base BLOCK`,
`--entry INDEX=FILE` and `--file PATH=FILE`.

```sh
bin/bof3 assets export texture payload.img --load-arg 0x0a081000 -o 7.png
bin/bof3 assets import texture 7.png -o payload.img
```

`terrain` writes `.glb` for a `.glb` output path and OBJ plus MTL otherwise. `soundfont` takes the header
and body that share a load argument. `import disc` replaces files of the disc by path
(`--file PATH=FILE`); a file cannot grow past its last sector. `import encounters` requires `--base`.
Import behavior and round-trip results are in [assets](assets.md#import).

### extract-all

`assets extract-all [-i IMAGE] [-o DIR] [--jobs N] [-q] [STEP...]` runs five steps and writes one
folder per step below `DIR` (default `build/extract`).

| Step            | Writes                                                          |
| --------------- | --------------------------------------------------------------- |
| `disc`          | the disc's files as stored                                      |
| `emi`           | each `.EMI` archive, one folder per archive, typed extensions   |
| `assets`        | classified payloads, the text, `assets.jsonl` and `summary.txt` |
| `assets-export` | terrain glTF, message JSON, SoundFont and MIDI                  |
| `audio`         | sample WAVs rendered by the audio library                       |

`DIR/index.json` and `DIR/index.md` list every file with its step, type, size and SHA-256. Named steps
rerun only those steps; the others keep their files and index rows. `assets` needs the folder the
`disc` step writes. Exit status 0 is success, 1 means a step had failures, and 2 an error.

## observe

`observe --route NAME|FILE.toml [-i IMAGE] [--root DIR] [--force] [-q] [--coverage]` boots the disc
image in `psx-machine`, plays the route and records which depth and CLUT row the game draws each
texture upload with ([editor](editor.md#observed-draws)). The result goes to
`DIR/build/cache/observe/<disc sha256>/<route>.json` (`DIR` defaults to the current folder; pass the
editor's project folder to share it); a fresh cache is read instead of running again unless
`--force`. The command prints the entries observed by archive, the sweep steps the game never
reached, and every row where a draw rule and the draws disagree. `--coverage`, with or without a
route, then lists every type-3 upload of the disc that no cached draw and no rule joins, with the
reason. `new-game`, `areas`, `menus` and `bosses` are built in.

A route is a TOML file: `name`, `frames`, `[[press]]` tables with `buttons`, `from`, `until`,
`every` and `hold`, and `[[sweep]]` tables. A sweep runs one step every `every` frames from frame
`at`, one per value of `values` (or `range = [first, end]`); each step writes its `[[sweep.write]]`
tables (`address`, `width` 1, 2 or 4, and `value`, else the step's value) before the frame runs.
With `until = { address, width, value }` the writes repeat every frame of the step until that RAM
holds `value` (else the step's value); a step that never gets there, or that stops the machine, is
played again from a new boot, then skipped. `fresh = true` starts every step after the first from a
new boot. The built-in routes are the examples.

```sh
bin/bof3 observe --route new-game --root my-mod
bin/bof3 observe --route areas --coverage --root my-mod
```

## text

`text inventory DISC` lists the text tables, controls and texture sheets on an extracted US disc as
JSON.

```sh
bin/bof3 text inventory build/disc
```

## save

`save list CARD`, `save show CARD --slot N` and `save set-level CARD --slot N --character NAME|NUMBER
--level L --disc DISC [--out FILE] [--dry-run] [--lossy]` read and edit the saves on a 128 KiB memory
card image (`.mcr`). `--disc` names a disc image or an extracted disc; the level growth, ability
types and new-game records come from it. A raise replays the game's level-ups with the current
master's modifiers. A lower rebuilds the stats from the new-game record, so the bonuses of earlier
masters and of stat items are lost; the command says so and writes only with `--lossy`. It drops only
the spells growth grants between the two levels. The current level changes nothing. Experience, live stats, the save
list's level and experience, and the checksum follow. The command refuses a save whose checksum,
level or capped stats it cannot account for. Without `--out` it edits the card in place after
copying it beside the card, with `.mcr` replaced by `.<timestamp>.bak`.

```sh
bin/bof3 save set-level card.mcr --slot 1 --character Ryu --level 1 --disc build/disc --dry-run
```
