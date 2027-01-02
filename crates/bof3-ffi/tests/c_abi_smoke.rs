// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Compiles and executes the strict C11 smoke test (`tests/c_smoke.c`) against both
//! `cdylib` and `staticlib` outputs of `bof3-ffi`, checks C++11 header compatibility,
//! and verifies Python `ctypes` can load and invoke the shared library.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use bof3_emi::fixtures::archive_at;
use bof3_emi::{TYPE_SEP, TYPE_VAB_BODY, TYPE_VAB_HEADER, TYPE_VRAM};
use bof3_formats::map::{Bundle, Cell, ListRecord, Object, RecordCell, TileQuad, TileRect};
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
    let map = Bundle {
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
        objects: vec![Object { tag: 0x1234, words: vec![0x5678] }],
        cells_24: vec![RecordCell { y: 1, x: 2, records: vec![ListRecord { opcode: 9, head: [0, 0], operands: vec![] }] }],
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

/// Resolves the outer Cargo target directory and profile directory from `CARGO_TARGET_TMPDIR` and
/// the running test binary (`<target>/[<triple>/]<profile>/(deps|build)/...`) so
/// `cargo build --lib -p bof3-ffi` reuses compiled dependency rlibs instead of building a second
/// target tree from scratch.
fn outer_target_and_profile() -> (PathBuf, Option<String>, String) {
    let target_dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(env!("CARGO_TARGET_TMPDIR")));
    let Ok(exe) = std::env::current_exe() else {
        return (target_dir, None, "debug".to_string());
    };
    let Ok(rel) = exe.strip_prefix(&target_dir) else {
        return (target_dir, None, "debug".to_string());
    };
    let comps: Vec<&str> = rel.components().filter_map(|c| c.as_os_str().to_str()).collect();
    if let Some(marker) = comps.iter().position(|&c| c == "deps" || c == "build")
        && marker >= 1
    {
        let profile = comps[marker - 1].to_string();
        let triple = (marker >= 2).then(|| comps[marker - 2].to_string());
        return (target_dir, triple, profile);
    }
    (target_dir, None, "debug".to_string())
}

/// Builds fresh `cdylib` and `staticlib` artifacts for `bof3-ffi` in the outer Cargo target
/// directory so dependency rlibs are shared and stale binaries are never read.
fn build_ffi_artifacts(manifest_dir: &Path) -> (PathBuf, PathBuf) {
    let (target_dir, triple, profile_dir_name) = outer_target_and_profile();
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let mut cmd = Command::new(&cargo);
    cmd.current_dir(manifest_dir).args(["build", "--lib", "-p", "bof3-ffi", "--locked", "--target-dir"]).arg(&target_dir);
    if let Some(ref target) = triple {
        cmd.args(["--target", target]);
    }
    match profile_dir_name.as_str() {
        "debug" => {}
        "release" => {
            cmd.arg("--release");
        }
        custom => {
            cmd.args(["--profile", custom]);
        }
    }
    let output = cmd.output().expect("invoke cargo build for bof3-ffi");
    assert!(output.status.success(), "cargo build --lib -p bof3-ffi failed:\nstdout:\n{}\nstderr:\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    let out_dir = match triple {
        Some(target) => target_dir.join(target).join(&profile_dir_name),
        None => target_dir.join(&profile_dir_name),
    };
    let cdylib = out_dir.join(cdylib_filename());
    let staticlib = out_dir.join(staticlib_filename());
    assert!(cdylib.is_file(), "missing cdylib at {}", cdylib.display());
    assert!(staticlib.is_file(), "missing staticlib at {}", staticlib.display());
    (cdylib, staticlib)
}

fn fast_linker_arg(cc: &str, work: &Path) -> Option<&'static str> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let probe_c = work.join("ld_probe.c");
    let probe_bin = work.join("ld_probe");
    fs::write(&probe_c, "int main(void) { return 0; }\n").ok()?;
    let result = ["-fuse-ld=wild", "--ld-path=wild", "-fuse-ld=mold", "-fuse-ld=lld"]
        .into_iter()
        .find(|flag| Command::new(cc).arg(&probe_c).arg(flag).arg("-o").arg(&probe_bin).output().is_ok_and(|out| out.status.success()));
    let _ = fs::remove_file(&probe_c);
    let _ = fs::remove_file(&probe_bin);
    result
}

