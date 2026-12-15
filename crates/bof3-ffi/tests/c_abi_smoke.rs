//! Compiles and executes the strict C11 smoke test (`tests/c_smoke.c`) against both
//! `cdylib` and `staticlib` outputs of `bof3-ffi`, checks C++11 header compatibility,
//! and verifies Python `ctypes` can load and invoke the shared library.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use bof3_emi::fixtures::archive_at;
use bof3_emi::{TYPE_SEP, TYPE_VAB_BODY, TYPE_VAB_HEADER, TYPE_VRAM};
use bof3_formats::map::{Cell, ListRecord, MapBundle, MapCell, MapObject, TileQuad, TileRect};
use bof3_formats::message::table as msg_table;
use psx_formats::fixtures::{tiny_bank, tiny_sep};

const VRAM_LOAD_ARG: u32 = (22 << 24) | (8 << 16) | (1 << 8);
const CLUT_LOAD_ARG: u32 = 0x8003_3800;
const MAP_LOAD_ARG: u32 = 0x8010_4000;
const MSG_LOAD_ARG: u32 = 0x8001_0000;

fn out_dir(test: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create test output dir");
    dir
}

fn synthetic_emi_archive() -> Vec<u8> {
    let (vh, vb) = tiny_bank();
    let sep = tiny_sep();
    let clut: Vec<u8> = (0..16u16).flat_map(|i| (0x8000 | (i << 10) | (i << 5) | i).to_le_bytes()).collect();
    let vram: Vec<u8> = (0..2 * 1024u16).flat_map(|word| word.wrapping_mul(7).to_le_bytes()).collect();
    let mut rects: [Vec<TileRect>; 4] = Default::default();
    rects[0].push(TileRect { u: 1, v: 2, du: 3, dv: 4 });
    let mut quads: [Vec<TileQuad>; 4] = Default::default();
    quads[1].push(TileQuad { uvs: [[1, 2], [3, 4], [5, 6], [7, 8]] });
    let map = MapBundle {
        width: 2,
        height: 2,
        colour: [0x1234, 0x5678],
        scroll_seat: 9,
        cells: vec![Cell { heights: [1, 2, 3, 4] }, Cell { heights: [-1, -2, -3, -4] }, Cell { heights: [0, 0, 0, 0] }, Cell { heights: [5, 6, 7, 8] }],
        codes: vec![1, 2, 3, 4],
        grid: vec![0, 1, 2, 3],
        records: vec![0x0000_0001, 0x0000_0002],
        rects,
        quads,
        list_a: vec![ListRecord { opcode: 1, head: [2, 3], operands: vec![4] }],
        list_b: vec![ListRecord { opcode: 5, head: [6, 7], operands: vec![] }],
        objects: vec![MapObject { tag: 0x1234, words: vec![0x5678] }],
        cells_24: vec![MapCell { y: 1, x: 2, records: vec![ListRecord { opcode: 9, head: [0, 0], operands: vec![] }] }],
        heights: Some(vec![1, 2, 3, 4]),
        reserved: [0, 0, 0, 0, 0],
    }
    .encode();
    let first = bof3_emi::text::codec::encode(bof3_emi::text::codec::Encoding::Message, "Hello{END}").unwrap();
    let second = bof3_emi::text::codec::encode(bof3_emi::text::codec::Encoding::Message, "Ryu{END}").unwrap();
    let msg = msg_table::build(&msg_table::Table { messages: vec![first, second], slots: vec![Some(0), Some(1)] }).unwrap();
    archive_at(&[
        (TYPE_VAB_HEADER, 0x8010_0000, &vh),
        (TYPE_VAB_BODY, 0x8010_0000, &vb),
        (TYPE_SEP, 0, &sep),
        (0, CLUT_LOAD_ARG, &clut),
        (TYPE_VRAM, VRAM_LOAD_ARG, &vram),
        (0, MAP_LOAD_ARG, &map),
        (0, MSG_LOAD_ARG, &msg),
    ])
}

