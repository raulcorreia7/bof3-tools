# `bof3-openbof-ffi`

Thin Rust consumer over the coarse OpenBOF C11 ABI (`openbof/ffi.h`, `libopenbof_ffi.so`).

## C++23-first strangler boundary

Canonical native retail format parsing and PlayStation memory card codecs live in C++23 (`openbof_ffi`). This crate mirrors only the flat `#[repr(C)]` ABI structs, status codes, and constants, and gates `unsafe extern "C"` linkage behind the opt-in `live-ffi` Cargo feature.

- **Zero runtime dependencies**: Keeping `[dependencies]` empty prevents pulling Rust format parsers, audio stacks, or UI crates into callers of the C ABI boundary and keeps `tools/check-layers.py` clean.
- **Dev-only differential parity**: `psx-formats`, `emi`, and `bof3-formats` appear strictly under `[dev-dependencies]` so `tests/live_golden.rs` can verify Rust parse outputs directly against the live C++23 library on shared synthetic golden vectors without coupling the runtime crate.

## Parity coverage (`tests/live_golden.rs`)

| Fixture | Rust side | C++23 FFI side |
| --- | --- | --- |
| `synthetic.tim` | `psx_formats::gfx::tim::File` | `tim_inspect` (`mode`, `flags`, `has_clut`, CLUT & image coords/dimensions, pixel width/height) |
| `synthetic.emi` | `emi::Archive` (+ raw TOC `table_unknown`) | `emi_inspect`, `emi_entry_info` (`version`, `entry_count`, `sector_size`, `magic`, per-entry `offset`, `size`, `ram_ptr`, `first_word`, `file_type`, `table_unknown`) |
| `synthetic.vh` + `synthetic.vb` | `psx_formats::vab::Bank` | `vab_inspect` (`version`, `id`, `bank_bytes`, `header_bytes`, `body_bytes`, `program_blocks`, `tone_count`, `sample_count`, `adpcm_frames` as 16-byte SPU blocks) |
| `memcard_blank.mcr`, `memcard_one_slot.mcr` | Raw PS1 XOR/dir checks + `bof3_formats::save` | `memcard_validate`, `memcard_format_blank`, `memcard_frame_checksum`, `memcard_read_slot`, `memcard_write_slot` |

`bof3_formats::save` handles BoF3 `SaveData` blocks (`BASLUS-00422BOF3*` prefix and 16-bit byte sum at `+0x70`) rather than raw PS1 card formatting or 128-byte frame XOR checksums (which live in `psx-machine::memcard`). `tests/live_golden.rs` therefore verifies raw PS1 frame/directory parity on the golden `.mcr` fixtures and also round-trips a synthetic `BASLUS-00422BOF301` save written by C++23 back through `bof3_formats::save`.

## Library discovery

- **Rust (`build.rs`)**: when `--features live-ffi` is enabled, `build.rs` requires
  `OPENBOF_FFI_DIR` to point to the directory containing `libopenbof_ffi.so` (`.dylib` on macOS,
  `openbof_ffi.lib` on Windows) and sets `-Wl,-rpath` on Unix. It does not invoke `pkg-config`.
- **CMake**: the `openbof3` `FFI` install component provides `OpenBOFFFIConfig.cmake` under
  `share/cmake/OpenBOFFFI`, exporting `OpenBOF::FFI` (in-tree alias: `openbof::ffi`).
- **pkg-config**: the install component also provides `<libdir>/pkgconfig/openbof_ffi.pc`; set
  `PKG_CONFIG_PATH` to that directory to query `openbof_ffi`.

## Running the live differential suite

```sh
OPENBOF_FFI_DIR=/path/to/openbof_ffi/lib \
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
