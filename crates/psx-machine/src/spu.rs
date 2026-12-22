// SPDX-License-Identifier: MIT
//! The SPU as the code sees it: its registers, 512 KiB of sound RAM filled by the transfer port and
//! DMA channel 4, a log of key-on events, and voice/envelope progression through `psx-audio`
//! (psx-spx "SPU Voice Registers", "SPU Control and Status Register", "SPU Memory Access").

use psx_audio::spu::{VOICE_COUNT, VoiceSetup};

/// Bytes of sound RAM.
pub const SPU_RAM_SIZE: usize = psx_audio::spu::RAM_SIZE;

/// CPU cycles per 44.1 kHz SPU sample (`33_868_800 / 44_100`, psx-spx "SPU").
const CYCLES_PER_SAMPLE: u64 = 768;

const VOICE_REG_END: usize = VOICE_COUNT * 8;
const MVOLL: usize = 0x180 / 2;
const MVOLR: usize = 0x182 / 2;
const RVBVOLL: usize = 0x184 / 2;
const RVBVOLR: usize = 0x186 / 2;
const KON_LOW: usize = 0x188 / 2;
const KON_HIGH: usize = 0x18A / 2;
const KOFF_LOW: usize = 0x18C / 2;
const KOFF_HIGH: usize = 0x18E / 2;
const EON_LOW: usize = 0x198 / 2;
const EON_HIGH: usize = 0x19A / 2;
const ENDX_LOW: usize = 0x19C / 2;
const ENDX_HIGH: usize = 0x19E / 2;
const MBASE: usize = 0x1A2 / 2;
const TRANSFER_ADDRESS: usize = 0x1A6 / 2;
const TRANSFER_FIFO: usize = 0x1A8 / 2;
const CONTROL: usize = 0x1AA / 2;
const CDVOL_L: usize = 0x1B0 / 2;
const CDVOL_R: usize = 0x1B2 / 2;
const STATUS: usize = 0x1AE / 2;
const REVERB_START: usize = 0x1C0 / 2;
const REVERB_END: usize = 0x1FE / 2;

/// A voice keyed on, with its registers at that moment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KeyOn {
    /// Vertical blanks counted before the key-on.
    pub frame: u64,
    /// The voice, 0 to 23.
    pub voice: u8,
    /// Sample start, bytes in sound RAM.
    pub start: u32,
    /// Loop address, bytes in sound RAM.
    pub repeat: u32,
    /// `VxPitch` (0x1000 is 44.1 kHz).
    pub pitch: u16,
    /// `ADSR1`.
    pub adsr1: u16,
    /// `ADSR2`.
    pub adsr2: u16,
    /// Left volume register.
    pub volume_left: u16,
    /// Right volume register.
    pub volume_right: u16,
}

/// A block written to sound RAM.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Upload {
    /// Vertical blanks counted before the transfer.
    pub frame: u64,
    /// First byte written.
    pub address: u32,
    /// Bytes written.
    pub bytes: u32,
}

/// A halfword written to an SPU register.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RegisterWrite {
    /// Vertical blanks counted before the write.
    pub frame: u64,
    /// Byte offset from 0x1F801C00.
    pub offset: u16,
    /// The halfword written.
    pub value: u16,
}

/// The SPU state.
pub struct Spu {
    regs: Vec<u16>,
    engine: psx_audio::spu::Spu,
    transfer: u32,
    last_sync: u64,
    cycle_fraction: u64,
    audio_render: bool,
    xa: Option<Box<crate::xa::Xa>>,
    xa_volume: [u8; 4],
    capture_frames: usize,
    pending_pcm: Vec<i16>,
    last_vblank_pcm: Vec<i16>,
    key_ons: Vec<KeyOn>,
    uploads: Vec<Upload>,
    writes: Option<Vec<RegisterWrite>>,
    /// The frame number stamped on new log entries.
    pub frame: u64,
}

impl Default for Spu {
    fn default() -> Self {
        Self::new()
    }
}

