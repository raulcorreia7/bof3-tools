// SPDX-License-Identifier: MIT
//! The SPU voice engine: 24 ADPCM voices, ADSR, 4-point Gaussian
//! interpolation, reverb and the main mixer, rendered at 44.1 kHz.
//!
//! Everything here follows the public hardware description in psx-spx
//! (third_party/references/psx-spx.txt, chapter "Sound Processing Unit (SPU)"). Not modelled:
//! noise generator, pitch modulation, volume sweep and capture buffers. The machine supplies
//! decoded CD audio and handles its capture buffers.

mod envelope;
mod gauss;
mod pitch_table;
mod reverb;
mod tables;

use alloc::boxed::Box;
use alloc::vec;

use envelope::{Envelope, Phase};
use gauss::GAUSS;
pub use pitch_table::PITCH_TABLE;
use psx_formats::adpcm;
use psx_formats::adpcm::{BLOCK_BYTES, BLOCK_SAMPLES, State};
use reverb::Reverb;
pub use reverb::ReverbModel;
pub use tables::{PRESET_ROOM, REVERB_PRESETS, ReverbPreset};

/// How long each ADSR phase of a voice takes, in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EnvelopeTiming {
    /// From key-on to full scale.
    pub attack: f64,
    /// From full scale to the sustain level.
    pub decay: f64,
    /// The sustain level, `(N + 1) * 0x800`.
    pub sustain_level: i32,
    /// From the sustain level to silence after key-off.
    pub release: f64,
}

/// Time each ADSR phase of the voice with these `ADSR1`/`ADSR2` registers.
///
/// `None` when a phase never ends. The SoundFont export needs this; the renderer itself
/// steps the envelope per sample.
#[must_use]
pub fn envelope_timing(adsr1: u16, adsr2: u16) -> Option<EnvelopeTiming> {
    let timing = envelope::timing_of(adsr1, adsr2)?;
    let seconds = |samples: u64| samples as f64 / f64::from(SAMPLE_RATE);
    Some(EnvelopeTiming { attack: seconds(timing.attack), decay: seconds(timing.decay), sustain_level: timing.sustain_level, release: seconds(timing.release) })
}

/// Size of SPU RAM in bytes (512 KiB).
pub const RAM_SIZE: usize = 512 * 1024;

/// Number of hardware voices.
pub const VOICE_COUNT: usize = 24;

/// Output sample rate in Hz.
pub const SAMPLE_RATE: u32 = 44_100;

/// `VxPitch` value that plays a sample at its recorded rate (psx-spx: "1000h = 44100Hz").
pub const PITCH_ONE: u32 = 0x1000;

/// Largest effective `VxPitch` (psx-spx: values above 4000h act as 4000h).
pub const PITCH_MAX: u32 = 0x4000;

/// Address registers hold byte addresses divided by this.
pub const ADDRESS_UNIT: u32 = 8;

/// Default start of the reverb work area: the top 64 KiB of SPU RAM.
pub const REVERB_AREA_START: u32 = 0x70000;

/// Pitch counter bits below the sample index.
const COUNTER_SAMPLE_SHIFT: u32 = 12;
/// Bits of the counter used as the Gaussian index sit at 4..=11.
const GAUSS_INDEX_SHIFT: u32 = 4;
const GAUSS_INDEX_MASK: u32 = 0xFF;
/// Fixed-point fraction bits of volumes, envelope and Gaussian weights.
const FRACTION_BITS: u32 = 15;
/// A fixed-mode volume register holds half the volume (psx-spx: "Voice volume/2").
const VOLUME_DOUBLE: u32 = 1;
/// Fixed volume mode keeps 15 bits; bit 15 selects sweep mode (not modelled).
const VOLUME_BITS_MASK: u16 = 0x7FFF;
const VOLUME_SIGN_BIT: u16 = 0x4000;

/// Everything a key-on needs, in the hardware's own register terms.
#[derive(Debug, Clone, Copy, Default)]
pub struct VoiceSetup {
    /// Sample start, bytes in SPU RAM.
    pub start: u32,
    /// Loop target, bytes in SPU RAM.
    pub repeat: u32,
    /// `VxPitch` register.
    pub pitch: u16,
    /// `ADSR1` register (low half of the envelope word).
    pub adsr1: u16,
    /// `ADSR2` register.
    pub adsr2: u16,
    /// Left volume register (fixed mode, 15 bits).
    pub volume_left: u16,
    /// Right volume register.
    pub volume_right: u16,
    /// Also feed the reverb unit.
    pub reverb_send: bool,
}

