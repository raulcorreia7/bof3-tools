// SPDX-License-Identifier: MIT
//! SPU reverb unit (psx-spx, "SPU Reverb Registers" and "SPU Reverb Formula").
//!
//! The delay lines live in SPU RAM between `base` and the end of RAM. One
//! output side is computed per 44.1 kHz sample: left on even samples, right on
//! odd ones, the buffer address advancing after the right side. Address
//! registers count 8-byte units (psx-spx: "addresses in SPU memory (divided by 8)").

use super::RAM_SIZE;
use super::tables::ReverbPreset;

const ADDRESS_UNIT: u32 = 8;
const RAM_LAST_PAIR: u32 = RAM_SIZE as u32 - 2;
const SAMPLE_BYTES: u32 = 2;
const VOLUME_BITS: u32 = 15;
const TAPS: usize = 14;

// Tap slot indices within one side's precomputed offset array.
const M_SAME_PREV: usize = 0;
const D_SAME: usize = 1;
const M_SAME: usize = 2;
const M_DIFF_PREV: usize = 3;
const D_DIFF: usize = 4;
const M_DIFF: usize = 5;
const COMB1: usize = 6;
const COMB2: usize = 7;
const COMB3: usize = 8;
const COMB4: usize = 9;
const APF1_D: usize = 10;
const APF1_M: usize = 11;
const APF2_D: usize = 12;
const APF2_M: usize = 13;

// Register indices, in psx-spx order (rev00..rev1F).
const D_APF1: usize = 0;
const D_APF2: usize = 1;
const V_IIR: usize = 2;
const V_COMB1: usize = 3;
const V_COMB2: usize = 4;
const V_COMB3: usize = 5;
const V_COMB4: usize = 6;
const V_WALL: usize = 7;
const V_APF1: usize = 8;
const V_APF2: usize = 9;
const M_LSAME: usize = 10;
const M_RSAME: usize = 11;
const M_LCOMB1: usize = 12;
const M_RCOMB1: usize = 13;
const M_LCOMB2: usize = 14;
const M_RCOMB2: usize = 15;
const D_LSAME: usize = 16;
const D_RSAME: usize = 17;
const M_LDIFF: usize = 18;
const M_RDIFF: usize = 19;
const M_LCOMB3: usize = 20;
const M_RCOMB3: usize = 21;
const M_LCOMB4: usize = 22;
const M_RCOMB4: usize = 23;
const D_LDIFF: usize = 24;
const D_RDIFF: usize = 25;
const M_LAPF1: usize = 26;
const M_RAPF1: usize = 27;
const M_LAPF2: usize = 28;
const M_RAPF2: usize = 29;
const V_LIN: usize = 30;
const V_RIN: usize = 31;

/// Which delay-line timing the unit uses.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ReverbModel {
    /// Hardware timing from psx-spx: address registers count 8-byte units and
    /// the buffer address advances once per 22.05 kHz cycle.
    #[default]
    Hardware,
    /// The timing of the earlier renderer: address registers count 2-byte
    /// samples and the buffer advances once per 44.1 kHz sample, with both
    /// sides computed together. Delays come out 8 times shorter than on
    /// hardware. Kept only so old renders can be reproduced.
    Legacy,
}

