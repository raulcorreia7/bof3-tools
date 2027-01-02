// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Ownership of stored bytes in an EMI archive.

use bof3_emi::Archive;
use bof3_emi::emi::{HEADER_SIZE, TOC_ENTRY_SIZE, align_sector};
use psx_cd::checksum::sha256_hex;
use serde::Serialize;

use crate::ledger::Placement;

use crate::error::{Error, Result};

/// A half-open byte range in its source file.
#[derive(Debug, Serialize)]
pub struct Span {
    pub start: u64,
    pub end: u64,
    pub owner: Owner,
}

/// The table is container metadata. Only a payload with a successful codec check has a resource owner.
#[derive(Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Owner {
    Table,
    Padding,
    Resource { index: usize },
    Excluded { index: usize, reason: &'static str },
    Stream,
    Boot,
}

/// Joins a sorted slice of ledger entries to the source table and verifies the entire file extent.
pub fn reconcile(path: &str, bytes: &[u8], rows: &[&Placement]) -> Result<Vec<Span>> {
    let archive = Archive::parse(bytes).map_err(|source| Error::Archive { archive: path.into(), source: source.into() })?;
    let table_end = HEADER_SIZE + archive.entries().len() as u64 * TOC_ENTRY_SIZE;
    let mut spans = vec![Span { start: 0, end: table_end, owner: Owner::Table }];
    let mut cursor = pad(&mut spans, table_end)?;

    for (index, entry) in archive.entries().iter().enumerate() {
        let id = format!("{path}#{index}");
        let Some(row) = rows.get(index).filter(|row| row.archive == path && row.index == index) else {
            return Err(Error::Verify(format!("{id}: missing placement")));
        };
        if row.offset < cursor {
            return Err(Error::Verify(format!("{id}: overlap at {} before {cursor}", row.offset)));
        }
        if row.offset != cursor || entry.offset != cursor || entry.size != row.size {
            return Err(Error::Verify(format!("{id}: unaccounted range at {cursor}")));
        }
        let payload = archive.payload(bytes, index).map_err(|error| Error::Verify(format!("{id}: {error}")))?;
        if row.sha256 != sha256_hex(payload) {
            return Err(Error::Verify(format!("{id}: payload hash mismatch")));
        }
        let owner = if row.typed_decoded && !row.unknown {
            Owner::Resource { index }
        } else {
            let reason = match row.family {
                "code" => "program or mixed data",
                "reserve" => "reserved memory",
                "unknown" => "unclassified payload",
                _ => "no verified payload codec",
            };
            Owner::Excluded { index, reason }
        };
        let end = cursor + u64::from(entry.size);
        spans.push(Span { start: cursor, end, owner });
        cursor = pad(&mut spans, end)?;
    }

    if let Some(extra) = rows.get(archive.entries().len()) {
        return Err(Error::Verify(format!("{path}#{}: extra placement", extra.index)));
    }
    if cursor != bytes.len() as u64 {
        return Err(Error::Verify(format!("{path}: accounted for {cursor} of {} bytes", bytes.len())));
    }
    if rows.iter().any(|row| !row.raw_round_trip) {
        return Err(Error::Verify(format!("{path}: cannot verify table or padding against a byte-exact repack")));
    }
    Ok(spans)
}

fn pad(spans: &mut Vec<Span>, start: u64) -> Result<u64> {
    let end = align_sector(start).map_err(|error| Error::Verify(error.to_string()))?;
    if end > start {
        spans.push(Span { start, end, owner: Owner::Padding });
    }
    Ok(end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ledger::Ledger;
    use bof3_emi::pack::{self, Payload};

    #[test]
    fn equal_payloads_need_two_owners_and_exact_sector_bounds() {
        let path = "A.EMI";
        let cue = Payload { file_type: 8, ram_ptr: 0, bytes: &[1, 2, 3, 4] };
        let bytes = pack::payloads(0, &[cue.clone(), Payload { file_type: 255, ..cue }]).unwrap();
        let mut ledger = Ledger::default();
        ledger.record(path, &Archive::parse(&bytes).unwrap(), &bytes, true, |index, _, _| index == 0).unwrap();
        let rows = &mut ledger.entries;
        let check = |bytes: &[u8], rows: &[Placement]| reconcile(path, bytes, &rows.iter().collect::<Vec<_>>());
        let spans = check(&bytes, rows).unwrap();
        assert_eq!(spans[2].owner, Owner::Resource { index: 0 });
        assert!(matches!(spans[4].owner, Owner::Excluded { index: 1, .. }));
        assert!(spans.windows(2).all(|pair| pair[0].end == pair[1].start));
        assert_eq!(spans.last().unwrap().end, bytes.len() as u64);

        assert!(check(&bytes, &rows[1..]).unwrap_err().to_string().contains("A.EMI#0: missing"));
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(check(&trailing, rows).is_err());
        rows[1].offset -= 1;
        assert!(check(&bytes, rows).unwrap_err().to_string().contains("A.EMI#1: overlap"));
        rows[1].offset += 2;
        assert!(check(&bytes, rows).unwrap_err().to_string().contains("A.EMI#1: unaccounted"));
    }
}
