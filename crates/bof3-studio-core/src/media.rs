// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Disc media browser, header inspector, and WAV/metadata exporter for XA, STR, and CD-DA assets.
//!
//! Reuses `psx_formats::xa` and `psx_formats::wav` directly so decoding and inspection stay exact
//! and zero-dependency with zero embedded copyrighted media.

use std::fs;
use std::path::Path;

use psx_formats::wav;
use psx_formats::xa::{self, ChannelDecoder, SECTOR_BYTES};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Raw Mode 2 Form 2 CD-DA sector size (44.1 kHz, 16-bit stereo = 588 sample frames).
pub const CDDA_SECTOR_BYTES: usize = 2352;
pub const CDDA_SAMPLE_RATE: u32 = 44_100;
pub const CDDA_CHANNELS: u32 = 2;

/// PlayStation STR (MDEC video) sector magic (`0x0160` LE at offset 0 of user data).
const STR_MAGIC: u16 = 0x0160;
const STR_USER_SECTOR_BYTES: usize = 2048;

/// Supported disc media categories.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    XaAudio,
    StrVideo,
    CdDa,
    Wav,
}

impl Kind {
    pub fn classify_path(path: &Path) -> Option<Self> {
        match path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
            Some("xa") => Some(Self::XaAudio),
            Some("str") => Some(Self::StrVideo),
            Some("cdda" | "cda") => Some(Self::CdDa),
            Some("wav") => Some(Self::Wav),
            _ => None,
        }
    }
}

/// Discovered disc media entry (lightweight metadata, without loading full payloads).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Entry {
    pub rel_path: String,
    pub kind: Kind,
    pub size_bytes: u64,
}

/// Summary of one XA ADPCM `(file, channel)` stream.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct XaChannelInfo {
    pub file: u8,
    pub channel: u8,
    pub coding: u8,
    pub sample_rate: u32,
    pub channels: u32,
    pub sectors: u32,
    pub span_count: usize,
    pub duration_seconds: f64,
}

/// Header and stream inspection report for a `.xa` file.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct XaInspection {
    pub name: String,
    pub total_sectors: usize,
    pub channels: Vec<XaChannelInfo>,
}

/// Header inspection report for a PlayStation `.str` (MDEC) movie stream.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct StrHeaderInfo {
    pub name: String,
    pub sector_stride: usize,
    pub total_sectors: usize,
    pub video_sectors: usize,
    pub audio_sectors: usize,
    pub width: u16,
    pub height: u16,
    pub frame_count: u32,
    pub estimated_fps: f64,
    pub duration_seconds: f64,
}

/// Inspection report for a raw CD-DA (44.1 kHz, 16-bit stereo PCM) track.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct CdDaTrackInfo {
    pub name: String,
    pub size_bytes: usize,
    pub sectors: usize,
    pub sample_frames: usize,
    pub sample_rate: u32,
    pub channels: u32,
    pub duration_seconds: f64,
    pub peak_amplitude: i16,
    pub rms_level: f64,
}

/// Exported audio payload paired with metadata.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExportResult {
    pub filename: String,
    pub mime: &'static str,
    pub sample_rate: u32,
    pub channels: u32,
    pub bytes: Vec<u8>,
}

/// Recursively enumerates XA, STR, CD-DA, and WAV media entries under `root`.
pub fn enumerate_media_dir(root: &Path) -> Result<Vec<Entry>, String> {
    if !root.exists() {
        return Ok(Vec::new());
    }
    let canon = root.canonicalize().map_err(|e| format!("media dir {}: {e}", root.display()))?;
    let mut entries = Vec::new();
    walk_media(&canon, &canon, &mut entries);
    entries.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    Ok(entries)
}