struct SmokePaths<'a> {
    cc: &'a str,
    fast_ld: Option<&'static str>,
    include_dir: &'a Path,
    smoke_c: &'a Path,
    work: &'a Path,
    iso_path: &'a Path,
    emi_path: &'a Path,
}

fn compile_and_run_c_smoke(paths: &SmokePaths<'_>, label: &str, bin_name: &str, link_args: &[String]) {
    let bin = paths.work.join(bin_name);
    let mut cmd = Command::new(paths.cc);
    cmd.args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-Wpedantic"]);
    if let Some(flag) = paths.fast_ld {
        cmd.arg(flag);
    }
    cmd.arg(format!("-I{}", paths.include_dir.display())).arg(paths.smoke_c).arg("-o").arg(&bin).args(link_args);
    let compile = cmd.output().expect("invoke C compiler for smoke binary");
    assert!(compile.status.success(), "C11 {label} compile/link failed:\nstdout:\n{}\nstderr:\n{}", String::from_utf8_lossy(&compile.stdout), String::from_utf8_lossy(&compile.stderr));
    let run = Command::new(&bin).arg(paths.iso_path).arg(paths.emi_path).output().expect("execute C smoke binary");
    assert!(run.status.success(), "{bin_name} exited with {:?}:\nstdout:\n{}\nstderr:\n{}", run.status.code(), String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
}

fn check_cxx_header(include_dir: &Path) {
    if let Ok(out) = Command::new("c++").args(["-x", "c++", "-std=c++11", "-Wall", "-Wextra", "-Werror", "-Wpedantic", "-fsyntax-only"]).arg(include_dir.join("bof3_tools.h")).output() {
        assert!(out.status.success(), "C++11 header check failed:\n{}", String::from_utf8_lossy(&out.stderr));
    }
}

fn run_python_ctypes_smoke(cdylib: &Path) {
    const SCRIPT: &str = r#"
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
"#;
    if let Ok(out) = Command::new("python3").arg("-c").arg(SCRIPT).arg(cdylib).output() {
        assert!(out.status.success(), "python3 ctypes smoke failed:\nstdout:\n{}\nstderr:\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    }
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
    let paths = SmokePaths { cc: &cc, fast_ld: fast_linker_arg(&cc, &work), include_dir: &include_dir, smoke_c: &smoke_c, work: &work, iso_path: &iso_path, emi_path: &emi_path };

    let mut dyn_args = vec![cdylib.display().to_string()];
    if cfg!(any(target_os = "linux", target_os = "macos")) {
        dyn_args.push(format!("-Wl,-rpath,{}", cdylib.parent().unwrap().display()));
    }
    let static_args = if cfg!(target_os = "linux") {
        Some(vec![staticlib.display().to_string(), "-lpthread".to_string(), "-ldl".to_string(), "-lm".to_string()])
    } else if cfg!(target_os = "macos") {
        Some(vec![staticlib.display().to_string(), "-lpthread".to_string(), "-lm".to_string(), "-framework".to_string(), "Security".to_string()])
    } else {
        None
    };

    std::thread::scope(|scope| {
        let dyn_handle = scope.spawn(|| compile_and_run_c_smoke(&paths, "cdylib", "c_smoke_dyn", &dyn_args));
        let static_handle = scope.spawn(|| {
            if let Some(args) = &static_args {
                compile_and_run_c_smoke(&paths, "staticlib", "c_smoke_static", args);
            }
        });
        let cxx_handle = scope.spawn(|| check_cxx_header(&include_dir));
        let py_handle = scope.spawn(|| run_python_ctypes_smoke(&cdylib));

        dyn_handle.join().unwrap();
        static_handle.join().unwrap();
        cxx_handle.join().unwrap();
        py_handle.join().unwrap();
    });
}