#[derive(Debug, Clone)]
struct Voice {
    envelope: Envelope,
    pitch: u16,
    volume_left: u16,
    volume_right: u16,
    reverb_send: bool,
    address: u32,
    repeat: u32,
    counter: u32,
    pushed: usize,
    block: [i16; BLOCK_SAMPLES],
    flags: u8,
    adpcm: State,
    history: [i16; 4],
    ended: bool,
    end_reached: bool,
}

impl Voice {
    const fn idle() -> Self {
        Self {
            envelope: Envelope::off(),
            pitch: 0,
            volume_left: 0,
            volume_right: 0,
            reverb_send: false,
            address: 0,
            repeat: 0,
            counter: 0,
            pushed: 0,
            block: [0; BLOCK_SAMPLES],
            flags: 0,
            adpcm: State { prev1: 0, prev2: 0 },
            history: [0; 4],
            ended: false,
            end_reached: false,
        }
    }

    fn active(&self) -> bool {
        self.envelope.phase != Phase::Off
    }
}

/// Signed value of a fixed-mode volume register, on the 16-bit scale.
fn volume_value(register: u16) -> i32 {
    let mut value = i32::from(register & VOLUME_BITS_MASK);
    if register & VOLUME_SIGN_BIT != 0 {
        value -= 0x8000;
    }
    value << VOLUME_DOUBLE
}

/// The SPU: RAM, voices, reverb and the main volume.
pub struct Spu {
    ram: Box<[u8]>,
    voices: [Voice; VOICE_COUNT],
    main_left: u16,
    main_right: u16,
    reverb: Reverb,
}

impl Default for Spu {
    fn default() -> Self {
        Self::new()
    }
}

impl core::fmt::Debug for Spu {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Spu").field("active_voices", &self.active_voices()).finish_non_exhaustive()
    }
}

impl Spu {
    /// A silent SPU with zeroed RAM.
    #[must_use]
    pub fn new() -> Self {
        Self::with_reverb_model(ReverbModel::Hardware)
    }

    /// A silent SPU whose reverb unit uses the given delay-line timing.
    #[must_use]
    pub fn with_reverb_model(model: ReverbModel) -> Self {
        let mut reverb = Reverb::new(REVERB_AREA_START);
        reverb.set_model(model);
        reverb.mark_work_clean();
        Self { ram: vec![0u8; RAM_SIZE].into_boxed_slice(), voices: core::array::from_fn(|_| Voice::idle()), main_left: 0, main_right: 0, reverb }
    }

    /// Copy `data` into SPU RAM at byte `address` (wraps at the end of RAM).
    pub fn upload(&mut self, address: u32, data: &[u8]) {
        self.reverb.notify_ram_write(address, data.len());
        let mut at = address as usize % RAM_SIZE;
        for &byte in data {
            self.ram[at] = byte;
            at = (at + 1) % RAM_SIZE;
        }
    }

    /// Sound RAM (512 KiB).
    #[must_use]
    pub fn ram(&self) -> &[u8] {
        &self.ram
    }

    /// Sound RAM (512 KiB), writable.
    pub fn ram_mut(&mut self) -> &mut [u8] {
        self.reverb.mark_ram_dirty();
        &mut self.ram
    }

    /// Set the main volume registers (fixed mode).
    pub fn set_main_volume(&mut self, left: u16, right: u16) {
        self.main_left = left;
        self.main_right = right;
    }

    /// Set the reverb output volume registers.
    pub fn set_reverb_volume(&mut self, left: u16, right: u16) {
        self.reverb.out_left = left as i16;
        self.reverb.out_right = right as i16;
    }

    /// Move the reverb work area start in bytes and reset its buffer cursor.
    pub fn set_reverb_base(&mut self, base: u32) {
        self.reverb.set_base(base);
    }

    /// Enable or disable reverb writes into sound RAM (`SPUCNT` bit 7).
    pub fn set_reverb_enabled(&mut self, enabled: bool) {
        self.reverb.enabled = enabled;
    }

    /// Write one reverb register (`0..32`, matching `0x1F801DC0..=0x1F801DFE`).
    pub fn set_reverb_register(&mut self, index: usize, value: u16) {
        self.reverb.set_register(index, value);
    }

    /// Load reverb `preset`, place the work area at `base` bytes, set the output
    /// volume registers and enable buffer writes.
    pub fn configure_reverb(&mut self, preset: &ReverbPreset, base: u32, left: u16, right: u16) {
        self.reverb.load_preset(preset);
        self.reverb.set_base(base);
        self.reverb.out_left = left as i16;
        self.reverb.out_right = right as i16;
        self.reverb.enabled = true;
    }

