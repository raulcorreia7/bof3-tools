// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Coverage of distinct placements, including ones with identical bytes.
#![cfg(feature = "assets")]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use bof3_emi::pack::{self, Payload};
use serde_json::{Value, json};

fn ledger(root: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bof3")).args(["assets", "coverage", "--ledger"]).arg(root).output().unwrap()
}

#[test]
fn ledger_keeps_identity_and_checks_each_payload() {
    let dir = std::env::temp_dir().join(format!("bof3-ledger-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    assert!(!ledger(&dir).status.success());
    fs::create_dir(dir.join("BIN")).unwrap();
    let cue = Payload { file_type: 8, ram_ptr: 0, bytes: &[1, 2, 3, 4] };
    let invalid = Payload { bytes: &[1, 2, 3], ..cue };
    let unknown = Payload { file_type: 255, ..cue };
    let palette = Payload { file_type: 0, ram_ptr: 0x8003_3800, bytes: &[1; 32] };
    let mut second = pack::payloads(0, &[cue.clone(), palette]).unwrap();
    *second.last_mut().unwrap() ^= 1;
    fs::write(dir.join("BIN/Z.emi"), second).unwrap();
    fs::write(dir.join("BIN/A.EMI"), pack::payloads(0, &[cue, invalid, unknown]).unwrap()).unwrap();

    let result = ledger(&dir);
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    assert_eq!(result.stdout, ledger(&dir).stdout);
    let doc: Value = serde_json::from_slice(&result.stdout).unwrap();
    let rows = doc["entries"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0]["archive"], "BIN/A.EMI");
    assert_eq!(rows[0]["index"], 0);
    assert_eq!(rows[0]["size"], 4);
    assert_eq!(rows[0]["sha256"], "9f64a747e1b97f131fabb6b447296c9b6f0201e79fb3c5356e6c77e89b6a806a");
    assert_eq!(rows[0]["typed_decoded"], true);
    assert_eq!(rows[1]["typed_decoded"], false);
    assert_eq!(rows[1]["unknown"], false);
    assert_eq!(rows[2]["unknown"], true);
    assert_eq!(rows[3]["sha256"], rows[0]["sha256"]);
    assert_eq!(rows[3]["archive"], "BIN/Z.emi");
    assert_eq!(rows[3]["raw_round_trip"], false);
    assert_eq!(rows[4]["editable"], true);
    assert_eq!(doc["families"]["audio-cues"], json!({"entries":3,"bytes":11,"raw_round_trip":2,"typed_decoded":2,"editable":0,"unknown":0}));

    fs::write(dir.join("broken.EMI"), [1, 2]).unwrap();
    let bad = ledger(&dir);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("broken.EMI"));
    assert!(bad.stdout.is_empty());
    fs::remove_dir_all(dir).unwrap();
}
