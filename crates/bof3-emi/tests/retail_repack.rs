// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Whole-archive pack gate: extract, repack, and compare every retail archive.
//!
//! The test skips when it cannot find the retail archives; `support::retail_root`
//! owns the lookup and reads `BOF3_DISC_DIR`. Two walks run: the on-disk one
//! (extract to files, write `emi.json`, `pack::manifest`) and the in-memory one
//! the `coverage` verb runs (`verify::container_round_trip`).

mod support;

use std::fs;

use bof3_emi::pack::{self, rebuild_placed};
use bof3_emi::{Archive, archives_under, manifest, verify};

#[test]
fn retail_repack_is_byte_identical() {
    let Some(root) = support::retail_root() else {
        return;
    };

    let archives = archives_under(&root);
    assert!(!archives.is_empty(), "no .EMI containers under {}", root.display());
    let work = support::out_dir("retail_repack-retail_repack_is_byte_identical");
    let mut failures = Vec::new();
    for path in &archives {
        let original = fs::read(path).unwrap();
        let rebuilt = rebuild_placed(&original, &[], &[]).unwrap();
        if original != rebuilt {
            failures.push(format!("{} (entry rebuild)", path.display()));
        }
        let archive = Archive::open(path).unwrap();
        let entries = work.join("entries");
        archive.extract_all(&entries, true).unwrap();
        fs::write(entries.join("emi.json"), manifest::to_json(archive.version(), archive.entries(), true, &[])).unwrap();
        let repacked = work.join("repacked.EMI");
        pack::manifest(&repacked, entries.join("emi.json")).unwrap();
        if original != fs::read(&repacked).unwrap() {
            failures.push(path.display().to_string());
        }
        fs::remove_dir_all(&entries).unwrap();
    }
    assert!(failures.is_empty(), "{} of {} archives do not repack byte-exactly:\n{}", failures.len(), archives.len(), failures.join("\n"));

    let container = verify::container_round_trip(&root).expect("repack the retail archives");
    assert_eq!(container.archives, archives.len());
    assert!(container.failures.is_empty(), "{} in-memory failures:\n{}", container.failures.len(), container.failures.join("\n"));
    eprintln!("repack gate: {}/{} archives byte-identical", container.archives, container.archives);
}
