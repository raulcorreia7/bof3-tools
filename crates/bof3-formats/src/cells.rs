// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! The packed 4-bit cell grid (`0x80032000`) of an area (`wiki: formats/area`).

use bof3_emi::Entry;

use crate::error::{Error, Result};
use crate::identity::difference;
use crate::registry::{Description, EMI_EXTENSION, Format, RoundTrip, Selector, State};

/// The load address of the grid.
pub const LOAD_ADDRESS: u32 = 0x8003_2000;

/// The grid as a format-registry row.
pub static GRID: Description = Description {
    format: Format::AreaCellGrid,
    name: "area packed 4-bit cell grid (0x80032000)",
    state: State::Codec,
    spec_state: "documented",
    codec_state: "decode+encode",
    evidence: "wiki: formats/area (`0x80032000`); reader func_801C6FD4",
    extension: EMI_EXTENSION,
    selector: Selector::Load(&[LOAD_ADDRESS]),
    round_trip: RoundTrip::Payload(round_trip),
    derive: None,
    open: None,
    asset_type: "area-cells",
};

/// The US grid reserves 10,000 cells, even on smaller maps.
pub const GRID_BYTES: usize = 5_000;

/// Battle placement values in row order, high nibble first (func_801C6FD4).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Grid {
    values: Vec<u8>,
}

impl Grid {
    /// Codec revision for the fixed-size US grid.
    pub const VERSION: u8 = 1;

    /// Reads the entire slot, including unused cells and unknown values.
    pub fn decode(payload: &[u8]) -> Result<Self> {
        if payload.len() != GRID_BYTES {
            return Err(Error::Field(format!("battle grid needs {GRID_BYTES} bytes, found {}", payload.len())));
        }
        Ok(Self { values: payload.iter().flat_map(|byte| [byte >> 4, byte & 15]).collect() })
    }

    /// The cells inside the map, excluding any unused final nibble and tail.
    pub fn cells(&self, width: u8, height: u8) -> Result<&[u8]> {
        let count = usize::from(width) * usize::from(height);
        self.values.get(..count).filter(|cells| !cells.is_empty()).ok_or_else(|| Error::Field(format!("map {width} by {height} does not fit the battle grid")))
    }

    /// Sets one row-major cell inside the map, preserving its neighbour.
    pub fn set(&mut self, width: u8, height: u8, index: usize, value: u8) -> Result<()> {
        if index >= self.cells(width, height)?.len() || value > 15 {
            return Err(Error::Field(format!("invalid battle grid cell {index} or value {value}")));
        }
        self.values[index] = value;
        Ok(())
    }

    /// Packs the full slot in disc order.
    pub fn encode(&self) -> Vec<u8> {
        self.values.as_chunks::<2>().0.iter().map(|[even, odd]| even << 4 | odd).collect()
    }
}

fn round_trip(_: &Entry, payload: &[u8]) -> crate::error::Result<()> {
    let grid = Grid::decode(payload).map_err(|error| crate::error::Error::RoundTrip(error.to_string()))?;
    difference(&grid.encode(), payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_map_keeps_the_unused_nibble_and_tail() {
        let mut bytes = vec![0xBA; GRID_BYTES];
        bytes[..2].copy_from_slice(&[0x1D, 0x3F]);
        let mut grid = Grid::decode(&bytes).unwrap();
        assert_eq!(grid.cells(3, 1).unwrap(), [1, 13, 3]);
        assert_eq!(grid.encode(), bytes);
        grid.set(3, 1, 2, 4).unwrap();
        bytes[1] = 0x4F;
        assert!(grid.set(3, 1, 3, 0).is_err());
        assert!(grid.set(3, 1, 0, 16).is_err());
        assert!(grid.cells(101, 100).is_err());
        assert!(grid.cells(0, 1).is_err());
        assert!(Grid::decode(&bytes[1..]).is_err());
        assert_eq!(grid.encode(), bytes);
    }
}
