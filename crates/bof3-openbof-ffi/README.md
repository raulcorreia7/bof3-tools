# `bof3-openbof-ffi`

Thin Rust consumer over the coarse OpenBOF C11 ABI (`openbof/ffi.h`, `libopenbof_ffi.so`).

## C++23-first strangler boundary

Canonical native retail format parsing and PlayStation memory card codecs live in C++23 (`openbof_ffi`). This crate mirrors only the flat `#[repr(C)]` ABI structs, status codes, and constants, and gates `unsafe extern "C"` linkage behind the opt-in `live-ffi` Cargo feature.

- **Zero runtime dependencies**: Keeping `[dependencies]` empty prevents pulling Rust format parsers, audio stacks, or UI crates into callers of the C ABI boundary and keeps `tools/check-layers.py` clean.
- **Dev-only differential parity**: `psx-formats`, `emi`, and `bof3-formats` appear strictly under `[dev-dependencies]` so `tests/live_golden.rs` can verify Rust parse outputs directly against the live C++23 library on shared synthetic golden vectors without coupling the runtime crate.

## Parity coverage (`tests/live_golden.rs`)

| Fixture | Rust side | C++23 FFI side |
| --- | --- | --- |
| `synthetic.tim` + synthetic 4/8/15/24bpp TIMs | `psx_formats::gfx::tim::File` + `psx_formats::gfx::clut::word_to_view` | `tim_inspect`, `tim_decode_rgba8` (metadata + bit-exact RGBA8888 pixel parity) |
| `synthetic.emi` | `emi::Archive` (+ raw TOC `table_unknown`) | `emi_inspect`, `emi_entry_info`, `emi_extract_entry` (metadata + bit-exact per-entry payload bytes) |
| `synthetic.vh` + `synthetic.vb` + synthetic ADPCM edge vectors | `psx_formats::vab::Bank` + `psx_formats::adpcm::decode_block` | `vab_inspect`, `vab_sample_info`, `vab_decode_sample_pcm16` (metadata, offsets/sizes, bit-exact PCM16 including reserved `shift > 12 -> 9` and `filter > 4 -> 0`) |
| `memcard_blank.mcr`, `memcard_one_slot.mcr` | Raw PS1 XOR/dir checks + `bof3_formats::save` | `memcard_validate`, `memcard_format_blank`, `memcard_frame_checksum`, `memcard_read_slot`, `memcard_write_slot` |

`bof3_formats::save` handles BoF3 `SaveData` blocks (`BASLUS-00422BOF3*` prefix and 16-bit byte sum at `+0x70`) rather than raw PS1 card formatting or 128-byte frame XOR checksums (which live in `psx-machine::memcard`). `tests/live_golden.rs` therefore verifies raw PS1 frame/directory parity on the golden `.mcr` fixtures and also round-trips a synthetic `BASLUS-00422BOF301` save written by C++23 back through `bof3_formats::save`.

## Library discovery

- **Rust (`build.rs`, ABI v2)**: when `--features live-ffi` (or `bof3 --features openbof-ffi`) is
  enabled, `build.rs` checks `OPENBOF_FFI_DIR` first; if unset, it invokes
  `pkg-config --variable=libdir openbof_ffi` (using `PKG_CONFIG_PATH`, zero extra crate deps). It
  verifies `libopenbof_ffi.so` (`.dylib` on macOS, `openbof_ffi.lib` on Windows) exists and sets
  `rustc-link-search`, `rustc-link-lib`, and `-Wl,-rpath` on Unix.
- **CMake**: the `openbof3` `FFI` install component provides `OpenBOFFFIConfig.cmake` under
  `share/cmake/OpenBOFFFI`, exporting `OpenBOF::FFI` (in-tree alias: `openbof::ffi`).
- **pkg-config**: the install component also provides `<libdir>/pkgconfig/openbof_ffi.pc`; set
  `PKG_CONFIG_PATH` to that directory to query `openbof_ffi`.

## Running the live differential suite

```sh
# Via explicit library directory:
OPENBOF_FFI_DIR=/path/to/openbof_ffi/lib \
BOF3_GOLDEN_DIR=/path/to/fixtures/golden \
cargo test -p bof3-openbof-ffi --features live-ffi

# Or via pkg-config auto-discovery:
PKG_CONFIG_PATH=/path/to/openbof_ffi/lib/pkgconfig \
BOF3_GOLDEN_DIR=/path/to/fixtures/golden \
cargo test -p bof3-openbof-ffi --features live-ffi
```

## Optional CLI integration (`bof3 openbof-verify`)

The default `bof3` CLI stays 100% C++-free. Enabling `--features openbof-ffi` links
`bof3-openbof-ffi/live-ffi` and adds `bof3 openbof-verify {memcard,emi,tim,vab}` (exit `0` on
match/valid, `1` on mismatch/invalid, `2` on I/O or parse error):

```sh
OPENBOF_FFI_DIR=/path/to/openbof_ffi/lib \
BOF3_GOLDEN_DIR=/path/to/fixtures/golden \
cargo test -p bof3 --features openbof-ffi
```