fn cdylib_filename() -> &'static str {
    if cfg!(target_os = "macos") {
        "libbof3_ffi.dylib"
    } else if cfg!(target_os = "windows") {
        "bof3_ffi.dll"
    } else {
        "libbof3_ffi.so"
    }
}

fn staticlib_filename() -> &'static str {
    if cfg!(target_os = "windows") { "bof3_ffi.lib" } else { "libbof3_ffi.a" }
}

/// Builds fresh `cdylib` and `staticlib` artifacts into an isolated target directory so this test
/// never deadlocks on the outer `cargo test` lock and never reads stale binaries.
fn build_ffi_artifacts(manifest_dir: &Path) -> (PathBuf, PathBuf) {
    let target_dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("c_abi_build");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let output =
        Command::new(&cargo).current_dir(manifest_dir).args(["build", "--lib", "-p", "bof3-ffi", "--locked", "--target-dir"]).arg(&target_dir).output().expect("invoke cargo build for bof3-ffi");
    assert!(output.status.success(), "cargo build --lib -p bof3-ffi failed:\nstdout:\n{}\nstderr:\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    let debug_dir = target_dir.join("debug");
    let cdylib = debug_dir.join(cdylib_filename());
    let staticlib = debug_dir.join(staticlib_filename());
    assert!(cdylib.is_file(), "missing cdylib at {}", cdylib.display());
    assert!(staticlib.is_file(), "missing staticlib at {}", staticlib.display());
    (cdylib, staticlib)
}

#[test]
fn c11_header_compiles_links_and_runs_smoke_test() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let include_dir = manifest_dir.join("include");
    let smoke_c = manifest_dir.join("tests").join("c_smoke.c");
    let (cdylib, staticlib) = build_ffi_artifacts(&manifest_dir);

    let work = out_dir("c_abi_smoke");
    let src_dir = work.join("iso_files");
    fs::create_dir_all(&src_dir).unwrap();
    let emi_bytes = synthetic_emi_archive();
    let emi_path = work.join("AREA001.EMI");
    fs::write(&emi_path, &emi_bytes).unwrap();
    fs::write(src_dir.join("AREA001.EMI"), &emi_bytes).unwrap();
    let iso_path = work.join("synthetic.iso");
    psx_cd::rebuild::iso_with_labels(&src_dir, &iso_path, psx_cd::rebuild::VolumeLabels { system: "BOF3-DISK", volume: "BOF3 C SMOKE" }).unwrap();

    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".to_string());

    // 1. Compile and link strict C11 smoke binary against the cdylib.
    let smoke_dyn = work.join("c_smoke_dyn");
    let mut dyn_cmd = Command::new(&cc);
    dyn_cmd.args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-Wpedantic"]).arg(format!("-I{}", include_dir.display())).arg(&smoke_c).arg("-o").arg(&smoke_dyn).arg(&cdylib);
    if cfg!(target_os = "linux") || cfg!(target_os = "macos") {
        dyn_cmd.arg(format!("-Wl,-rpath,{}", cdylib.parent().unwrap().display()));
    }
    let compile_dyn = dyn_cmd.output().expect("invoke C compiler for cdylib");
    assert!(compile_dyn.status.success(), "C11 cdylib compile/link failed:\nstdout:\n{}\nstderr:\n{}", String::from_utf8_lossy(&compile_dyn.stdout), String::from_utf8_lossy(&compile_dyn.stderr));
    let run_dyn = Command::new(&smoke_dyn).arg(&iso_path).arg(&emi_path).output().expect("execute c_smoke_dyn");
    assert!(
        run_dyn.status.success(),
        "c_smoke_dyn exited with {:?}:\nstdout:\n{}\nstderr:\n{}",
        run_dyn.status.code(),
        String::from_utf8_lossy(&run_dyn.stdout),
        String::from_utf8_lossy(&run_dyn.stderr)
    );

    // 2. Compile and link strict C11 smoke binary against the staticlib on Unix.
    if cfg!(target_os = "linux") || cfg!(target_os = "macos") {
        let smoke_static = work.join("c_smoke_static");
        let mut static_cmd = Command::new(&cc);
        static_cmd.args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-Wpedantic"]).arg(format!("-I{}", include_dir.display())).arg(&smoke_c).arg(&staticlib).arg("-o").arg(&smoke_static);
        if cfg!(target_os = "linux") {
            static_cmd.args(["-lpthread", "-ldl", "-lm"]);
        } else {
            static_cmd.args(["-lpthread", "-lm", "-framework", "Security"]);
        }
        let compile_static = static_cmd.output().expect("invoke C compiler for staticlib");
        assert!(
            compile_static.status.success(),
            "C11 staticlib compile/link failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&compile_static.stdout),
            String::from_utf8_lossy(&compile_static.stderr)
        );
        let run_static = Command::new(&smoke_static).arg(&iso_path).arg(&emi_path).output().expect("execute c_smoke_static");
        assert!(
            run_static.status.success(),
            "c_smoke_static exited with {:?}:\nstdout:\n{}\nstderr:\n{}",
            run_static.status.code(),
            String::from_utf8_lossy(&run_static.stdout),
            String::from_utf8_lossy(&run_static.stderr)
        );
    }

    // 3. Verify the header parses cleanly as strict C++11 when a C++ compiler is available.
    if let Ok(cxx_out) = Command::new("c++").args(["-x", "c++", "-std=c++11", "-Wall", "-Wextra", "-Werror", "-Wpedantic", "-fsyntax-only"]).arg(include_dir.join("bof3_tools.h")).output() {
        assert!(cxx_out.status.success(), "C++11 header check failed:\n{}", String::from_utf8_lossy(&cxx_out.stderr));
    }

    // 4. Verify Python ctypes can load the cdylib and call ABI version, LZ77 and bof3_free_bytes.
    if let Ok(py_out) = Command::new("python3")
        .arg("-c")
        .arg(
            r#"
import ctypes, sys

class Bof3Bytes(ctypes.Structure):
    _fields_ = [("data", ctypes.POINTER(ctypes.c_uint8)), ("len", ctypes.c_size_t)]

lib = ctypes.CDLL(sys.argv[1])
lib.bof3_abi_version.restype = ctypes.c_uint32
lib.bof3_version_string.restype = ctypes.c_char_p
lib.bof3_lz77_encode.argtypes = [ctypes.c_char_p, ctypes.c_size_t, ctypes.POINTER(Bof3Bytes)]
lib.bof3_lz77_encode.restype = ctypes.c_int32
lib.bof3_lz77_decode.argtypes = [ctypes.POINTER(ctypes.c_uint8), ctypes.c_size_t, ctypes.POINTER(Bof3Bytes)]
lib.bof3_lz77_decode.restype = ctypes.c_int32
lib.bof3_free_bytes.argtypes = [ctypes.POINTER(Bof3Bytes)]
lib.bof3_free_bytes.restype = None

assert lib.bof3_abi_version() == (1 << 16)
assert lib.bof3_version_string() == b"0.1.0"

payload = b"bof3-ffi python ctypes test " * 4
enc = Bof3Bytes()
dec = Bof3Bytes()
assert lib.bof3_lz77_encode(payload, len(payload), ctypes.byref(enc)) == 0
assert lib.bof3_lz77_decode(enc.data, enc.len, ctypes.byref(dec)) == 0
out = bytes(ctypes.string_at(dec.data, dec.len))
assert out == payload
lib.bof3_free_bytes(ctypes.byref(enc))
lib.bof3_free_bytes(ctypes.byref(dec))
assert not enc.data and enc.len == 0
"#,
        )
        .arg(&cdylib)
        .output()
    {
        assert!(py_out.status.success(), "python3 ctypes smoke failed:\nstdout:\n{}\nstderr:\n{}", String::from_utf8_lossy(&py_out.stdout), String::from_utf8_lossy(&py_out.stderr));
    }
}