impl Spu {
    /// An SPU with cleared registers and sound RAM.
    #[must_use]
    pub fn new() -> Self {
        Self {
            regs: vec![0; 0x200],
            engine: psx_audio::spu::Spu::new(),
            transfer: 0,
            last_sync: 0,
            cycle_fraction: 0,
            audio_render: false,
            xa: None,
            xa_volume: [128, 0, 128, 0],
            capture_frames: 0,
            pending_pcm: Vec::new(),
            last_vblank_pcm: Vec::new(),
            key_ons: Vec::new(),
            uploads: Vec::new(),
            writes: None,
            frame: 0,
        }
    }

    /// Sound RAM.
    #[must_use]
    pub fn ram(&self) -> &[u8] {
        self.engine.ram()
    }

    /// Key-on events since the last [`Spu::take_key_ons`].
    #[must_use]
    pub fn key_ons(&self) -> &[KeyOn] {
        &self.key_ons
    }

    /// Returns the key-on log and starts a new one.
    pub fn take_key_ons(&mut self) -> Vec<KeyOn> {
        std::mem::take(&mut self.key_ons)
    }

    /// Writes to sound RAM, in order.
    #[must_use]
    pub fn uploads(&self) -> &[Upload] {
        &self.uploads
    }

    /// Starts recording every register write; the sound RAM port is not a register.
    pub fn log_writes(&mut self) {
        self.writes.get_or_insert_with(Vec::new);
    }

    /// The register writes recorded since [`Spu::log_writes`].
    #[must_use]
    pub fn writes(&self) -> &[RegisterWrite] {
        self.writes.as_deref().unwrap_or_default()
    }

    /// Turns stereo PCM mixing and reverb rendering on or off; voice envelopes advance either way.
    pub fn set_audio_render(&mut self, enabled: bool) {
        self.audio_render = enabled;
        self.engine.set_reverb_enabled(enabled && self.regs[CONTROL] & 0x80 != 0);
        if !enabled {
            self.xa = None;
            self.pending_pcm.clear();
            self.last_vblank_pcm.clear();
        }
    }

    /// Whether stereo PCM mixing is enabled.
    #[must_use]
    pub fn audio_render(&self) -> bool {
        self.audio_render
    }

    /// Interleaved stereo 44.1 kHz samples mixed during the last vertical blank.
    #[must_use]
    pub fn last_vblank_pcm(&self) -> &[i16] {
        &self.last_vblank_pcm
    }

    pub(crate) fn set_xa_output(&mut self, playing: bool, volume: [u8; 4]) {
        self.xa_volume = volume;
        if !playing {
            self.xa = None;
        }
    }

    pub(crate) fn push_xa(&mut self, sector: &[u8]) {
        self.xa.get_or_insert_with(Box::default).push(sector);
    }

    fn mix_xa(&mut self, start: usize) {
        let volume = [self.regs[CDVOL_L] as i16, self.regs[CDVOL_R] as i16];
        let enabled = self.regs[CONTROL] & 1 != 0;
        let reverb = self.regs[CONTROL] & 4 != 0;
        for frame in self.pending_pcm[start..].as_chunks_mut::<2>().0 {
            let input = self.xa.as_mut().map_or([0; 2], |xa| xa.sample(self.xa_volume));
            // The CD capture rings hold 512 stereo frames before SPU gain.
            let offset = self.capture_frames % 512 * 2;
            let ram = self.engine.ram_mut();
            ram[offset..offset + 2].copy_from_slice(&input[0].to_le_bytes());
            ram[1024 + offset..1026 + offset].copy_from_slice(&input[1].to_le_bytes());
            self.capture_frames = self.capture_frames.wrapping_add(1);
            let mut cd = [0; 2];
            if enabled {
                for i in 0..2 {
                    cd[i] = ((i32::from(input[i]) * i32::from(volume[i])) >> 15).clamp(-32768, 32767) as i16;
                }
            }
            let (left, right) = self.engine.render_cd_frame(cd, reverb);
            *frame = [left, right];
        }
    }

    /// Advances the SPU by `samples` 44.1 kHz ticks and updates `ENVX` and `ENDX`.
    pub fn step_samples(&mut self, samples: usize) {
        if samples == 0 {
            return;
        }
        if self.audio_render {
            let start = self.pending_pcm.len();
            self.pending_pcm.resize(start + samples * 2, 0);
            self.mix_xa(start);
        } else {
            self.engine.step_envelopes(samples);
        }
        self.refresh_voice_status();
    }

