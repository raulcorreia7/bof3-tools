// SPDX-License-Identifier: LicenseRef-MITNC-1.0
mod support;

use std::fs;

use bof3_emi::Archive;
use bof3_emi::emi::{HEADER_SIZE, SECTOR_SIZE, TOC_ENTRY_SIZE};
use bof3_emi::fixtures::archive_at;
use bof3_emi::pack::rebuild_placed;
use bof3_emi::pack::{self, Entry as PackEntry};
use bof3_emi::verify::first_difference;

fn uneven_padding_archive() -> Vec<u8> {
    let payloads = [b"abc".as_slice(), b"defgh".as_slice(), b"ijk".as_slice()];
    let mut bytes = archive_at(&[(0x1234, 0x8010_0100, payloads[0]), (0x4321, 0x8020_0200, payloads[1]), (0xABCD, 0x8030_0300, payloads[2])]);
    bytes[4..8].copy_from_slice(&0x7654_3210_u32.to_le_bytes());
    for index in 0..payloads.len() {
        let at = (HEADER_SIZE + index as u64 * TOC_ENTRY_SIZE + 14) as usize;
        bytes[at..at + 2].copy_from_slice(&(0xA100_u16 + index as u16).to_le_bytes());
    }
    let archive = Archive::parse(&bytes).unwrap();
    bytes[HEADER_SIZE as usize + payloads.len() * TOC_ENTRY_SIZE as usize..SECTOR_SIZE as usize].fill(0xD7);
    for (index, entry) in archive.entries().iter().enumerate() {
        let start = entry.offset as usize + entry.size as usize;
        let end = bof3_emi::emi::align_sector(start as u64).unwrap() as usize;
        bytes[start..end].fill(0x31 + index as u8);
    }
    bytes
}

#[test]
fn rebuilding_without_changes_preserves_unknown_fields_and_padding() {
    let original = uneven_padding_archive();
    assert_eq!(rebuild_placed(&original, &[], &[]).unwrap(), original);
}

#[test]
fn same_size_replacement_preserves_every_unaffected_byte() {
    let original = uneven_padding_archive();
    let archive = Archive::parse(&original).unwrap();
    let replacement = b"XYZ";
    let mut expected = original.clone();
    let entry = &archive.entries()[0];
    let start = entry.offset as usize;
    expected[start..start + replacement.len()].copy_from_slice(replacement);
    let toc = (HEADER_SIZE + 8) as usize;
    expected[toc..toc + 4].copy_from_slice(b"XYZ\0");
    let new_ram_ptr = 0x8040_0400_u32;
    let placed_toc = (HEADER_SIZE + TOC_ENTRY_SIZE + 4) as usize;
    expected[placed_toc..placed_toc + 4].copy_from_slice(&new_ram_ptr.to_le_bytes());

    let rebuilt = rebuild_placed(&original, &[(0, replacement)], &[(1, new_ram_ptr)]).unwrap();
    assert_eq!(rebuilt, expected);
}

#[test]
fn padding_only_change_is_visible_to_a_full_byte_comparison() {
    let original = uneven_padding_archive();
    let archive = Archive::parse(&original).unwrap();
    let entry = &archive.entries()[0];
    let padding_at = entry.offset as usize + entry.size as usize;
    let mut changed = original.clone();
    changed[padding_at] ^= 0xFF;

    let rebuilt = rebuild_placed(&changed, &[], &[]).unwrap();
    assert_eq!(rebuilt, changed);
    assert_eq!(first_difference(&original, &rebuilt), Some(padding_at));
}

#[test]
fn rebuild_rejects_bad_entry_lengths_and_truncated_final_sectors() {
    let valid = uneven_padding_archive();
    let mut bad_length = valid.clone();
    bad_length[HEADER_SIZE as usize..HEADER_SIZE as usize + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    let error = rebuild_placed(&bad_length, &[], &[]).unwrap_err();
    assert!(error.to_string().contains("entry extends beyond end of file"));

    let mut truncated = valid;
    truncated.pop();
    let error = rebuild_placed(&truncated, &[], &[]).unwrap_err();
    assert!(error.to_string().contains("sector aligned"));
}

#[test]
fn packs_and_roundtrips_entries_byte_exactly() {
    let root = support::out_dir("packs_and_roundtrips_entries_byte_exactly");
    let first = root.join("first.vh");
    let second = root.join("second.bin");
    fs::write(&first, b"ABCDx").unwrap();
    fs::write(&second, b"yz").unwrap();
    let output = root.join("roundtrip.emi");
    pack::pack(&output, &[PackEntry { path: first, file_type: 6, ram_ptr: 0x8010_0000 }, PackEntry { path: second, file_type: 0, ram_ptr: 0 }], 1).unwrap();

    assert_eq!(fs::read(&output).unwrap(), support::fixture());
    let archive = Archive::open(output).unwrap();
    assert_eq!(archive.entries().len(), 2);
}

#[test]
fn packs_empty_aligned_and_cross_sector_payloads() {
    let root = support::out_dir("packs_empty_aligned_and_cross_sector_payloads");
    let sizes = [0_usize, 0x800, 0x801];
    let entries: Vec<_> = sizes
        .iter()
        .enumerate()
        .map(|(index, size)| {
            let path = root.join(format!("{index}.bin"));
            fs::write(&path, vec![index as u8; *size]).unwrap();
            PackEntry { path, file_type: 0, ram_ptr: 0 }
        })
        .collect();
    let output = root.join("edges.EMI");
    pack::pack(&output, &entries, 3).unwrap();
    let archive = Archive::open(&output).unwrap();
    assert_eq!(archive.version(), 3);
    assert_eq!(archive.entries().iter().map(|entry| entry.size).collect::<Vec<_>>(), [0, 0x800, 0x801]);
    for (index, size) in sizes.iter().enumerate() {
        let path = root.join(format!("out-{index}"));
        archive.extract_entry(index, &path).unwrap();
        assert_eq!(fs::metadata(path).unwrap().len(), *size as u64);
    }
}

#[test]
fn rejects_zero_entries_when_packing_or_rebuilding() {
    let empty = archive_at(&[]);
    let error = pack::payloads(7, &[]).unwrap_err();
    assert!(error.to_string().contains("pack requires 1 through 255 entries"));
    let rebuilt = rebuild_placed(&empty, &[], &[]).unwrap_err();
    assert_eq!(rebuilt.to_string(), error.to_string());
}
