# Library crates

Nine crates in this workspace — seven libraries, the `bof3` command and the asset editor —
alongside the public [bof3-player](https://github.com/raulcorreia7/bof3-player)
repository, which supplies the audio, disc and bundled-names libraries.

| Crate | What it is |
| --- | --- |
| `bof3-emi` | EMI container, game records and area formats, LZ77, cue tables. |
| `bof3-formats` | One module per entry format (codec, open files, description), the registry and the coverage table. |
| `bof3-assets` | The all-assets extractor: classify every file and EMI slot, write a tree. |
| `bof3-observe` | Runs the disc on a route in `psx-machine` and records how the game draws each texture. |
| `bof3-catalog` | The editor's rules over bytes: the game catalog, the table record layouts, the edit store and the rebuild plan. |
| `bof3-ffi` | C11 ABI bindings (`cdylib`, `staticlib`, `rlib`) and [include/bof3_tools.h](../crates/bof3-ffi/include/bof3_tools.h): 64 `BOF3_API` symbols over the disc, EMI, format, catalog and asset decoders. |
| `psx-render` | Draws field scenes with the GPU's texturing rules, offscreen through OpenGL ES (the `gles` feature) or in software ([ADR 0003](adr/0003-area-3d-rendering.md)). |
| `bof3` | The `bof3` command line; argument parsing and printing only. |
| `bof3-editor` | The `bof3-edit` desktop asset editor ([editor](editor.md)). |

Every first-party crate is MITNC-1.0; `cargo deny check` keeps dependencies permissive. The container
layout is in the [EMI format](https://raulcorreia7.github.io/bof3-wiki/formats/emi/). The
PlayStation formats inside the entries (VAB, SEP, VRAM, CLUT) are in
[psx-formats](https://github.com/raulcorreia7/bof3-player/blob/main/docs/crates.md#psx-formats).

## bof3-emi

The EMI container and the primitives the format modules share: packing, `emi.json` manifests, LZ77,
the record readers, the text codec, LZSS, the VRAM model with its load replay and the container
round trip (`verify`). Without the `std` feature the crate is
`no_std + alloc` and keeps the container table and the cue table, which the audio library reads. The
extractor validates the header, the table bounds, the payload bounds and the entry index before it
writes. The packer reproduces the retail fill bytes
([padding](https://raulcorreia7.github.io/bof3-wiki/formats/emi/#padding)). The packing
contract is in [the command line](cli.md#manifest-packing-contract).

## bof3-formats

One module per entry format, with the registry that selects and describes them. Each format
module owns its `Description` (name, selector, extension, evidence, round-trip check); the
registry lists them, so the classifier, the coverage table, the extractor and the editor read one
table instead of matching on formats. The rules a module follows are in
[ADR 0002](adr/0002-self-contained-formats.md). The coverage table runs every format's round trip
over the retail archives and pins the totals in `tests/retail_coverage.rs`.

Beside the formats it holds four shared modules that are not formats: `joins` (a texture's palette
rows, read over a whole archive), `text` (the string scan, the strings of a payload and the sources
of a string), `gltf`, and `field` (the area setup stream that places the actors, and the
executable's encounter zones and facing steps). The SoundFont conversion is in `vab::soundfont`, which is why the crate
depends on `bof3player` for the SPU envelope steps.

## bof3-observe

The game's own draws as evidence for the texture joins. It is not a format and no format imports
it. `run` boots the disc image in `psx-machine` (bof3-player, pinned by revision with the other
bof3-player crates), plays a `Route` (a TOML button script with RAM-write sweeps, `routes/*.toml`;
a step the game does not take boots the machine again), and joins the GPU log
to the EMI entries: `sources` maps each `Setloc` to the file read and each 32×32 upload to the
type-3 entry that holds it; `record` keeps an owner for every VRAM word and proves an entry's depth
when one entry wrote every word a textured draw samples. `cache` keeps the result per disc and route
below `build/cache/observe/`, and `compare` sets it against the archive and scene rules and lists
every type-3 upload of the disc with what joins it (`coverage`). A run uses
one thread. The retail test (`tests/retail.rs`, `BOF3_DISC_IMAGE`) pins the `new-game` route's
counts, its comparison with the rules and the disc's joined uploads. The editor and `bof3 observe` use it.

## bof3-assets

The all-assets extractor: reads the disc through `psx-cd`, classifies every file and every EMI slot
with `bof3-emi`, and writes one tree of assets plus `assets.jsonl` and `summary.txt`. The output
layout and the round trips are in [assets](assets.md); the types and joins are in the
[asset extraction format page](https://raulcorreia7.github.io/bof3-wiki/formats/assets/). The
tests run synthetic disc cases and, when the retail image is present, a pinned inventory of every
type and a digest of every stored byte; the retail cases skip without the disc.

The `codec` module is the table of conversions between stored bytes and an open form: one row
per type, with an export and an import op that name their files, options, error texts, default
extension and function. `bof3 assets export` and `import` parse their arguments with `clap` and
run the row of the type named, with `clap` deriving their `--help` text.

## bof3-ffi

The C11 ABI facade for non-Rust consumers (C/C++ native ports, scripting runtimes and Python
`ctypes`). The crate builds as `cdylib`, `staticlib` and `rlib`, paired with the hand-maintained
C11/C++ header [`crates/bof3-ffi/include/bof3_tools.h`](../crates/bof3-ffi/include/bof3_tools.h)
(`BOF3_ABI_VERSION` 1.0.0) exporting 64 `BOF3_API` symbols across six domains:

| Domain | Count | Surface |
| --- | --- | --- |
| Versioning, errors and buffers | 6 | `bof3_abi_version`, `bof3_version_string`, `bof3_status_name`, `bof3_last_error_message`, `bof3_clear_last_error`, `bof3_free_bytes` |
| Disc reader (`psx-cd`) | 6 | `bof3_disc_open`, `bof3_disc_close`, `bof3_disc_file_count`, `bof3_disc_file_info`, `bof3_disc_read_file`, `bof3_disc_read_file_at` |
| EMI, compression and text (`bof3-emi`) | 16 | Open/close/query/pack EMI archives, `bof3_emi_manifest_json`, `bof3_lz77_{decode,encode}`, `bof3_lzss_{decode,encode}`, `bof3_text_{decode,encode}` |
| Format registry and decoders (`bof3-formats`) | 22 | Format metadata/classifier, VRAM (`png`, `indexed_png`, `tim`, `words`), CLUT (`json`, `rgba`), area maps (`glb`, `obj`, `layout_json`), audio (`vab_decode_sf2`, `vab_decode_vag_wav`, `sep_decode_midi`), JSON tables (`message`, `game_tables`, `encounter`), sprites (`unpack`, `export_palettes_json`, `export_sheet`) |
| Asset codecs and derived outputs (`bof3-assets`) | 6 | `bof3_asset_codec_run`, `bof3_asset_codec_list_json`, `bof3_asset_derive`, `bof3_derived_list_{free,count,get}` |
| Game catalog (`bof3-catalog`) | 8 | `bof3_catalog_builder_{new,free,scan_archive,build}`, `bof3_catalog_from_disc`, `bof3_catalog_{free,entry_count,to_json}` |

ABI invariants:

- Opaque handles (`bof3_disc_t`, `bof3_emi_t`, `bof3_derived_list_t`, `bof3_catalog_builder_t`,
  `bof3_catalog_t`) with NULL-safe destructors.
- Fixed-width `bof3_status_t` status codes (`BOF3_OK` through `BOF3_ERR_INTERNAL_PANIC`) plus
  thread-local `bof3_last_error_message()` and `bof3_clear_last_error()`.
- Library-allocated `bof3_bytes_t` buffers released with `bof3_free_bytes()`.
- `catch_unwind` guards every FFI boundary so Rust panics return `BOF3_ERR_INTERNAL_PANIC` instead
  of unwinding into C or C++.

`cargo test --locked -p bof3-ffi` runs the Rust unit suite (`tests/ffi_rust.rs`) and
`tests/c_abi_smoke.rs`, which compiles and runs `tests/c_smoke.c` in strict C11 mode against both
`cdylib` and `staticlib`, checks C++11 header compatibility, and invokes the shared library through
Python `ctypes`.