    /// Catches the SPU up to CPU cycle `now`.
    pub fn sync(&mut self, now: u64) {
        let delta = now.saturating_sub(self.last_sync);
        self.last_sync = now;
        if delta == 0 {
            return;
        }
        let total = self.cycle_fraction + delta;
        let samples = (total / CYCLES_PER_SAMPLE) as usize;
        self.cycle_fraction = total % CYCLES_PER_SAMPLE;
        self.step_samples(samples);
    }

    /// Snapshots the samples rendered during the finished vertical blank.
    pub(crate) fn vblank(&mut self) {
        if self.audio_render {
            std::mem::swap(&mut self.last_vblank_pcm, &mut self.pending_pcm);
            self.pending_pcm.clear();
        }
    }

    /// The halfword register at `offset` from 0x1F801C00.
    #[must_use]
    pub fn read(&self, offset: u32) -> u16 {
        let index = (offset as usize / 2) & 0x1FF;
        match index {
            STATUS => self.regs[CONTROL] & 0x3F,
            TRANSFER_FIFO => 0,
            ENDX_LOW => self.endx_mask(0, 16),
            ENDX_HIGH => self.endx_mask(16, 8),
            index if index < VOICE_REG_END && index % 8 == 6 => self.engine.envelope_level(index / 8),
            _ => self.regs[index],
        }
    }

    /// Writes the halfword register at `offset` from 0x1F801C00.
    pub fn write(&mut self, offset: u32, value: u16) {
        let index = (offset as usize / 2) & 0x1FF;
        if index != TRANSFER_FIFO
            && let Some(writes) = &mut self.writes
        {
            writes.push(RegisterWrite { frame: self.frame, offset: (index * 2) as u16, value });
        }
        match index {
            index if index < VOICE_REG_END => {
                self.regs[index] = value;
                let voice = index / 8;
                match index % 8 {
                    0 | 1 => self.engine.set_voice_volume(voice, self.regs[voice * 8], self.regs[voice * 8 + 1]),
                    2 => self.engine.set_voice_pitch(voice, value),
                    4 | 5 => self.engine.set_voice_adsr(voice, self.regs[voice * 8 + 4], self.regs[voice * 8 + 5]),
                    6 => self.engine.set_envelope_level(voice, value),
                    7 => self.engine.set_voice_repeat(voice, u32::from(value) * 8),
                    _ => {}
                }
            }
            MVOLL | MVOLR => {
                self.regs[index] = value;
                self.engine.set_main_volume(self.regs[MVOLL], self.regs[MVOLR]);
            }
            RVBVOLL | RVBVOLR => {
                self.regs[index] = value;
                self.engine.set_reverb_volume(self.regs[RVBVOLL], self.regs[RVBVOLR]);
            }
            KON_LOW | KON_HIGH => {
                let first = if index == KON_LOW { 0 } else { 16 };
                for bit in 0..16 {
                    let voice = first + bit;
                    if value & (1 << bit) != 0 && voice < VOICE_COUNT {
                        self.key_on(voice);
                    }
                }
                let endx = if index == KON_LOW { ENDX_LOW } else { ENDX_HIGH };
                self.regs[endx] &= !value;
                self.regs[index] = value;
            }
            KOFF_LOW | KOFF_HIGH => {
                let first = if index == KOFF_LOW { 0 } else { 16 };
                for bit in 0..16 {
                    let voice = first + bit;
                    if value & (1 << bit) != 0 && voice < VOICE_COUNT {
                        self.engine.key_off(voice);
                    }
                }
                self.regs[index] = value;
            }
            EON_LOW | EON_HIGH => {
                self.regs[index] = value;
                let first = if index == EON_LOW { 0 } else { 16 };
                for bit in 0..16 {
                    let voice = first + bit;
                    if voice < VOICE_COUNT {
                        self.engine.set_voice_reverb(voice, value & (1 << bit) != 0);
                    }
                }
            }
            ENDX_LOW | ENDX_HIGH | STATUS => {}
            MBASE => {
                self.regs[index] = value;
                self.engine.set_reverb_base(u32::from(value) * 8);
            }
            TRANSFER_ADDRESS => {
                self.regs[index] = value;
                self.transfer = u32::from(value) * 8;
            }
            TRANSFER_FIFO => self.write_ram(&value.to_le_bytes()),
            CONTROL => {
                self.regs[index] = value;
                self.engine.set_reverb_enabled(self.audio_render && value & 0x80 != 0);
            }
            REVERB_START..=REVERB_END => {
                self.regs[index] = value;
                self.engine.set_reverb_register(index - REVERB_START, value);
            }
            _ => self.regs[index] = value,
        }
    }

