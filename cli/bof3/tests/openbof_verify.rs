// SPDX-License-Identifier: MIT
#![cfg(feature = "openbof-ffi")]

use std::path::PathBuf;
use std::process::{Command, Output};

fn golden_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("BOF3_GOLDEN_DIR")?;
    if dir.is_empty() {
        return None;
    }
    Some(PathBuf::from(dir))
}

fn run_bof3(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bof3"))
        .args(args)
        .output()
        .expect("bof3 executes")
}

fn assert_ok(args: &[&str]) -> String {
    let out = run_bof3(args);
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "bof3 {args:?} exited {:?}\nstdout:\n{stdout}\nstderr:\n{stderr}",
        out.status.code()
    );
    stdout
}

#[test]
fn openbof_verify_memcard_golden() {
    let Some(dir) = golden_dir() else {
        eprintln!("BOF3_GOLDEN_DIR unset; skipping openbof-verify memcard test");
        return;
    };

    let blank = dir.join("memcard_blank.mcr");
    let blank_out = assert_ok(&["openbof-verify", "memcard", blank.to_str().expect("utf8 path")]);
    assert!(blank_out.contains("abi_version: 2"), "{blank_out}");
    assert!(blank_out.contains("valid: true"), "{blank_out}");
    assert!(blank_out.contains("occupied_slots: 0"), "{blank_out}");

    let one_slot = dir.join("memcard_one_slot.mcr");
    let one_out = assert_ok(&[
        "openbof-verify",
        "memcard",
        one_slot.to_str().expect("utf8 path"),
    ]);
    assert!(one_out.contains("abi_version: 2"), "{one_out}");
    assert!(one_out.contains("valid: true"), "{one_out}");
    assert!(one_out.contains("occupied_slots: 1"), "{one_out}");
    assert!(one_out.contains("BASLUS-00422TEST"), "{one_out}");
}

#[test]
fn openbof_verify_emi_golden() {
    let Some(dir) = golden_dir() else {
        eprintln!("BOF3_GOLDEN_DIR unset; skipping openbof-verify emi test");
        return;
    };

    let emi = dir.join("synthetic.emi");
    let out = assert_ok(&["openbof-verify", "emi", emi.to_str().expect("utf8 path")]);
    assert!(out.contains("abi_version: 2"), "{out}");
    assert!(out.contains("magic: MATH_TBL"), "{out}");
    assert!(out.contains("entry_count: 2"), "{out}");
    assert!(out.contains("status: ok"), "{out}");
}

#[test]
fn openbof_verify_tim_golden() {
    let Some(dir) = golden_dir() else {
        eprintln!("BOF3_GOLDEN_DIR unset; skipping openbof-verify tim test");
        return;
    };

    let tim = dir.join("synthetic.tim");
    let out = assert_ok(&["openbof-verify", "tim", tim.to_str().expect("utf8 path")]);
    assert!(out.contains("abi_version: 2"), "{out}");
    assert!(out.contains("has_clut: true"), "{out}");
    assert!(out.contains("pixels: 16x16"), "{out}");
    assert!(out.contains("rgba_bytes: 1024"), "{out}");
    assert!(out.contains("status: ok"), "{out}");
}

#[test]
fn openbof_verify_vab_golden() {
    let Some(dir) = golden_dir() else {
        eprintln!("BOF3_GOLDEN_DIR unset; skipping openbof-verify vab test");
        return;
    };

    let vh = dir.join("synthetic.vh");
    let vb = dir.join("synthetic.vb");
    let out = assert_ok(&[
        "openbof-verify",
        "vab",
        vh.to_str().expect("utf8 path"),
        vb.to_str().expect("utf8 path"),
    ]);
    assert!(out.contains("abi_version: 2"), "{out}");
    assert!(out.contains("version: 7"), "{out}");
    assert!(out.contains("samples: 1"), "{out}");
    assert!(out.contains("adpcm_frames: 2"), "{out}");
    assert!(out.contains("pcm_samples: 56"), "{out}");
    assert!(out.contains("status: ok"), "{out}");
}