fn walk_media(root: &Path, current: &Path, out: &mut Vec<Entry>) {
    let Ok(rd) = fs::read_dir(current) else { return };
    for item in rd.flatten() {
        let name = item.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with('.') {
            continue;
        }
        let path = item.path();
        if path.is_dir() {
            walk_media(root, &path, out);
        } else if let Some(kind) = Kind::classify_path(&path)
            && let Ok(meta) = item.metadata()
            && let Ok(rel) = path.strip_prefix(root)
        {
            out.push(Entry { rel_path: rel.to_string_lossy().replace('\\', "/"), kind, size_bytes: meta.len() });
        }
    }
}

/// Inspects an in-memory CD-ROM XA stream (2336-byte sectors) and lists all channels.
pub fn inspect_xa(bytes: &[u8], name: &str) -> crate::Result<XaInspection> {
    if bytes.len() < SECTOR_BYTES {
        return Err(crate::Error::Invalid(format!("XA stream too short: {} bytes (need at least {SECTOR_BYTES})", bytes.len())));
    }
    let total_sectors = bytes.len() / SECTOR_BYTES;
    let scanned = xa::scan(bytes);
    let channels = scanned
        .into_iter()
        .map(|ch| XaChannelInfo {
            file: ch.file,
            channel: ch.channel,
            coding: ch.coding,
            sample_rate: xa::rate(ch.coding),
            channels: xa::channels(ch.coding),
            sectors: ch.sectors,
            span_count: ch.spans.len(),
            duration_seconds: ch.seconds,
        })
        .collect();
    Ok(XaInspection { name: name.to_string(), total_sectors, channels })
}

/// Decodes one XA ADPCM channel into a 16-bit PCM RIFF/WAVE file.
pub fn export_xa_channel_wav(bytes: &[u8], channel: u8) -> crate::Result<ExportResult> {
    if bytes.len() < SECTOR_BYTES {
        return Err(crate::Error::Invalid("XA stream shorter than one sector".into()));
    }
    let mut decoder = ChannelDecoder::new(channel);
    let mut pcm = Vec::new();
    for sector in bytes.as_chunks::<SECTOR_BYTES>().0 {
        decoder.decode(sector, &mut pcm).map_err(|e| crate::Error::Invalid(format!("decode XA sector: {e}")))?;
    }
    let (channels, sample_rate) = decoder.shape().ok_or_else(|| crate::Error::NotFound(format!("audio sectors for XA channel {channel}")))?;
    let wav_bytes = wav::pcm(&pcm, sample_rate, channels).map_err(|e| crate::Error::Invalid(format!("encode WAV: {e}")))?;
    Ok(ExportResult { filename: format!("xa_ch{channel:02}.wav"), mime: "audio/wav", sample_rate, channels, bytes: wav_bytes })
}

/// Inspects a PlayStation STR (MDEC) video stream (2336-byte Mode 2 Form 2 or 2048-byte user sectors).
pub fn inspect_str(bytes: &[u8], name: &str) -> crate::Result<StrHeaderInfo> {
    let stride = if bytes.len() >= SECTOR_BYTES && bytes.len().is_multiple_of(SECTOR_BYTES) {
        SECTOR_BYTES
    } else if bytes.len() >= STR_USER_SECTOR_BYTES && bytes.len().is_multiple_of(STR_USER_SECTOR_BYTES) {
        STR_USER_SECTOR_BYTES
    } else if bytes.len() >= SECTOR_BYTES {
        SECTOR_BYTES
    } else {
        return Err(crate::Error::Invalid(format!("STR stream too short: {} bytes", bytes.len())));
    };
    let payload_off = if stride == SECTOR_BYTES { 8 } else { 0 };
    let total_sectors = bytes.len() / stride;
    let mut video_sectors = 0usize;
    let mut audio_sectors = 0usize;
    let mut width = 0u16;
    let mut height = 0u16;
    let mut max_frame_no = 0u32;

    for sector in bytes.chunks_exact(stride) {
        if stride == SECTOR_BYTES && xa::is_audio(sector) {
            audio_sectors += 1;
            continue;
        }
        let user = &sector[payload_off..];
        if user.len() < 32 {
            continue;
        }
        let magic = u16::from_le_bytes([user[0], user[1]]);
        if magic == STR_MAGIC {
            video_sectors += 1;
            let frame_no = u32::from_le_bytes([user[8], user[9], user[10], user[11]]);
            max_frame_no = max_frame_no.max(frame_no);
            if width == 0 {
                width = u16::from_le_bytes([user[16], user[17]]);
                height = u16::from_le_bytes([user[18], user[19]]);
            }
        }
    }

    let frame_count = if video_sectors == 0 { 0 } else { max_frame_no + 1 };
    let estimated_fps = 15.0;
    let duration_seconds = if estimated_fps > 0.0 { f64::from(frame_count) / estimated_fps } else { 0.0 };
    Ok(StrHeaderInfo { name: name.to_string(), sector_stride: stride, total_sectors, video_sectors, audio_sectors, width, height, frame_count, estimated_fps, duration_seconds })
}