    /// Start a voice from the beginning of its sample.
    ///
    /// # Panics
    ///
    /// Panics when `voice` is at least [`VOICE_COUNT`].
    pub fn key_on(&mut self, voice: usize, setup: &VoiceSetup) {
        let mut v = Voice::idle();
        v.envelope = Envelope::start(setup.adsr1, setup.adsr2);
        v.pitch = setup.pitch;
        v.volume_left = setup.volume_left;
        v.volume_right = setup.volume_right;
        v.reverb_send = setup.reverb_send;
        v.address = setup.start % RAM_SIZE as u32;
        v.repeat = setup.repeat % RAM_SIZE as u32;
        self.voices[voice] = v;
        self.decode_block(voice);
    }

    /// Begin the release phase of a voice.
    ///
    /// # Panics
    ///
    /// Panics when `voice` is at least [`VOICE_COUNT`].
    pub fn key_off(&mut self, voice: usize) {
        self.voices[voice].envelope.release();
    }

    /// Change a playing voice's volume registers.
    ///
    /// # Panics
    ///
    /// Panics when `voice` is at least [`VOICE_COUNT`].
    pub fn set_voice_volume(&mut self, voice: usize, left: u16, right: u16) {
        self.voices[voice].volume_left = left;
        self.voices[voice].volume_right = right;
    }

    /// Change a playing voice's pitch register.
    ///
    /// # Panics
    ///
    /// Panics when `voice` is at least [`VOICE_COUNT`].
    pub fn set_voice_pitch(&mut self, voice: usize, pitch: u16) {
        self.voices[voice].pitch = pitch;
    }

    /// Change a voice's ADSR registers without restarting its phase.
    ///
    /// # Panics
    ///
    /// Panics when `voice` is at least [`VOICE_COUNT`].
    pub fn set_voice_adsr(&mut self, voice: usize, adsr1: u16, adsr2: u16) {
        self.voices[voice].envelope.set_adsr(adsr1, adsr2);
    }

    /// Change a voice's loop target, in bytes of sound RAM.
    ///
    /// # Panics
    ///
    /// Panics when `voice` is at least [`VOICE_COUNT`].
    pub fn set_voice_repeat(&mut self, voice: usize, repeat: u32) {
        self.voices[voice].repeat = repeat % RAM_SIZE as u32;
    }

    /// Set whether a voice feeds the reverb unit.
    ///
    /// # Panics
    ///
    /// Panics when `voice` is at least [`VOICE_COUNT`].
    pub fn set_voice_reverb(&mut self, voice: usize, send: bool) {
        self.voices[voice].reverb_send = send;
    }

    /// Write a voice's current envelope level (`VxENVX`).
    ///
    /// # Panics
    ///
    /// Panics when `voice` is at least [`VOICE_COUNT`].
    pub fn set_envelope_level(&mut self, voice: usize, level: u16) {
        self.voices[voice].envelope.set_level(level);
    }

    /// Whether the voice reached an ADPCM end block since its last key-on (`ENDX`).
    ///
    /// # Panics
    ///
    /// Panics when `voice` is at least [`VOICE_COUNT`].
    #[must_use]
    pub fn voice_end_reached(&self, voice: usize) -> bool {
        self.voices[voice].end_reached
    }

    /// Whether the voice is still sounding (not finished, not released to zero).
    ///
    /// # Panics
    ///
    /// Panics when `voice` is at least [`VOICE_COUNT`].
    #[must_use]
    pub fn voice_active(&self, voice: usize) -> bool {
        self.voices[voice].active()
    }

    /// Current envelope level of a voice, `0..=0x7FFF`.
    ///
    /// # Panics
    ///
    /// Panics when `voice` is at least [`VOICE_COUNT`].
    #[must_use]
    pub fn envelope_level(&self, voice: usize) -> u16 {
        self.voices[voice].envelope.level as u16
    }

