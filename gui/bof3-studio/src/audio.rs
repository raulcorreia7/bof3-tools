//! Plays rendered PCM on the default output device with lock-free real-time transport state.
//!
//! Decoding and band-limited sinc resampling (`rubato` FFT) stay strictly off the `cpal` callback
//! thread. Clip swaps travel over a lock-free channel while playback position, volume, pause, and
//! looping run purely on atomics so scrubbing or switching tracks never stalls the audio thread.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};

use bof3_assets::sound::Pcm;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};

/// The scale from a 16-bit sample to the -1.0..1.0 float range.
const SAMPLE_SCALE: f32 = 32_768.0;
/// The channel count a stream prefers: the library renders stereo.
const STEREO: u16 = 2;
/// Frames the resampler takes per FFT block; it rounds this up to suit the rate pair.
const RESAMPLE_CHUNK: usize = 1024;
/// Maximum linear output gain accepted by [`AudioTransport::set_volume`].
#[cfg(test)]
const MAX_VOLUME: f32 = 2.0;
/// Capacity of the retired-buffer recycle queue so deallocation stays off the callback thread.
const RECYCLE_QUEUE_CAP: usize = 8;

/// Interleaved PCM as float frames of `channels` at `rate`, or why it cannot be resampled.
pub fn convert(pcm: &Pcm, rate: u32, channels: usize) -> Result<Vec<f32>, String> {
    let source = pcm.channels.max(1) as usize;
    let mut stereo = Vec::with_capacity(pcm.samples.len() / source * 2);
    for frame in pcm.samples.chunks_exact(source) {
        let first = f32::from(frame[0]) / SAMPLE_SCALE;
        stereo.extend([first, frame.get(1).map_or(first, |&second| f32::from(second) / SAMPLE_SCALE)]);
    }
    let resampled = if pcm.sample_rate == rate || pcm.sample_rate == 0 || rate == 0 || stereo.is_empty() { stereo } else { resample(&stereo, pcm.sample_rate, rate)? };

    let mut out = Vec::with_capacity(resampled.len() / 2 * channels);
    for frame in resampled.as_chunks::<2>().0 {
        match channels {
            0 => {}
            1 => out.push((frame[0] + frame[1]) / 2.0),
            _ => {
                out.extend_from_slice(frame);
                out.extend(std::iter::repeat_n(0.0, channels - 2));
            }
        }
    }
    Ok(out)
}

/// Interleaved stereo at `from` Hz resampled to `to` Hz: the filter's delay trimmed, and as long as the clip.
fn resample(stereo: &[f32], from: u32, to: u32) -> Result<Vec<f32>, String> {
    let frames = stereo.len() / 2;
    let mut resampler = Fft::<f32>::new(from as usize, to as usize, RESAMPLE_CHUNK, 2, FixedSync::Input).map_err(|error| format!("resampling {from} Hz to {to} Hz: {error}"))?;
    let input = InterleavedSlice::new(stereo, 2, frames).map_err(|error| error.to_string())?;
    let output = resampler.process_all(&input, frames, None).map_err(|error| error.to_string())?;
    let mut out = output.take_data();
    out.truncate((frames as u64 * u64::from(to) / u64::from(from)) as usize * 2);
    Ok(out)
}

/// Lock-free atomic playback transport shared between the UI thread and audio callback.
pub struct AudioTransport {
    position: AtomicUsize,
    length: AtomicUsize,
    volume_bits: AtomicU32,
    paused: AtomicBool,
    looping: AtomicBool,
    generation: AtomicU64,
}

impl Default for AudioTransport {
    fn default() -> Self {
        Self {
            position: AtomicUsize::new(0),
            length: AtomicUsize::new(0),
            volume_bits: AtomicU32::new(1.0f32.to_bits()),
            paused: AtomicBool::new(false),
            looping: AtomicBool::new(false),
            generation: AtomicU64::new(0),
        }
    }
}

impl AudioTransport {
    pub fn position(&self) -> usize {
        self.position.load(Ordering::Relaxed)
    }