/// Inspects a raw CD-DA audio track (44.1 kHz, 16-bit signed little-endian stereo PCM).
pub fn inspect_cdda(bytes: &[u8], name: &str) -> crate::Result<CdDaTrackInfo> {
    if bytes.len() < 4 {
        return Err(crate::Error::Invalid("CD-DA track too short (need at least 4 bytes per stereo frame)".into()));
    }
    let sample_frames = bytes.len() / 4;
    let sectors = bytes.len().div_ceil(CDDA_SECTOR_BYTES);
    let mut peak = 0i16;
    let mut sum_sq = 0.0f64;
    let mut count = 0usize;
    for chunk in bytes.as_chunks::<2>().0 {
        let s = i16::from_le_bytes([chunk[0], chunk[1]]);
        let abs = s.saturating_abs();
        if abs > peak {
            peak = abs;
        }
        let norm = f64::from(s) / 32768.0;
        sum_sq += norm * norm;
        count += 1;
    }
    let rms_level = if count > 0 { (sum_sq / count as f64).sqrt() } else { 0.0 };
    let duration_seconds = sample_frames as f64 / f64::from(CDDA_SAMPLE_RATE);
    Ok(CdDaTrackInfo {
        name: name.to_string(),
        size_bytes: bytes.len(),
        sectors,
        sample_frames,
        sample_rate: CDDA_SAMPLE_RATE,
        channels: CDDA_CHANNELS,
        duration_seconds,
        peak_amplitude: peak,
        rms_level,
    })
}

/// Wraps raw CD-DA PCM bytes into a standard 16-bit stereo 44.1 kHz RIFF/WAVE file.
pub fn export_cdda_wav(bytes: &[u8]) -> crate::Result<Vec<u8>> {
    let trimmed = bytes.len() - (bytes.len() % 4);
    let samples: Vec<i16> = bytes[..trimmed].as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c)).collect();
    wav::pcm(&samples, CDDA_SAMPLE_RATE, CDDA_CHANNELS).map_err(|e| crate::Error::Invalid(format!("encode CD-DA WAV: {e}")))
}