    fn eon_bit(&self, voice: usize) -> bool {
        if voice < 16 { self.regs[EON_LOW] & (1 << voice) != 0 } else { self.regs[EON_HIGH] & (1 << (voice - 16)) != 0 }
    }

    fn endx_mask(&self, first: usize, count: usize) -> u16 {
        let mut mask = 0u16;
        for bit in 0..count {
            if self.engine.voice_end_reached(first + bit) {
                mask |= 1 << bit;
            }
        }
        mask
    }

    fn refresh_voice_status(&mut self) {
        for voice in 0..VOICE_COUNT {
            self.regs[voice * 8 + 6] = self.engine.envelope_level(voice);
        }
        self.regs[ENDX_LOW] = self.endx_mask(0, 16);
        self.regs[ENDX_HIGH] = self.endx_mask(16, 8);
    }

    fn key_on(&mut self, voice: usize) {
        let reg = |offset: usize| self.regs[voice * 8 + offset];
        let start = u32::from(reg(3)) * 8;
        let repeat = u32::from(reg(7)) * 8;
        let pitch = reg(2);
        let adsr1 = reg(4);
        let adsr2 = reg(5);
        let volume_left = reg(0);
        let volume_right = reg(1);
        let reverb_send = self.eon_bit(voice);
        self.key_ons.push(KeyOn { frame: self.frame, voice: voice as u8, start, repeat, pitch, adsr1, adsr2, volume_left, volume_right });
        self.engine.key_on(voice, &VoiceSetup { start, repeat, pitch, adsr1, adsr2, volume_left, volume_right, reverb_send });
        self.regs[voice * 8 + 6] = 0;
    }

    /// Bytes from the transfer port or DMA, written at the transfer address.
    pub(crate) fn write_ram(&mut self, bytes: &[u8]) {
        let address = self.transfer;
        let ram = self.engine.ram_mut();
        for &byte in bytes {
            ram[self.transfer as usize & (SPU_RAM_SIZE - 1)] = byte;
            self.transfer = (self.transfer + 1) & (SPU_RAM_SIZE as u32 - 1);
        }
        match self.uploads.last_mut() {
            Some(last) if last.address + last.bytes == address && last.frame == self.frame => {
                last.bytes += bytes.len() as u32;
            }
            _ => self.uploads.push(Upload { frame: self.frame, address, bytes: bytes.len() as u32 }),
        }
    }