    pub fn length(&self) -> usize {
        self.length.load(Ordering::Relaxed)
    }

    #[cfg(test)]
    pub fn seek(&self, sample_index: usize) {
        let len = self.length.load(Ordering::Relaxed);
        self.position.store(sample_index.min(len), Ordering::Release);
    }

    #[cfg(test)]
    pub fn set_volume(&self, gain: f32) {
        let clamped = if gain.is_finite() { gain.clamp(0.0, MAX_VOLUME) } else { 1.0 };
        self.volume_bits.store(clamped.to_bits(), Ordering::Relaxed);
    }

    pub fn volume(&self) -> f32 {
        f32::from_bits(self.volume_bits.load(Ordering::Relaxed))
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Release);
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }

    #[cfg(test)]
    pub fn set_looping(&self, looping: bool) {
        self.looping.store(looping, Ordering::Release);
    }

    pub fn is_looping(&self) -> bool {
        self.looping.load(Ordering::Acquire)
    }

    #[cfg(test)]
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }
}

/// Callback-owned lock-free renderer draining newly prepared clips without locking or allocating.
struct CallbackRenderer {
    clip: Arc<Vec<f32>>,
    incoming: Receiver<Arc<Vec<f32>>>,
    recycle: SyncSender<Arc<Vec<f32>>>,
    transport: Arc<AudioTransport>,
}

impl CallbackRenderer {
    fn render(&mut self, out: &mut [f32]) {
        while let Ok(next) = self.incoming.try_recv() {
            let prev = std::mem::replace(&mut self.clip, next);
            let _ = self.recycle.try_send(prev);
            self.transport.length.store(self.clip.len(), Ordering::Release);
            self.transport.position.store(0, Ordering::Release);
            self.transport.generation.fetch_add(1, Ordering::Release);
        }
        if self.transport.paused.load(Ordering::Acquire) || self.clip.is_empty() {
            out.fill(0.0);
            return;
        }
        let gain = self.transport.volume();
        let looping = self.transport.looping.load(Ordering::Acquire);
        let len = self.clip.len();
        let mut at = self.transport.position.load(Ordering::Acquire).min(len);
        let mut written = 0usize;
        while written < out.len() {
            if at >= len {
                if looping {
                    at = 0;
                } else {
                    out[written..].fill(0.0);
                    break;
                }
            }
            let take = (len - at).min(out.len() - written);
            for (dst, &src) in out[written..written + take].iter_mut().zip(&self.clip[at..at + take]) {
                *dst = src * gain;
            }
            at += take;
            written += take;
        }
        self.transport.position.store(at, Ordering::Release);
    }
}

/// An open output stream and the lock-free channel feeding it prepared float clips.
struct Output {
    _stream: cpal::Stream,
    rate: u32,
    channels: usize,
    clip_tx: Sender<Arc<Vec<f32>>>,
    recycle_rx: Receiver<Arc<Vec<f32>>>,
}

#[derive(Default)]
pub struct Player {
    output: Option<Output>,
    transport: Arc<AudioTransport>,
}

impl Player {
    /// Starts playing `pcm` after preparing and resampling it off the callback thread.
    pub fn play(&mut self, pcm: &Pcm) -> Result<(), String> {
        if self.output.is_none() {
            self.output = Some(self.open(pcm.sample_rate)?);
        }
        let Some(output) = &mut self.output else { return Err("no audio output".into()) };
        while output.recycle_rx.try_recv().is_ok() {}
        let samples = Arc::new(convert(pcm, output.rate, output.channels)?);
        let sample_len = samples.len();
        output.clip_tx.send(samples).map_err(|_| "audio stream disconnected".to_string())?;
        self.transport.length.store(sample_len, Ordering::Release);
        self.transport.position.store(0, Ordering::Release);
        self.transport.set_paused(false);
        Ok(())
    }

    pub fn stop(&mut self) {
        self.output = None;
        self.transport.position.store(0, Ordering::Release);
        self.transport.length.store(0, Ordering::Release);
    }