impl ReverbModel {
    const fn unit(self) -> u32 {
        match self {
            Self::Hardware => ADDRESS_UNIT,
            Self::Legacy => SAMPLE_BYTES,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Gains {
    v_iir: i32,
    v_wall: i32,
    v_comb1: i32,
    v_comb2: i32,
    v_comb3: i32,
    v_comb4: i32,
    v_apf1: i32,
    v_apf2: i32,
    v_lin: i32,
    v_rin: i32,
}

/// For a tap that can underflow on a non-power-of-two span: when `diff > 0`,
/// `cursor < diff` wraps via `((2^31 - diff) % pair_span + cursor) % pair_span`
/// to match 32-bit `wrapping_sub` followed by `% span`.
#[derive(Debug, Clone, Copy, Default)]
struct NegTap {
    off: u32,
    diff: u32,
}

impl NegTap {
    #[inline(always)]
    fn resolve(self, cursor: u32, span: u32) -> usize {
        if self.diff != 0 && cursor >= self.diff { (cursor - self.diff) as usize } else { wrap_add(cursor, self.off, span) }
    }

    #[inline(always)]
    fn resolve_run(self, cursor: u32, span: u32, run: &mut u32) -> usize {
        if self.diff == 0 {
            return resolve_pos_run(self.off, cursor, span, run);
        }
        if cursor >= self.diff {
            return (cursor - self.diff) as usize;
        }
        *run = (*run).min(self.diff - cursor);
        resolve_pos_run(self.off, cursor, span, run)
    }
}

/// Unit state: registers, buffer cursor, precomputed sample-pair tap offsets and gains.
#[derive(Debug, Clone)]
pub(crate) struct Reverb {
    tick: u32,
    base: u32,
    cursor_pair: u32,
    pair_span: u32,
    out: (i32, i32),
    /// Output volume left, as a signed register value.
    pub(crate) out_left: i16,
    /// Output volume right.
    pub(crate) out_right: i16,
    /// Master write enable (SPUCNT bit 7).
    pub(crate) enabled: bool,
    pow2_span: bool,
    work_clean: bool,
    has_neg_tap: bool,
    model: ReverbModel,
    gains: Gains,
    left: [u32; TAPS],
    right: [u32; TAPS],
    left_neg: [NegTap; 4],
    right_neg: [NegTap; 4],
    regs: [u16; 32],
}

const NEG_SLOTS: [usize; 4] = [M_SAME_PREV, M_DIFF_PREV, APF1_D, APF2_D];

#[inline(always)]
fn sat(value: i32) -> i32 {
    value.clamp(i32::from(i16::MIN), i32::from(i16::MAX))
}

#[inline(always)]
fn mul_gain(sample: i32, volume: i32) -> i32 {
    sample.wrapping_mul(volume) >> VOLUME_BITS
}

#[inline(always)]
fn wrap_add(cursor: u32, off: u32, span: u32) -> usize {
    let w = cursor + off;
    (if w >= span { w - span } else { w }) as usize
}

#[inline(always)]
fn resolve_pos_run(off: u32, cursor: u32, span: u32, run: &mut u32) -> usize {
    let pos = cursor + off;
    if pos < span {
        *run = (*run).min(span - pos);
        pos as usize
    } else {
        (pos - span) as usize
    }
}

#[inline(always)]
fn resolve_run(taps: &[u32; TAPS], neg: Option<&[NegTap; 4]>, cursor: u32, span: u32, run: &mut u32) -> [usize; TAPS] {
    let mut out = [0usize; TAPS];
    for i in 0..TAPS {
        out[i] = resolve_pos_run(taps[i], cursor, span, run);
    }
    if let Some(n) = neg {
        for (slot, nt) in NEG_SLOTS.into_iter().zip(*n) {
            out[slot] = nt.resolve_run(cursor, span, run);
        }
    }
    out
}

#[inline(always)]
fn resolve_single(taps: &[u32; TAPS], neg: Option<&[NegTap; 4]>, cursor: u32, span: u32) -> [usize; TAPS] {
    let mut out = [0usize; TAPS];
    for i in 0..TAPS {
        out[i] = wrap_add(cursor, taps[i], span);
    }
    if let Some(n) = neg {
        for (slot, nt) in NEG_SLOTS.into_iter().zip(*n) {
            out[slot] = nt.resolve(cursor, span);
        }
    }
    out
}

#[inline(always)]
fn resolve_pow2(taps: &[u32; TAPS], cursor: u32, len: usize) -> [usize; TAPS] {
    // Deriving `mask` from `pairs.len()` in `usize` lets LLVM drop all 14 bounds checks.
    let mask = len - 1;
    let cur = cursor as usize;
    let mut out = [0usize; TAPS];
    for i in 0..TAPS {
        out[i] = cur.wrapping_add(taps[i] as usize) & mask;
    }
    out
}

#[inline(always)]
fn shifted(base: &[usize; TAPS], step: usize) -> [usize; TAPS] {
    core::array::from_fn(|i| base[i] + step)
}

#[inline(always)]
fn max_tap(taps: &[usize; TAPS]) -> usize {
    taps.iter().copied().max().unwrap_or(0)
}

#[inline(always)]
fn read_pair(pairs: &[[u8; 2]], i: usize) -> i32 {
    i32::from(i16::from_le_bytes(pairs[i]))
}

#[inline(always)]
fn write_pair<const ENABLED: bool>(pairs: &mut [[u8; 2]], i: usize, v: i32) {
    if ENABLED {
        pairs[i] = (sat(v) as i16).to_le_bytes();
    }
}

#[inline(always)]
fn eval_reflect<const ENABLED: bool>(pairs: &mut [[u8; 2]], prev_i: usize, src_i: usize, dst_i: usize, g: &Gains, input: i32) {
    let prev = read_pair(pairs, prev_i);
    let src = read_pair(pairs, src_i);
    write_pair::<ENABLED>(pairs, dst_i, mul_gain(input + mul_gain(src, g.v_wall) - prev, g.v_iir) + prev);
}

#[inline(always)]
fn eval_comb(pairs: &[[u8; 2]], s: &[usize; TAPS], g: &Gains) -> i32 {
    mul_gain(read_pair(pairs, s[COMB1]), g.v_comb1)
        + mul_gain(read_pair(pairs, s[COMB2]), g.v_comb2)
        + mul_gain(read_pair(pairs, s[COMB3]), g.v_comb3)
        + mul_gain(read_pair(pairs, s[COMB4]), g.v_comb4)
}

#[inline(always)]
fn eval_apf<const ENABLED: bool>(pairs: &mut [[u8; 2]], out: i32, d_i: usize, m_i: usize, vol: i32) -> i32 {
    let delayed = read_pair(pairs, d_i);
    let v = out - mul_gain(delayed, vol);
    write_pair::<ENABLED>(pairs, m_i, v);
    mul_gain(v, vol) + delayed
}

#[inline(always)]
fn eval_side<const ENABLED: bool>(pairs: &mut [[u8; 2]], s: &[usize; TAPS], g: &Gains, input: i32, out_vol: i16) -> i32 {
    eval_reflect::<ENABLED>(pairs, s[M_SAME_PREV], s[D_SAME], s[M_SAME], g, input);
    eval_reflect::<ENABLED>(pairs, s[M_DIFF_PREV], s[D_DIFF], s[M_DIFF], g, input);
    let out = eval_comb(pairs, s, g);
    let out = eval_apf::<ENABLED>(pairs, out, s[APF1_D], s[APF1_M], g.v_apf1);
    let out = eval_apf::<ENABLED>(pairs, out, s[APF2_D], s[APF2_M], g.v_apf2);
    sat(out.wrapping_mul(i32::from(out_vol)) >> VOLUME_BITS)
}

#[inline(always)]
fn eval_legacy<const ENABLED: bool>(pairs: &mut [[u8; 2]], l: &[usize; TAPS], r: &[usize; TAPS], g: &Gains, input: (i32, i32), out_vol: (i16, i16)) -> (i32, i32) {
    // Interleaved stage order matches Legacy timing when taps alias on small spans.
    eval_reflect::<ENABLED>(pairs, l[M_SAME_PREV], l[D_SAME], l[M_SAME], g, input.0);
    eval_reflect::<ENABLED>(pairs, r[M_SAME_PREV], r[D_SAME], r[M_SAME], g, input.1);
    eval_reflect::<ENABLED>(pairs, l[M_DIFF_PREV], l[D_DIFF], l[M_DIFF], g, input.0);
    eval_reflect::<ENABLED>(pairs, r[M_DIFF_PREV], r[D_DIFF], r[M_DIFF], g, input.1);
    let lo = eval_comb(pairs, l, g);
    let ro = eval_comb(pairs, r, g);
    let lo = eval_apf::<ENABLED>(pairs, lo, l[APF1_D], l[APF1_M], g.v_apf1);
    let ro = eval_apf::<ENABLED>(pairs, ro, r[APF1_D], r[APF1_M], g.v_apf1);
    let lo = eval_apf::<ENABLED>(pairs, lo, l[APF2_D], l[APF2_M], g.v_apf2);
    let ro = eval_apf::<ENABLED>(pairs, ro, r[APF2_D], r[APF2_M], g.v_apf2);
    (sat(lo.wrapping_mul(i32::from(out_vol.0)) >> VOLUME_BITS), sat(ro.wrapping_mul(i32::from(out_vol.1)) >> VOLUME_BITS))
}

fn offset_pos(delta_bytes: u32, pair_span: u32) -> u32 {
    (delta_bytes >> 1) % pair_span
}

fn offset_neg(diff_bytes: u32, pair_span: u32, pow2_span: bool) -> (u32, NegTap, bool) {
    let diff_pairs = diff_bytes >> 1;
    if pow2_span {
        let off = 0u32.wrapping_sub(diff_pairs) & (pair_span - 1);
        (off, NegTap { off, diff: 0 }, false)
    } else {
        // `(2^32 - 2*diff_pairs) % (2*pair_span) == 2 * ((2^31 - diff_pairs) % pair_span)`.
        let neg_off = 0x8000_0000u32.wrapping_sub(diff_pairs) % pair_span;
        (neg_off, NegTap { off: neg_off, diff: diff_pairs }, true)
    }
}

fn tap_at(reg: u16, unit: u32, minus: u32, pair_span: u32, pow2_span: bool) -> (u32, NegTap, bool) {
    let byte_off = u32::from(reg) * unit;
    if byte_off >= minus {
        let off = offset_pos(byte_off - minus, pair_span);
        (off, NegTap { off, diff: 0 }, false)
    } else {
        offset_neg(minus - byte_off, pair_span, pow2_span)
    }
}

fn tap_apf(m_reg: u16, d_reg: u16, unit: u32, pair_span: u32, pow2_span: bool) -> (u32, NegTap, bool) {
    let (m, d) = (u32::from(m_reg), u32::from(d_reg));
    if m >= d {
        let off = offset_pos((m - d) * unit, pair_span);
        (off, NegTap { off, diff: 0 }, false)
    } else {
        offset_neg((d - m) * unit, pair_span, pow2_span)
    }
}

#[allow(clippy::too_many_arguments)]
fn build_side(
    regs: &[u16; 32],
    unit: u32,
    pair_span: u32,
    pow2_span: bool,
    m_same: usize,
    d_same: usize,
    m_diff: usize,
    d_diff: usize,
    comb: [usize; 4],
    m_apf1: usize,
    m_apf2: usize,
) -> ([u32; TAPS], [NegTap; 4], bool) {
    let (msp, n0, f0) = tap_at(regs[m_same], unit, SAMPLE_BYTES, pair_span, pow2_span);
    let (mdp, n1, f1) = tap_at(regs[m_diff], unit, SAMPLE_BYTES, pair_span, pow2_span);
    let (a1d, n2, f2) = tap_apf(regs[m_apf1], regs[D_APF1], unit, pair_span, pow2_span);
    let (a2d, n3, f3) = tap_apf(regs[m_apf2], regs[D_APF2], unit, pair_span, pow2_span);
    let pos = |r: usize| offset_pos(u32::from(regs[r]) * unit, pair_span);
    let taps = [msp, pos(d_same), pos(m_same), mdp, pos(d_diff), pos(m_diff), pos(comb[0]), pos(comb[1]), pos(comb[2]), pos(comb[3]), a1d, pos(m_apf1), a2d, pos(m_apf2)];
    (taps, [n0, n1, n2, n3], f0 | f1 | f2 | f3)
}

impl Reverb {
    /// A unit with all registers zero and the work area at `base` (bytes).
    pub(crate) fn new(base: u32) -> Self {
        let mut reverb = Self {
            tick: 0,
            base: base.min(RAM_LAST_PAIR) & !1,
            cursor_pair: 0,
            pair_span: 0,
            out: (0, 0),
            out_left: 0,
            out_right: 0,
            enabled: false,
            pow2_span: false,
            work_clean: false,
            has_neg_tap: false,
            model: ReverbModel::Hardware,
            gains: Gains::default(),
            left: [0; TAPS],
            right: [0; TAPS],
            left_neg: [NegTap::default(); 4],
            right_neg: [NegTap::default(); 4],
            regs: [0; 32],
        };
        reverb.recompute();
        reverb
    }

    pub(crate) fn base(&self) -> u32 {
        self.base
    }

    pub(crate) fn mark_work_clean(&mut self) {
        self.work_clean = true;
    }

    pub(crate) fn mark_ram_dirty(&mut self) {
        self.work_clean = false;
    }

    pub(crate) fn notify_ram_write(&mut self, address: u32, len: usize) {
        if !self.work_clean || len == 0 {
            return;
        }
        let start = (address as usize) % RAM_SIZE;
        let base = self.base as usize;
        if len >= RAM_SIZE || start >= base || start + len > base {
            self.work_clean = false;
        }
    }

    /// Choose the delay-line timing; call before the first sample.
    pub(crate) fn set_model(&mut self, model: ReverbModel) {
        self.model = model;
        self.recompute();
    }

    /// Load the 32 registers of a preset.
    pub(crate) fn load_preset(&mut self, preset: &ReverbPreset) {
        self.regs = *preset;
        self.recompute();
    }

    /// Write one reverb register (`0..32`, matching `0x1C0..=0x1FE`).
    pub(crate) fn set_register(&mut self, index: usize, value: u16) {
        if let Some(slot) = self.regs.get_mut(index) {
            *slot = value;
            self.recompute();
        }
    }

    /// Move the work area; this also resets the buffer address (psx-spx: writing
    /// mBASE sets the current buffer address).
    pub(crate) fn set_base(&mut self, base: u32) {
        let clamped = base.min(RAM_LAST_PAIR) & !1;
        if clamped < self.base {
            self.work_clean = false;
        }
        self.base = clamped;
        self.cursor_pair = 0;
        self.recompute();
    }

    fn recompute(&mut self) {
        let r = &self.regs;
        self.gains = Gains {
            v_iir: i32::from(r[V_IIR] as i16),
            v_wall: i32::from(r[V_WALL] as i16),
            v_comb1: i32::from(r[V_COMB1] as i16),
            v_comb2: i32::from(r[V_COMB2] as i16),
            v_comb3: i32::from(r[V_COMB3] as i16),
            v_comb4: i32::from(r[V_COMB4] as i16),
            v_apf1: i32::from(r[V_APF1] as i16),
            v_apf2: i32::from(r[V_APF2] as i16),
            v_lin: i32::from(r[V_LIN] as i16),
            v_rin: i32::from(r[V_RIN] as i16),
        };
        let pair_span = (RAM_SIZE as u32 - self.base) >> 1;
        let pow2_span = pair_span.is_power_of_two();
        self.pair_span = pair_span;
        self.pow2_span = pow2_span;
        let unit = self.model.unit();
        let (left, left_neg, l_neg) = build_side(r, unit, pair_span, pow2_span, M_LSAME, D_LSAME, M_LDIFF, D_RDIFF, [M_LCOMB1, M_LCOMB2, M_LCOMB3, M_LCOMB4], M_LAPF1, M_LAPF2);
        let (right, right_neg, r_neg) = build_side(r, unit, pair_span, pow2_span, M_RSAME, D_RSAME, M_RDIFF, D_LDIFF, [M_RCOMB1, M_RCOMB2, M_RCOMB3, M_RCOMB4], M_RAPF1, M_RAPF2);
        self.left = left;
        self.right = right;
        self.left_neg = left_neg;
        self.right_neg = right_neg;
        self.has_neg_tap = l_neg | r_neg;
    }

    #[inline(always)]
    fn advance_cursor(&mut self) {
        let next = self.cursor_pair + 1;
        self.cursor_pair = if next >= self.pair_span { 0 } else { next };
    }

    #[inline(always)]
    fn resolve_for_single(&self, taps: &[u32; TAPS], neg: &[NegTap; 4], cursor: u32, len: usize) -> [usize; TAPS] {
        if self.pow2_span && len != 0 && len == self.pair_span as usize { resolve_pow2(taps, cursor, len) } else { resolve_single(taps, self.has_neg_tap.then_some(neg), cursor, self.pair_span) }
    }

    #[inline(always)]
    fn eval_side_single(&self, pairs: &mut [[u8; 2]], cursor: u32, taps: &[u32; TAPS], neg: &[NegTap; 4], input: i32, out_vol: i16) -> i32 {
        let s = self.resolve_for_single(taps, neg, cursor, pairs.len());
        if self.enabled { eval_side::<true>(pairs, &s, &self.gains, input, out_vol) } else { eval_side::<false>(pairs, &s, &self.gains, input, out_vol) }
    }

    #[inline(always)]
    fn eval_legacy_single(&self, pairs: &mut [[u8; 2]], cursor: u32, lin: i32, rin: i32) -> (i32, i32) {
        let len = pairs.len();
        let l = self.resolve_for_single(&self.left, &self.left_neg, cursor, len);
        let r = self.resolve_for_single(&self.right, &self.right_neg, cursor, len);
        if self.enabled {
            eval_legacy::<true>(pairs, &l, &r, &self.gains, (lin, rin), (self.out_left, self.out_right))
        } else {
            eval_legacy::<false>(pairs, &l, &r, &self.gains, (lin, rin), (self.out_left, self.out_right))
        }
    }

    fn skip_block(&mut self, out: &mut [(i32, i32)]) {
        let n = out.len();
        if n == 0 {
            return;
        }
        let span = u64::from(self.pair_span);
        if self.model == ReverbModel::Legacy {
            out.fill((0, 0));
            self.out = (0, 0);
            self.tick = self.tick.wrapping_add(n as u32);
            self.cursor_pair = ((u64::from(self.cursor_pair) + (n as u64 % span)) % span) as u32;
            return;
        }
        let tick0 = self.tick;
        let right_turns = (n as u64 + u64::from(tick0 & 1)) >> 1;
        if tick0 & 1 == 0 {
            out[0] = (0, self.out.1);
            self.out.0 = 0;
            if n >= 2 {
                self.out.1 = 0;
            }
        } else {
            out[0] = (self.out.0, 0);
            self.out.1 = 0;
            if n >= 2 {
                self.out.0 = 0;
            }
        }
        out[1..].fill((0, 0));
        self.tick = tick0.wrapping_add(n as u32);
        self.cursor_pair = ((u64::from(self.cursor_pair) + (right_turns % span)) % span) as u32;
    }

    /// Run one 44.1 kHz sample: feed the reverb-send mix, return the reverb output.
    #[inline]
    pub(crate) fn process(&mut self, ram: &mut [u8], input_left: i32, input_right: i32) -> (i32, i32) {
        let right_turn = self.tick & 1 == 1;
        self.tick = self.tick.wrapping_add(1);
        if self.model == ReverbModel::Legacy {
            let lin = mul_gain(input_left, self.gains.v_lin);
            let rin = mul_gain(input_right, self.gains.v_rin);
            if (!self.enabled && self.out_left == 0 && self.out_right == 0) || (self.work_clean && lin == 0 && rin == 0) {
                self.out = (0, 0);
                self.advance_cursor();
                return self.out;
            }
            if lin != 0 || rin != 0 {
                self.work_clean = false;
            }
            let pairs = ram[self.base as usize..RAM_SIZE].as_chunks_mut::<2>().0;
            self.out = self.eval_legacy_single(pairs, self.cursor_pair, lin, rin);
            self.advance_cursor();
            return self.out;
        }
        if right_turn {
            let rin = mul_gain(input_right, self.gains.v_rin);
            if (!self.enabled && self.out_right == 0) || (self.work_clean && rin == 0) {
                self.out.1 = 0;
                self.advance_cursor();
                return self.out;
            }
            if rin != 0 {
                self.work_clean = false;
            }
            let pairs = ram[self.base as usize..RAM_SIZE].as_chunks_mut::<2>().0;
            self.out.1 = self.eval_side_single(pairs, self.cursor_pair, &self.right, &self.right_neg, rin, self.out_right);
            self.advance_cursor();
        } else {
            let lin = mul_gain(input_left, self.gains.v_lin);
            if (!self.enabled && self.out_left == 0) || (self.work_clean && lin == 0) {
                self.out.0 = 0;
                return self.out;
            }
            if lin != 0 {
                self.work_clean = false;
            }
            let pairs = ram[self.base as usize..RAM_SIZE].as_chunks_mut::<2>().0;
            self.out.0 = self.eval_side_single(pairs, self.cursor_pair, &self.left, &self.left_neg, lin, self.out_left);
        }
        self.out
    }

    /// Process a block of 44.1 kHz stereo frames over wrap-free contiguous buffer chunks.
    pub(crate) fn process_block(&mut self, ram: &mut [u8], send: &[(i32, i32)], out: &mut [(i32, i32)]) {
        debug_assert_eq!(send.len(), out.len());
        let total = send.len();
        if total == 0 {
            return;
        }
        let g = self.gains;
        if !self.enabled && self.out_left == 0 && self.out_right == 0 {
            self.skip_block(out);
            return;
        }
        if self.work_clean {
            let tick0 = self.tick;
            let legacy = self.model == ReverbModel::Legacy;
            let active = send.iter().enumerate().any(|(i, &(l, r))| {
                if legacy {
                    mul_gain(l, g.v_lin) != 0 || mul_gain(r, g.v_rin) != 0
                } else if (tick0.wrapping_add(i as u32)) & 1 == 1 {
                    mul_gain(r, g.v_rin) != 0
                } else {
                    mul_gain(l, g.v_lin) != 0
                }
            });
            if !active {
                self.skip_block(out);
                return;
            }
            self.work_clean = false;
        }
        if self.model == ReverbModel::Legacy {
            self.process_block_legacy(ram, send, out);
            return;
        }

        let mut pos = 0usize;
        if self.tick & 1 == 1 {
            out[0] = self.process(ram, send[0].0, send[0].1);
            pos = 1;
        }
        let cycles = (total - pos) / 2;
        if cycles > 0 {
            let pairs = ram[self.base as usize..RAM_SIZE].as_chunks_mut::<2>().0;
            let s_slice = &send[pos..pos + cycles * 2];
            let o_slice = &mut out[pos..pos + cycles * 2];
            let (out_left, out_right) = (self.out_left, self.out_right);
            let (mut out_l, mut out_r) = self.out;
            let (mut cur, span) = (self.cursor_pair, self.pair_span);
            let mut done = 0usize;

            if self.enabled && pairs.len() == span as usize {
                let l_neg = self.has_neg_tap.then_some(&self.left_neg);
                let r_neg = self.has_neg_tap.then_some(&self.right_neg);
                while done < cycles {
                    let mut run = (span - cur).min((cycles - done).min(span as usize) as u32);
                    let rl = resolve_run(&self.left, l_neg, cur, span, &mut run);
                    let rr = resolve_run(&self.right, r_neg, cur, span, &mut run);
                    let run_len = run as usize;
                    if max_tap(&rl).max(max_tap(&rr)) + run_len > pairs.len() {
                        break;
                    }
                    for k in 0..run_len {
                        let idx = (done + k) * 2;
                        out_l = eval_side::<true>(pairs, &shifted(&rl, k), &g, mul_gain(s_slice[idx].0, g.v_lin), out_left);
                        o_slice[idx] = (out_l, out_r);
                        out_r = eval_side::<true>(pairs, &shifted(&rr, k), &g, mul_gain(s_slice[idx + 1].1, g.v_rin), out_right);
                        o_slice[idx + 1] = (out_l, out_r);
                    }
                    cur += run;
                    if cur >= span {
                        cur = 0;
                    }
                    done += run_len;
                }
            }
            for k in done..cycles {
                let idx = k * 2;
                out_l = self.eval_side_single(pairs, cur, &self.left, &self.left_neg, mul_gain(s_slice[idx].0, g.v_lin), out_left);
                o_slice[idx] = (out_l, out_r);
                out_r = self.eval_side_single(pairs, cur, &self.right, &self.right_neg, mul_gain(s_slice[idx + 1].1, g.v_rin), out_right);
                o_slice[idx + 1] = (out_l, out_r);
                cur += 1;
                if cur >= span {
                    cur = 0;
                }
            }
            self.out = (out_l, out_r);
            self.cursor_pair = cur;
            self.tick = self.tick.wrapping_add((cycles * 2) as u32);
            pos += cycles * 2;
        }
        if pos < total {
            out[pos] = self.process(ram, send[pos].0, send[pos].1);
        }
    }

    fn process_block_legacy(&mut self, ram: &mut [u8], send: &[(i32, i32)], out: &mut [(i32, i32)]) {
        let total = send.len();
        let pairs = ram[self.base as usize..RAM_SIZE].as_chunks_mut::<2>().0;
        let g = self.gains;
        let (out_left, out_right) = (self.out_left, self.out_right);
        let (mut cur, span) = (self.cursor_pair, self.pair_span);
        let mut done = 0usize;

        if self.enabled && pairs.len() == span as usize {
            let l_neg = self.has_neg_tap.then_some(&self.left_neg);
            let r_neg = self.has_neg_tap.then_some(&self.right_neg);
            while done < total {
                let mut run = (span - cur).min((total - done).min(span as usize) as u32);
                let rl = resolve_run(&self.left, l_neg, cur, span, &mut run);
                let rr = resolve_run(&self.right, r_neg, cur, span, &mut run);
                let run_len = run as usize;
                if max_tap(&rl).max(max_tap(&rr)) + run_len > pairs.len() {
                    break;
                }
                for k in 0..run_len {
                    let idx = done + k;
                    let o = eval_legacy::<true>(pairs, &shifted(&rl, k), &shifted(&rr, k), &g, (mul_gain(send[idx].0, g.v_lin), mul_gain(send[idx].1, g.v_rin)), (out_left, out_right));
                    out[idx] = o;
                    self.out = o;
                }
                cur += run;
                if cur >= span {
                    cur = 0;
                }
                done += run_len;
            }
        }
        for k in done..total {
            let o = self.eval_legacy_single(pairs, cur, mul_gain(send[k].0, g.v_lin), mul_gain(send[k].1, g.v_rin));
            out[k] = o;
            self.out = o;
            cur += 1;
            if cur >= span {
                cur = 0;
            }
        }
        self.cursor_pair = cur;
        self.tick = self.tick.wrapping_add(total as u32);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tables::REVERB_PRESETS;
    use super::*;
    use alloc::vec;
    use alloc::vec::Vec;

    #[derive(Clone)]
    struct RefReverb {
        regs: [u16; 32],
        base: u32,
        cursor: u32,
        out_left: i16,
        out_right: i16,
        enabled: bool,
        tick: u32,
        out: (i32, i32),
        model: ReverbModel,
    }

    impl RefReverb {
        fn new(base: u32) -> Self {
            Self { regs: [0; 32], base, cursor: base, out_left: 0, out_right: 0, enabled: false, tick: 0, out: (0, 0), model: ReverbModel::Hardware }
        }

        fn set_base(&mut self, base: u32) {
            self.base = base.min(RAM_LAST_PAIR);
            self.cursor = self.base;
        }

        fn wrap(&self, address: u32) -> u32 {
            let span = RAM_SIZE as u32 - self.base;
            let mut a = address & !1;
            if a >= RAM_SIZE as u32 || a < self.base {
                a = self.base + (a.wrapping_sub(self.base)) % span;
            }
            a
        }

        fn at(&self, register: usize, minus: u32) -> u32 {
            self.wrap(self.cursor.wrapping_add(u32::from(self.regs[register]) * self.model.unit()).wrapping_sub(minus))
        }

        fn read(&self, ram: &[u8], address: u32) -> i32 {
            let a = address as usize;
            i32::from(i16::from_le_bytes([ram[a], ram[a + 1]]))
        }

        fn write(&self, ram: &mut [u8], address: u32, value: i32) {
            if self.enabled {
                let a = address as usize;
                ram[a..a + 2].copy_from_slice(&(sat(value) as i16).to_le_bytes());
            }
        }

        fn mul(&self, sample: i32, vol: u16) -> i32 {
            mul_gain(sample, i32::from(vol as i16))
        }

        fn reflect(&self, ram: &mut [u8], input: i32, m: usize, d: usize) {
            let prev = self.read(ram, self.at(m, SAMPLE_BYTES));
            let src = self.read(ram, self.at(d, 0));
            self.write(ram, self.at(m, 0), self.mul(input + self.mul(src, self.regs[V_WALL]) - prev, self.regs[V_IIR]) + prev);
        }

        fn all_pass(&self, ram: &mut [u8], value: i32, m: usize, d: usize, volume: usize) -> i32 {
            let delayed_at = self.wrap(self.cursor.wrapping_add(u32::from(self.regs[m]).wrapping_sub(u32::from(self.regs[d])).wrapping_mul(self.model.unit())));
            let delayed = self.read(ram, delayed_at);
            let value = value - self.mul(delayed, self.regs[volume]);
            self.write(ram, self.at(m, 0), value);
            self.mul(value, self.regs[volume]) + delayed
        }

        fn comb(&self, ram: &[u8], taps: [usize; 4]) -> i32 {
            taps.into_iter().zip([V_COMB1, V_COMB2, V_COMB3, V_COMB4]).fold(0, |s, (t, v)| s + self.mul(self.read(ram, self.at(t, 0)), self.regs[v]))
        }

        fn process(&mut self, ram: &mut [u8], input_left: i32, input_right: i32) -> (i32, i32) {
            let right_turn = self.tick & 1 == 1;
            self.tick = self.tick.wrapping_add(1);
            if self.model == ReverbModel::Legacy {
                let lin = self.mul(input_left, self.regs[V_LIN]);
                let rin = self.mul(input_right, self.regs[V_RIN]);
                self.reflect(ram, lin, M_LSAME, D_LSAME);
                self.reflect(ram, rin, M_RSAME, D_RSAME);
                self.reflect(ram, lin, M_LDIFF, D_RDIFF);
                self.reflect(ram, rin, M_RDIFF, D_LDIFF);
                let lo = self.comb(ram, [M_LCOMB1, M_LCOMB2, M_LCOMB3, M_LCOMB4]);
                let ro = self.comb(ram, [M_RCOMB1, M_RCOMB2, M_RCOMB3, M_RCOMB4]);
                let lo = self.all_pass(ram, lo, M_LAPF1, D_APF1, V_APF1);
                let ro = self.all_pass(ram, ro, M_RAPF1, D_APF1, V_APF1);
                let lo = self.all_pass(ram, lo, M_LAPF2, D_APF2, V_APF2);
                let ro = self.all_pass(ram, ro, M_RAPF2, D_APF2, V_APF2);
                self.out = (sat(lo.wrapping_mul(i32::from(self.out_left)) >> VOLUME_BITS), sat(ro.wrapping_mul(i32::from(self.out_right)) >> VOLUME_BITS));
                self.cursor += SAMPLE_BYTES;
                if self.cursor > RAM_LAST_PAIR {
                    self.cursor = self.base;
                }
                return self.out;
            }
            if right_turn {
                let rin = self.mul(input_right, self.regs[V_RIN]);
                self.reflect(ram, rin, M_RSAME, D_RSAME);
                self.reflect(ram, rin, M_RDIFF, D_LDIFF);
                let out = self.comb(ram, [M_RCOMB1, M_RCOMB2, M_RCOMB3, M_RCOMB4]);
                let out = self.all_pass(ram, out, M_RAPF1, D_APF1, V_APF1);
                let out = self.all_pass(ram, out, M_RAPF2, D_APF2, V_APF2);
                self.out.1 = sat(out.wrapping_mul(i32::from(self.out_right)) >> VOLUME_BITS);
                self.cursor += SAMPLE_BYTES;
                if self.cursor > RAM_LAST_PAIR {
                    self.cursor = self.base;
                }
            } else {
                let lin = self.mul(input_left, self.regs[V_LIN]);
                self.reflect(ram, lin, M_LSAME, D_LSAME);
                self.reflect(ram, lin, M_LDIFF, D_RDIFF);
                let out = self.comb(ram, [M_LCOMB1, M_LCOMB2, M_LCOMB3, M_LCOMB4]);
                let out = self.all_pass(ram, out, M_LAPF1, D_APF1, V_APF1);
                let out = self.all_pass(ram, out, M_LAPF2, D_APF2, V_APF2);
                self.out.0 = sat(out.wrapping_mul(i32::from(self.out_left)) >> VOLUME_BITS);
            }
            self.out
        }
    }

    fn seeded_ram(seed: u32) -> Vec<u8> {
        let mut ram = vec![0u8; RAM_SIZE];
        let mut state = seed;
        for byte in &mut ram {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            *byte = (state >> 24) as u8;
        }
        ram
    }

    fn seeded_inputs(count: usize, seed: u32) -> Vec<(i32, i32)> {
        let mut state = seed;
        (0..count)
            .map(|_| {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                let l = (state as i32) >> 16;
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                let r = (state as i32) >> 16;
                (l, r)
            })
            .collect()
    }

    fn assert_pair_eq(label: &str, r: &RefReverb, o: &Reverb, r_ram: &[u8], o_ram: &[u8]) {
        assert_eq!(r.out, o.out, "{label}: output state mismatch");
        assert_eq!(r.tick, o.tick, "{label}: tick mismatch");
        assert_eq!(r_ram, o_ram, "{label}: RAM mismatch");
    }

    #[test]
    fn differential_all_presets_models_and_bases() {
        let bases = [0x70000, 0x73210, 0x7FF00, 0x7FFFA, 0x7FFFE, 0x7FFFF];
        let inputs = seeded_inputs(600, 0xCAFE_BABE);
        let init_ram = seeded_ram(0x1234_5678);

        for model in [ReverbModel::Hardware, ReverbModel::Legacy] {
            for base in bases {
                for (preset_idx, preset) in REVERB_PRESETS.iter().enumerate() {
                    let (mut r_ram, mut o_ram, mut b_ram) = (init_ram.clone(), init_ram.clone(), init_ram.clone());
                    let mut r = RefReverb::new(base);
                    r.model = model;
                    r.regs = *preset;
                    r.set_base(base);
                    r.out_left = 0x5678;
                    r.out_right = -0x3210;
                    r.enabled = true;

                    let mut o = Reverb::new(base);
                    o.set_model(model);
                    o.load_preset(preset);
                    o.set_base(base);
                    o.out_left = 0x5678;
                    o.out_right = -0x3210;
                    o.enabled = true;
                    let mut b = o.clone();

                    for (i, &(l, rr)) in inputs.iter().enumerate() {
                        assert_eq!(r.process(&mut r_ram, l, rr), o.process(&mut o_ram, l, rr), "model={model:?} base={base:#x} preset={preset_idx} i={i}");
                    }
                    assert_pair_eq("process", &r, &o, &r_ram, &o_ram);

                    let chunk_sizes = [1, 2, 3, 7, 15, 64, 137, 600];
                    let (mut pos, mut idx) = (0, 0);
                    let mut out_buf = vec![(0i32, 0i32); inputs.len()];
                    while pos < inputs.len() {
                        let n = chunk_sizes[idx % chunk_sizes.len()].min(inputs.len() - pos);
                        b.process_block(&mut b_ram, &inputs[pos..pos + n], &mut out_buf[pos..pos + n]);
                        pos += n;
                        idx += 1;
                    }
                    assert_pair_eq("process_block", &r, &b, &r_ram, &b_ram);
                }
            }
        }
    }

    #[test]
    fn differential_register_updates_negative_deltas_and_wrap_boundaries() {
        let init_ram = seeded_ram(0xDEAD_BEEF);
        for model in [ReverbModel::Hardware, ReverbModel::Legacy] {
            for base in [0x7FF00, 0x7FF02, 0x7FFFA, 0x73210, 0x78000] {
                let (mut r_ram, mut o_ram, mut b_ram) = (init_ram.clone(), init_ram.clone(), init_ram.clone());
                let mut r = RefReverb::new(base);
                let mut o = Reverb::new(base);
                let mut b = Reverb::new(base);
                r.model = model;
                o.set_model(model);
                b.set_model(model);
                r.set_base(base);
                o.set_base(base);
                b.set_base(base);
                r.regs = REVERB_PRESETS[5];
                o.load_preset(&REVERB_PRESETS[5]);
                b.load_preset(&REVERB_PRESETS[5]);
                r.enabled = true;
                o.enabled = true;
                b.enabled = true;
                r.out_left = 0x7FFF;
                o.out_left = 0x7FFF;
                b.out_left = 0x7FFF;
                r.out_right = -0x8000;
                o.out_right = -0x8000;
                b.out_right = -0x8000;

                for &(reg, val) in
                    &[(M_LSAME, 0), (M_RSAME, 0), (M_LDIFF, 0), (M_RDIFF, 0), (D_APF1, 0x0200), (D_APF2, 0x0350), (M_LAPF1, 0x0010), (M_RAPF1, 0x0005), (M_LAPF2, 0x0100), (M_RAPF2, 0x034F)]
                {
                    r.regs[reg] = val;
                    o.set_register(reg, val);
                    b.set_register(reg, val);
                }

                let mut state = 0x0102_0304u32;
                let mut next_u32 = || {
                    state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                    state
                };
                for round in 0..8 {
                    let inputs = seeded_inputs(173, next_u32());
                    let mut out_b = vec![(0i32, 0i32); inputs.len()];
                    for (i, &(l, rr)) in inputs.iter().enumerate() {
                        assert_eq!(r.process(&mut r_ram, l, rr), o.process(&mut o_ram, l, rr), "round={round} model={model:?} base={base:#x} i={i}");
                    }
                    b.process_block(&mut b_ram, &inputs, &mut out_b);
                    assert_pair_eq("neg/wrap process", &r, &o, &r_ram, &o_ram);
                    assert_pair_eq("neg/wrap block", &r, &b, &r_ram, &b_ram);

                    let reg = (round * 7) % 32;
                    let val = (next_u32() & 0xFFFF) as u16;
                    r.regs[reg] = val;
                    o.set_register(reg, val);
                    b.set_register(reg, val);
                    if round % 3 == 1 {
                        let en = !r.enabled;
                        r.enabled = en;
                        o.enabled = en;
                        b.enabled = en;
                    }
                    if round == 4 {
                        let new_base = if base == 0x7FF00 { 0x7FE80 } else { 0x7FF20 };
                        r.set_base(new_base);
                        o.set_base(new_base);
                        b.set_base(new_base);
                    }
                    if round == 5 {
                        r.out_left = 0;
                        o.out_left = 0;
                        b.out_left = 0;
                        r.out_right = 0;
                        o.out_right = 0;
                        b.out_right = 0;
                    }
                    if round == 6 {
                        r.out_left = 0x4000;
                        o.out_left = 0x4000;
                        b.out_left = 0x4000;
                        r.out_right = 0x2000;
                        o.out_right = 0x2000;
                        b.out_right = 0x2000;
                        r.enabled = true;
                        o.enabled = true;
                        b.enabled = true;
                    }
                }
            }
        }
    }

    #[test]
    fn silent_and_dormant_fast_paths_preserve_state() {
        let base = 0x70000;
        let (mut r_ram, mut o_ram, mut b_ram) = (vec![0u8; RAM_SIZE], vec![0u8; RAM_SIZE], vec![0u8; RAM_SIZE]);
        let mut r = RefReverb::new(base);
        let mut o = Reverb::new(base);
        let mut b = Reverb::new(base);
        r.regs = REVERB_PRESETS[1];
        o.load_preset(&REVERB_PRESETS[1]);
        b.load_preset(&REVERB_PRESETS[1]);
        r.enabled = true;
        o.enabled = true;
        b.enabled = true;
        o.mark_work_clean();
        b.mark_work_clean();
        r.out_left = 0x4000;
        o.out_left = 0x4000;
        b.out_left = 0x4000;
        r.out_right = 0x4000;
        o.out_right = 0x4000;
        b.out_right = 0x4000;

        let zeros = vec![(0i32, 0i32); 333];
        let mut out_b = vec![(0i32, 0i32); zeros.len()];
        for &(l, rr) in &zeros {
            assert_eq!(r.process(&mut r_ram, l, rr), o.process(&mut o_ram, l, rr));
        }
        b.process_block(&mut b_ram, &zeros, &mut out_b);
        assert_pair_eq("clean silent process", &r, &o, &r_ram, &o_ram);
        assert_pair_eq("clean silent block", &r, &b, &r_ram, &b_ram);
        assert!(o.work_clean && b.work_clean);

        let active = seeded_inputs(129, 0x9988_7766);
        let mut out_a = vec![(0i32, 0i32); active.len()];
        for &(l, rr) in &active {
            assert_eq!(r.process(&mut r_ram, l, rr), o.process(&mut o_ram, l, rr));
        }
        b.process_block(&mut b_ram, &active, &mut out_a);
        assert_pair_eq("wake process", &r, &o, &r_ram, &o_ram);
        assert_pair_eq("wake block", &r, &b, &r_ram, &b_ram);
        assert!(!o.work_clean && !b.work_clean);

        r.enabled = false;
        o.enabled = false;
        b.enabled = false;
        r.out_left = 0;
        o.out_left = 0;
        b.out_left = 0;
        r.out_right = 0;
        o.out_right = 0;
        b.out_right = 0;
        let mut single = [(0i32, 0i32); 1];
        assert_eq!(r.process(&mut r_ram, 1234, -5678), o.process(&mut o_ram, 1234, -5678));
        b.process_block(&mut b_ram, &[(1234, -5678)], &mut single);
        assert_eq!(r.out, single[0]);
        assert_pair_eq("single disabled skip", &r, &o, &r_ram, &o_ram);
        assert_pair_eq("single disabled skip block", &r, &b, &r_ram, &b_ram);

        let mut w = Reverb::new(0x70000);
        w.mark_work_clean();
        w.notify_ram_write(0x1000, 0x60000);
        assert!(w.work_clean);
        w.notify_ram_write(0x6FFF0, 0x20);
        assert!(!w.work_clean);
        w.mark_work_clean();
        w.notify_ram_write(0x7FFFC, 8);
        assert!(!w.work_clean);
        w.mark_work_clean();
        w.set_base(0x78000);
        assert!(w.work_clean);
        w.set_base(0x70000);
        assert!(!w.work_clean);
    }
}
