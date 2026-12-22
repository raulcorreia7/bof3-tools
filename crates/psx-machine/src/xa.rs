// SPDX-License-Identifier: MIT
//! Four-bit XA playback. The decoder owns the channel predictor history, and
//! the interpolator retains its last 29 samples across sector boundaries.

use psx_formats::xa::{self, ChannelDecoder};
use std::collections::VecDeque;

// Q15 coefficients from the PSX-SPX XA interpolation measurements, transposed
// into seven output phases, newest input first.
// https://psx-spx.consoledev.net/cdromformat/#25-point-zigzag-interpolation
const PHASES: [[i16; 29]; 7] = [
    [0, 0, 0, 0, 0, -2, 10, -34, 65, -84, 52, 9, -266, 1024, -2680, 9036, 26516, -6016, 3021, -1571, 848, -365, 107, 10, -16, 17, -8, 3, -1],
    [0, 0, 0, -2, 0, 3, -19, 60, -75, 162, -227, 306, -67, -615, 3229, 29883, -4532, 2488, -1471, 882, -424, 166, -27, 5, 6, -8, 3, -1, 0],
    [0, 0, -1, 3, -2, -5, 31, -74, 179, -402, 689, -926, 1272, -1446, 31033, -1446, 1272, -926, 689, -402, 179, -74, 31, -5, -2, 3, -1, 0, 0],
    [0, -1, 3, -8, 6, 5, -27, 166, -424, 882, -1471, 2488, -4532, 29883, 3229, -615, -67, 306, -227, 162, -75, 60, -19, 3, 0, -2, 0, 0, 0],
    [-1, 3, -8, 17, -16, 10, 107, -365, 848, -1571, 3021, -6016, 26516, 9036, -2680, 1024, -266, 9, 52, -84, 65, -34, 10, -1, 0, 1, 0, 0, 0],
    [2, -8, 16, -35, 43, 26, -235, 635, -1352, 2810, -5882, 21472, 15367, -4681, 2062, -839, 347, -68, -23, 70, -35, 17, -5, 0, 0, 0, 0, 0, 0],
    [-5, 17, -35, 70, -23, -68, 347, -839, 2062, -4681, 15367, 21472, -5882, 2810, -1352, 635, -235, 26, 43, -35, 16, -8, 2, 0, 0, 0, 0, 0, 0],
];

#[derive(Default)]
pub(crate) struct Xa {
    stream: Option<([u8; 3], ChannelDecoder)>,
    history: [[i16; 2]; 32],
    cursor: usize,
    pcm: VecDeque<[i16; 2]>,
    decoded: Vec<i16>,
}

impl Xa {
    pub fn push(&mut self, sector: &[u8]) {
        let coding = sector[3];
        if coding & 0x30 != 0 {
            return;
        }
        let key = [sector[0], sector[1], coding];
        if self.stream.as_ref().is_none_or(|(last, _)| *last != key) {
            self.history.fill([0; 2]);
            self.stream = Some((key, ChannelDecoder::new(sector[1])));
        }
        let Some((_, decoder)) = &mut self.stream else { return };
        self.decoded.clear();
        if decoder.decode(sector, &mut self.decoded).is_err() {
            return;
        }

        // Every supported sector contains a whole number of six-sample groups.
        let channels = xa::channels(coding) as usize;
        let repeat = if xa::rate(coding) == xa::RATE_LOW { 2 } else { 1 };
        let mut count = 0;
        for frame in self.decoded.chunks_exact(channels) {
            for _ in 0..repeat {
                self.cursor = (self.cursor + 1) & 31;
                self.history[self.cursor] = [frame[0], frame[channels - 1]];
                count += 1;
                if count == 6 {
                    count = 0;
                    for phase in PHASES {
                        let mut sum = [0i32; 2];
                        for (i, coefficient) in phase.iter().enumerate() {
                            let [l, r] = self.history[self.cursor.wrapping_sub(i) & 31];
                            sum[0] += (i32::from(l) * i32::from(*coefficient)) >> 15;
                            sum[1] += (i32::from(r) * i32::from(*coefficient)) >> 15;
                        }
                        self.pcm.push_back(sum.map(clamp));
                    }
                }
            }
        }
        // Keep at most two sectors when software streams faster than playback.
        let limit = 2 * self.decoded.len() / channels * repeat * 7 / 6;
        self.pcm.drain(..self.pcm.len().saturating_sub(limit));
    }

    pub fn sample(&mut self, volume: [u8; 4]) -> [i16; 2] {
        let [l, r] = self.pcm.pop_front().unwrap_or_default().map(i32::from);
        let [ll, lr, rr, rl] = volume.map(i32::from);
        [clamp((l * ll + r * rl) >> 7), clamp((r * rr + l * lr) >> 7)]
    }
}

fn clamp(n: i32) -> i16 {
    n.clamp(-32768, 32767) as i16
}

#[cfg(test)]
mod tests {
    use super::Xa;

    #[test]
    fn xa_stream_lengths_and_matrix() {
        for (coding, frames) in [(1, 2352), (0, 4704), (5, 4704), (4, 9408), (0x11, 0)] {
            let mut sector = [0; 2336];
            sector[..8].copy_from_slice(&[1, 1, 0x64, coding, 1, 1, 0x64, coding]);
            for group in sector[8..].as_chunks_mut::<128>().0 {
                group[16..].fill(0xf1);
            }
            let mut xa = Xa::default();
            xa.push(&sector);
            assert_eq!(xa.pcm.len(), frames);
            if coding == 1 {
                xa.pcm.drain(..100);
                assert_eq!(xa.sample([0; 4]), [0, 0]);
                let [left, right] = xa.sample([0, 128, 0, 128]);
                assert!(left < 0 && right > 0);
                xa.push(&sector);
                xa.push(&sector);
                assert_eq!(xa.pcm.len(), 2 * frames);
            }
        }
    }
}