    pub fn is_playing(&self) -> bool {
        self.output.is_some() && !self.transport.is_paused() && (self.transport.is_looping() || self.transport.position() < self.transport.length())
    }

    fn open(&self, rate: u32) -> Result<Output, String> {
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or("no audio output device")?;
        let config = stream_config(&device, rate)?;
        let (rate, channels) = (config.sample_rate, usize::from(config.channels));
        let (clip_tx, incoming) = mpsc::channel();
        let (recycle, recycle_rx) = mpsc::sync_channel(RECYCLE_QUEUE_CAP);
        let mut renderer = CallbackRenderer { clip: Arc::new(Vec::new()), incoming, recycle, transport: self.transport.clone() };
        let stream = device.build_output_stream(config, move |out: &mut [f32], _| renderer.render(out), |error| eprintln!("bof3-edit: audio: {error}"), None).map_err(|error| error.to_string())?;
        stream.play().map_err(|error| error.to_string())?;
        Ok(Output { _stream: stream, rate, channels, clip_tx, recycle_rx })
    }
}

fn stream_config(device: &cpal::Device, rate: u32) -> Result<cpal::StreamConfig, String> {
    let at_rate = device
        .supported_output_configs()
        .into_iter()
        .flatten()
        .filter(|range| range.sample_format() == cpal::SampleFormat::F32)
        .filter_map(|range| range.try_with_sample_rate(rate))
        .min_by_key(|config| config.channels().abs_diff(STEREO));
    match at_rate {
        Some(config) => Ok(config.config()),
        None => device.default_output_config().map(|config| config.config()).map_err(|error| error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 44_100;
    const DEVICE_RATE: u32 = 48_000;

    fn pcm(samples: Vec<i16>, sample_rate: u32, channels: u32) -> Pcm {
        Pcm { sample_rate, channels, samples }
    }

    fn sine(hertz: f64, rate: u32) -> Vec<i16> {
        (0..rate).map(|n| (8000.0 * (std::f64::consts::TAU * hertz * f64::from(n) / f64::from(rate)).sin()) as i16).collect()
    }

    fn rising(samples: &[f32]) -> usize {
        samples.windows(2).filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0).count()
    }

    #[test]
    fn the_resampler_keeps_a_tones_frequency() {
        let out = convert(&pcm(sine(1_000.0, RATE), RATE, 1), DEVICE_RATE, 1).unwrap();
        assert_eq!(out.len(), DEVICE_RATE as usize);
        let heard = rising(&out);
        assert!(heard.abs_diff(1_000) <= 1, "{heard} Hz after resampling, not 1000");
    }

    #[test]
    fn lock_free_renderer_swaps_seeks_pauses_scales_and_loops() {
        let transport = Arc::new(AudioTransport::default());
        let (clip_tx, incoming) = mpsc::channel();
        let (recycle, recycle_rx) = mpsc::sync_channel(RECYCLE_QUEUE_CAP);
        let mut renderer = CallbackRenderer { clip: Arc::new(Vec::new()), incoming, recycle, transport: transport.clone() };

        clip_tx.send(Arc::new(vec![0.25, 0.5, 0.75, 1.0])).expect("send clip");
        transport.set_volume(0.5);
        let mut buf = [0.0f32; 4];
        renderer.render(&mut buf);
        assert_eq!(transport.generation(), 1);
        assert_eq!(buf, [0.125, 0.25, 0.375, 0.5]);
        assert!(recycle_rx.try_recv().is_ok());

        // End of non-looping clip outputs silence.
        renderer.render(&mut buf);
        assert_eq!(buf, [0.0; 4]);

        // Seeking and pausing update atomically.
        transport.seek(2);
        transport.set_paused(true);
        renderer.render(&mut buf);
        assert_eq!(buf, [0.0; 4]);
        transport.set_paused(false);
        transport.set_looping(true);
        transport.set_volume(1.0);
        renderer.render(&mut buf);
        assert_eq!(buf, [0.75, 1.0, 0.25, 0.5]);
        assert_eq!(transport.position(), 2);
    }
}
