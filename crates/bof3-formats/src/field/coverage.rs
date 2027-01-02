// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Field records on the US disc. A lossless layout alone does not establish a code's meaning.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::cells::Grid;
use crate::error::{Error, Result};
use crate::map::{Bundle, codes};

/// Counts by stored value. Draft readings have a reader but no matching implementation.
#[derive(Debug, Default, Serialize)]
pub struct Values {
    /// Values with a matched reader.
    pub known: BTreeMap<u8, usize>,
    /// Values with only a provisional reading.
    pub draft: BTreeMap<u8, usize>,
    /// Values with no documented meaning.
    pub unknown: BTreeMap<u8, usize>,
}

impl Values {
    /// Rejects an unsupported value when the caller needs its behaviour.
    pub fn require_known(&self) -> Result<()> {
        if let Some(value) = self.unknown.keys().chain(self.draft.keys()).next() {
            return Err(Error::Field(format!("no verified reader for cell value {value:#04x}")));
        }
        Ok(())
    }
}

/// One or more areas, counted by map dimensions. Every counted cell has an editable raw value.
#[derive(Debug, Default, Serialize)]
pub struct Terrain {
    /// Map and battle grid pairs.
    pub areas: usize,
    /// Four signed corner heights per cell.
    pub cells: usize,
    /// Cells with a stored height adjustment.
    pub adjustments: usize,
    /// Field movement and trigger codes.
    pub codes: Values,
    /// Battle placement values.
    pub battle: Values,
}

impl Terrain {
    /// Counts a validated pair from the same area, excluding both tables' padding.
    pub fn add(&mut self, map: &Bundle, grid: &Grid) -> Result<()> {
        let battle = grid.cells(map.width, map.height)?;
        let count = battle.len();
        if map.cells.len() != count || map.codes.len() != count.next_multiple_of(4) || map.heights.as_ref().is_some_and(|table| table.len() != count) {
            return Err(Error::MapBundleShape("terrain tables disagree with map dimensions"));
        }
        self.areas += 1;
        self.cells += count;
        self.adjustments += map.heights.as_ref().map_or(0, Vec::len);
        for &code in &map.codes[..count] {
            let counts = match codes::meaning_of(code) {
                Some(reader) if reader.matched => &mut self.codes.known,
                Some(_) => &mut self.codes.draft,
                None => &mut self.codes.unknown,
            };
            *counts.entry(code).or_default() += 1;
        }
        for &value in battle {
            let counts = if value <= 12 { &mut self.battle.known } else { &mut self.battle.unknown };
            *counts.entry(value).or_default() += 1;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cells::GRID_BYTES;
    use crate::map::Cell;

    #[test]
    fn a_required_unknown_blocks_use_but_survives_the_round_trip() {
        let mut bytes = vec![0xFF; GRID_BYTES];
        bytes[..2].copy_from_slice(&[0xCD, 0x0F]);
        let grid = Grid::decode(&bytes).unwrap();
        let mut map = Bundle { width: 3, height: 1, cells: vec![Cell::default(); 3], codes: vec![0xA7, 0, 0x40, 0xFF], ..Bundle::default() };
        let mut report = Terrain::default();
        report.add(&map, &grid).unwrap();
        assert_eq!(report.codes.known[&0xA7], 1);
        assert_eq!(report.codes.draft[&0], 1);
        assert_eq!(report.codes.unknown, BTreeMap::from([(0x40, 1)]));
        assert_eq!(report.battle.unknown, BTreeMap::from([(13, 1)]));
        assert!(report.codes.require_known().is_err());
        assert!(report.battle.require_known().is_err());
        assert_eq!(grid.encode(), bytes);
        map.codes.clear();
        assert!(report.add(&map, &grid).is_err());
        assert_eq!(report.areas, 1);
    }
}