/// Produces a unified JSON metadata object for any supported media entry.
pub fn inspect_media_metadata_json(name: &str, kind: Kind, bytes: &[u8]) -> crate::Result<Value> {
    match kind {
        Kind::XaAudio => Ok(json!({ "kind": "xa_audio", "info": inspect_xa(bytes, name)? })),
        Kind::StrVideo => Ok(json!({ "kind": "str_video", "info": inspect_str(bytes, name)? })),
        Kind::CdDa => Ok(json!({ "kind": "cdda", "info": inspect_cdda(bytes, name)? })),
        Kind::Wav => {
            let info = wav::parse(bytes).map_err(|e| crate::Error::Invalid(format!("parse WAV: {e}")))?;
            Ok(json!({
                "kind": "wav",
                "info": {
                    "name": name,
                    "channels": info.channels,
                    "sample_rate": info.rate,
                    "bits": info.bits,
                    "frames": info.frames(),
                    "duration_seconds": if info.rate > 0 { info.frames() as f64 / f64::from(info.rate) } else { 0.0 }
                }
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_xa_sector(file: u8, channel: u8, coding: u8, eof: bool) -> Vec<u8> {
        let mut s = vec![0u8; SECTOR_BYTES];
        s[0] = file;
        s[1] = channel;
        s[2] = 0x04 | if eof { 0x80 } else { 0 };
        s[3] = coding;
        s
    }

    fn synthetic_str_sector(frame_no: u32, w: u16, h: u16) -> Vec<u8> {
        let mut s = vec![0u8; SECTOR_BYTES];
        let user = &mut s[8..];
        user[0..2].copy_from_slice(&STR_MAGIC.to_le_bytes());
        user[8..12].copy_from_slice(&frame_no.to_le_bytes());
        user[16..18].copy_from_slice(&w.to_le_bytes());
        user[18..20].copy_from_slice(&h.to_le_bytes());
        s
    }

    #[test]
    fn inspects_and_exports_synthetic_xa_str_and_cdda() {
        let mut xa_bytes = synthetic_xa_sector(1, 0, 0x01, false); // stereo 37.8 kHz
        xa_bytes.extend_from_slice(&synthetic_xa_sector(1, 0, 0x01, true));
        let xa_info = inspect_xa(&xa_bytes, "voice.xa").expect("inspect xa");
        assert_eq!(xa_info.total_sectors, 2);
        assert_eq!(xa_info.channels.len(), 1);
        assert_eq!(xa_info.channels[0].sample_rate, 37_800);
        assert_eq!(xa_info.channels[0].channels, 2);
        assert_eq!(xa_info.channels[0].span_count, 1);

        let wav_out = export_xa_channel_wav(&xa_bytes, 0).expect("export xa wav");
        assert!(wav_out.bytes.starts_with(b"RIFF"));
        assert_eq!(wav_out.sample_rate, 37_800);

        let mut str_bytes = synthetic_str_sector(0, 320, 240);
        str_bytes.extend_from_slice(&synthetic_str_sector(1, 320, 240));
        str_bytes.extend_from_slice(&synthetic_xa_sector(1, 1, 0x01, true));
        let str_info = inspect_str(&str_bytes, "intro.str").expect("inspect str");
        assert_eq!(str_info.video_sectors, 2);
        assert_eq!(str_info.audio_sectors, 1);
        assert_eq!((str_info.width, str_info.height), (320, 240));
        assert_eq!(str_info.frame_count, 2);

        let mut cdda = Vec::with_capacity(4410 * 4);
        for i in 0..4410 {
            let s = ((i % 32) as i16) * 500;
            cdda.extend_from_slice(&s.to_le_bytes());
            cdda.extend_from_slice(&(-s).to_le_bytes());
        }
        let cdda_info = inspect_cdda(&cdda, "track02.cdda").expect("inspect cdda");
        assert_eq!(cdda_info.sample_rate, CDDA_SAMPLE_RATE);
        assert!((cdda_info.duration_seconds - 0.1).abs() < 0.001);
        assert!(export_cdda_wav(&cdda).expect("export cdda wav").starts_with(b"RIFF"));

        let base = std::env::temp_dir().join(format!("bof3-studio-media-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("sub")).expect("mkdir");
        fs::write(base.join("sub/voice.xa"), &xa_bytes).expect("write xa");
        fs::write(base.join("intro.str"), &str_bytes).expect("write str");
        fs::write(base.join("track02.cdda"), &cdda).expect("write cdda");
        let list = enumerate_media_dir(&base).expect("enum");
        assert_eq!(list.len(), 3);
        let _ = fs::remove_dir_all(&base);
    }
}