    /// A word DMA channel 4 reads from sound RAM.
    pub(crate) fn read_word(&mut self) -> u32 {
        let ram = self.engine.ram();
        let mut word = [0; 4];
        for byte in &mut word {
            *byte = ram[self.transfer as usize & (SPU_RAM_SIZE - 1)];
            self.transfer = (self.transfer + 1) & (SPU_RAM_SIZE as u32 - 1);
        }
        u32::from_le_bytes(word)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_write_log_records_registers_but_not_the_sound_ram_port() {
        let mut spu = Spu::new();
        spu.write(0x180, 0x3FFF);
        spu.log_writes();
        spu.frame = 7;
        spu.write(0x180, 0x1234);
        spu.write(0x1A8, 0xFFFF);
        assert_eq!(spu.writes(), [RegisterWrite { frame: 7, offset: 0x180, value: 0x1234 }]);
    }

    #[test]
    fn envx_advances_through_attack_decay_sustain_and_release() {
        let mut spu = Spu::new();
        // Voice 0: fast linear attack (shift 6, step 7), medium decay (shift 5) to sustain level
        // 0x4000 (nibble 7), flat sustain (shift 31, decrease), fast linear release (shift 6).
        let adsr1 = (6 << 10) | (5 << 4) | 7;
        let adsr2 = (1 << 14) | (31 << 8) | 6;
        spu.write(0x00, 0x3FFF);
        spu.write(0x02, 0x3FFF);
        spu.write(0x04, 0x1000);
        spu.write(0x06, 0x0200); // start = 0x1000 (zeroed RAM: looping silent blocks)
        spu.write(0x08, adsr1);
        spu.write(0x0A, adsr2);
        spu.write(0x188, 1); // KON voice 0
        assert_eq!(spu.read(0x0C), 0, "ENVX starts at zero on key-on");

        // Attack: rises steadily toward 0x7FFF.
        spu.step_samples(10);
        let rising = spu.read(0x0C);
        assert!(rising > 0 && rising < 0x7FFF, "ENVX rises during attack: {rising:#x}");

        spu.step_samples(200);
        let decayed = spu.read(0x0C);
        assert!(decayed > 0x3800 && decayed <= 0x4800, "ENVX decays to sustain level near 0x4000: {decayed:#x}");

        // Sustain holds level while keyed on.
        spu.step_samples(500);
        let sustained = spu.read(0x0C);
        assert_eq!(sustained, decayed, "ENVX holds during sustain");

        // Key-off releases down to zero.
        spu.write(0x18C, 1); // KOFF voice 0
        spu.step_samples(20);
        let releasing = spu.read(0x0C);
        assert!(releasing > 0 && releasing < sustained, "ENVX falls during release: {releasing:#x}");

        spu.step_samples(500);
        assert_eq!(spu.read(0x0C), 0, "ENVX reaches zero after release");
    }

    #[test]
    fn non_looping_end_block_sets_endx_and_zeros_envx() {
        let mut spu = Spu::new();
        // One 16-byte silent ADPCM block at 0x1000 with FLAG_END (bit 0) and no FLAG_REPEAT.
        spu.write(0x1A6, 0x0200);
        spu.write(0x1A8, 0x0100); // byte 0 = 0x00, byte 1 = FLAG_END (0x01)
        for _ in 0..7 {
            spu.write(0x1A8, 0x0000);
        }
        spu.write(0x04, 0x1000); // 1 sample per tick
        spu.write(0x06, 0x0200); // start = 0x1000
        spu.write(0x08, 0x00FF); // instant attack, full sustain
        spu.write(0x0A, 0x5F00); // flat sustain
        spu.write(0x188, 1);
        spu.step_samples(10);
        assert!(spu.read(0x0C) > 0, "voice is sounding before end block finishes");
        assert_eq!(spu.read(0x19C) & 1, 0, "ENDX clear before end block finishes");

        spu.step_samples(30);
        assert_eq!(spu.read(0x0C), 0, "end+mute forces ENVX to zero");
        assert_eq!(spu.read(0x19C) & 1, 1, "ENDX bit 0 set on end block");
    }

    #[test]
    fn audio_render_captures_vblank_pcm_without_changing_envx() {
        let setup = |render: bool| {
            let mut spu = Spu::new();
            spu.set_audio_render(render);
            // Non-zero looping ADPCM block at 0x1000 (FLAG_END | FLAG_REPEAT | FLAG_LOOP_START = 7).
            spu.write(0x1A6, 0x0200);
            spu.write(0x1A8, 0x0700);
            for _ in 0..7 {
                spu.write(0x1A8, 0x3333);
            }
            spu.write(0x180, 0x3FFF); // MVOLL
            spu.write(0x182, 0x3FFF); // MVOLR
            spu.write(0x00, 0x3FFF);
            spu.write(0x02, 0x3FFF);
            spu.write(0x04, 0x1000);
            spu.write(0x06, 0x0200);
            spu.write(0x08, 0x00FF);
            spu.write(0x0A, 0x5F00);
            spu.write(0x188, 1);
            spu.step_samples(735);
            spu.vblank();
            (spu.read(0x0C), spu.last_vblank_pcm().to_vec())
        };
        let (envx_off, pcm_off) = setup(false);
        let (envx_on, pcm_on) = setup(true);
        assert_eq!(envx_off, envx_on, "ENVX is identical with or without PCM rendering");
        assert!(pcm_off.is_empty());
        assert_eq!(pcm_on.len(), 735 * 2);
        assert!(pcm_on.iter().any(|&s| s != 0), "rendered PCM contains audio");
    }
}