    /// Number of voices still sounding.
    #[must_use]
    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.active()).count()
    }

    fn decode_block(&mut self, index: usize) {
        let v = &mut self.voices[index];
        let at = v.address as usize;
        let mut block = [0u8; BLOCK_BYTES];
        for (i, byte) in block.iter_mut().enumerate() {
            *byte = self.ram[(at + i) % RAM_SIZE];
        }
        adpcm::decode_block(&block, &mut v.block, &mut v.adpcm);
        v.flags = block[1];
        if v.flags & adpcm::FLAG_LOOP_START != 0 {
            v.repeat = v.address;
        }
        v.pushed = 0;
    }

    /// Leave the finished block: apply its end/repeat flags, decode the next.
    fn next_block(&mut self, index: usize) {
        let v = &mut self.voices[index];
        if v.flags & adpcm::FLAG_END != 0 {
            v.end_reached = true;
            if v.flags & adpcm::FLAG_REPEAT != 0 {
                v.address = v.repeat;
            } else {
                // End + mute: release and force the level to zero.
                v.envelope = Envelope::off();
                v.ended = true;
                return;
            }
        } else {
            v.address = (v.address + BLOCK_BYTES as u32) % RAM_SIZE as u32;
        }
        self.decode_block(index);
    }

    /// Bring the voice's sample history up to the current pitch counter.
    fn advance_history(&mut self, index: usize) {
        loop {
            let v = &self.voices[index];
            let sample_index = (v.counter >> COUNTER_SAMPLE_SHIFT) as usize;
            if v.pushed > sample_index {
                return;
            }
            if v.pushed >= BLOCK_SAMPLES {
                self.voices[index].counter -= (BLOCK_SAMPLES as u32) << COUNTER_SAMPLE_SHIFT;
                self.next_block(index);
                if self.voices[index].ended {
                    return;
                }
                continue;
            }
            let v = &mut self.voices[index];
            v.history = [v.history[1], v.history[2], v.history[3], v.block[v.pushed]];
            v.pushed += 1;
        }
    }

    /// Advance active voices and envelopes by `samples` 44.1 kHz ticks without mixing PCM output.
    pub fn step_envelopes(&mut self, samples: usize) {
        if samples == 0 || self.active_voices() == 0 {
            return;
        }
        for _ in 0..samples {
            let mut any_active = false;
            for index in 0..VOICE_COUNT {
                if !self.voices[index].active() {
                    continue;
                }
                self.advance_history(index);
                let v = &mut self.voices[index];
                if v.ended {
                    continue;
                }
                v.envelope.tick();
                let step = u32::from(v.pitch).min(PITCH_MAX);
                v.counter += step;
                any_active |= v.active();
            }
            if !any_active {
                break;
            }
        }
    }

    fn mix_voices_frame(&mut self) -> (i32, i32, i32, i32) {
        let mut dry_left = 0i32;
        let mut dry_right = 0i32;
        let mut send_left = 0i32;
        let mut send_right = 0i32;
        for index in 0..VOICE_COUNT {
            if !self.voices[index].active() {
                continue;
            }
            self.advance_history(index);
            let v = &mut self.voices[index];
            if v.ended {
                continue;
            }
            let fraction = ((v.counter >> GAUSS_INDEX_SHIFT) & GAUSS_INDEX_MASK) as usize;
            let h = &v.history;
            let mut s = (i32::from(GAUSS[0xFF - fraction]) * i32::from(h[0])) >> FRACTION_BITS;
            s += (i32::from(GAUSS[0x1FF - fraction]) * i32::from(h[1])) >> FRACTION_BITS;
            s += (i32::from(GAUSS[0x100 + fraction]) * i32::from(h[2])) >> FRACTION_BITS;
            s += (i32::from(GAUSS[fraction]) * i32::from(h[3])) >> FRACTION_BITS;
            s = (s * v.envelope.level) >> FRACTION_BITS;
            let l = (s * volume_value(v.volume_left)) >> FRACTION_BITS;
            let r = (s * volume_value(v.volume_right)) >> FRACTION_BITS;
            dry_left += l;
            dry_right += r;
            if v.reverb_send {
                send_left += l;
                send_right += r;
            }
            v.envelope.tick();
            let step = u32::from(v.pitch).min(PITCH_MAX);
            v.counter += step;
        }
        (dry_left, dry_right, send_left, send_right)
    }

    /// Render interleaved stereo into `out`; a trailing odd sample is left untouched.
    pub fn render(&mut self, out: &mut [i16]) {
        const BLOCK_FRAMES: usize = 64;
        // Max bytes one voice can advance in a single 64-frame block at PITCH_MAX (4 samples/frame).
        const VOICE_LOOKAHEAD_BYTES: u32 = 256;
        let frames = out.as_chunks_mut::<2>().0;
        let base = self.reverb.base();
        let guard_start = base.saturating_sub(VOICE_LOOKAHEAD_BYTES);
        let mut dry = [(0i32, 0i32); BLOCK_FRAMES];
        let mut send = [(0i32, 0i32); BLOCK_FRAMES];
        let mut rev = [(0i32, 0i32); BLOCK_FRAMES];
        let main_left = i64::from(volume_value(self.main_left));
        let main_right = i64::from(volume_value(self.main_right));

        for chunk in frames.chunks_mut(BLOCK_FRAMES) {
            let n = chunk.len();
            if self.reverb.enabled && self.voices.iter().any(|v| v.active() && (v.address >= guard_start || v.repeat >= base)) {
                for frame in chunk {
                    let (left, right) = self.render_cd_frame([0; 2], false);
                    frame[0] = left;
                    frame[1] = right;
                }
                continue;
            }
            if self.active_voices() == 0 {
                dry[..n].fill((0, 0));
                send[..n].fill((0, 0));
            } else {
                for i in 0..n {
                    let (dl, dr, sl, sr) = self.mix_voices_frame();
                    dry[i] = (dl, dr);
                    send[i] = (sl, sr);
                }
            }
            self.reverb.process_block(&mut self.ram, &send[..n], &mut rev[..n]);
            for i in 0..n {
                let left = (i64::from(dry[i].0 + rev[i].0) * main_left) >> FRACTION_BITS;
                let right = (i64::from(dry[i].1 + rev[i].1) * main_right) >> FRACTION_BITS;
                chunk[i][0] = left.clamp(-0x8000, 0x7FFF) as i16;
                chunk[i][1] = right.clamp(-0x8000, 0x7FFF) as i16;
            }
        }
    }

    /// Render one 44.1 kHz frame with a stereo CD input after CD volume.
    /// The CD signal joins the voices before main gain and optional reverb.
    pub fn render_cd_frame(&mut self, cd: [i16; 2], reverb: bool) -> (i16, i16) {
        let [cd_left, cd_right] = cd.map(i32::from);
        let (vl, vr, sl, sr) = self.mix_voices_frame();
        let dry_left = cd_left + vl;
        let dry_right = cd_right + vr;
        let (send_left, send_right) = if reverb { (cd_left + sl, cd_right + sr) } else { (sl, sr) };
        let (rev_left, rev_right) = self.reverb.process(&mut self.ram, send_left, send_right);
        let left = (i64::from(dry_left + rev_left) * i64::from(volume_value(self.main_left))) >> FRACTION_BITS;
        let right = (i64::from(dry_right + rev_right) * i64::from(volume_value(self.main_right))) >> FRACTION_BITS;
        (left.clamp(-0x8000, 0x7FFF) as i16, right.clamp(-0x8000, 0x7FFF) as i16)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_spu(model: ReverbModel, base: u32, voice_start: u32) -> Spu {
        let mut spu = Spu::with_reverb_model(model);
        // Repeating ADPCM block with non-zero nibbles so voices emit signal and send to reverb.
        let adpcm = [0x01, 0x07, 0x71, 0x17, 0x52, 0x25, 0x43, 0x34, 0x76, 0x67, 0x12, 0x21, 0x34, 0x43, 0x56, 0x65];
        spu.upload(voice_start, &adpcm);
        spu.set_main_volume(0x3FFF, 0x3FFF);
        spu.configure_reverb(&REVERB_PRESETS[PRESET_ROOM], base, 0x4000, 0x3000);
        spu.key_on(0, &VoiceSetup { start: voice_start, repeat: voice_start, pitch: PITCH_ONE as u16, adsr1: 0x00FF, adsr2: 0x1FC0, volume_left: 0x3000, volume_right: 0x2000, reverb_send: true });
        spu
    }

    #[test]
    fn render_matches_render_cd_frame_bit_exact() {
        for model in [ReverbModel::Hardware, ReverbModel::Legacy] {
            for (base, start) in [(REVERB_AREA_START, 0x1000), (0x73210, 0x1000), (0x70000, 0x6FF80)] {
                let mut block = make_spu(model, base, start);
                let mut single = make_spu(model, base, start);
                let mut out_block = vec![0i16; 321];
                let mut out_single = vec![0i16; 321];
                block.render(&mut out_block);
                for frame in out_single.as_chunks_mut::<2>().0 {
                    let (l, r) = single.render_cd_frame([0; 2], false);
                    frame[0] = l;
                    frame[1] = r;
                }
                assert_eq!(out_block, out_single, "mismatch model={model:?} base={base:#x} start={start:#x}");
                assert_eq!(block.ram(), single.ram(), "RAM mismatch model={model:?} base={base:#x} start={start:#x}");
            }
        }
    }
}
