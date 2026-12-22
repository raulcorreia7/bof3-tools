//! Disc media (XA / STR / CD-DA / WAV) and PS1 Memory Card (`.mcr`/`.mcd`/`.srm`) API routes.

use std::fs;
use std::net::TcpStream;
use std::path::Path;

use bof3_emi::text::codec::name_field;
use bof3_formats::save as bof3_save;
use serde_json::{Value, json};

use crate::media::{self, MediaKind};
use crate::save::{self, Bof3SavePatch};

use super::{ServerState, base64_decode, query_param, validate_safe_rel_path, write_download, write_error, write_json};

pub(crate) fn list_media(stream: &mut TcpStream, state: &ServerState) -> Result<(), String> {
    let mut items = Vec::new();
    if let Some(ref dir) = state.media_dir
        && let Ok(entries) = media::enumerate_media_dir(dir)
    {
        for e in entries {
            items.push(json!({ "source": "media_dir", "path": e.rel_path, "kind": e.kind, "size_bytes": e.size_bytes }));
        }
    }
    let ws = state.workspace.lock().map_err(|_| "workspace lock poisoned".to_string())?;
    for rec in ws.index.assets.values() {
        let lower = rec.path.to_ascii_lowercase();
        if lower.ends_with(".xa") || lower.ends_with(".str") || lower.ends_with(".cdda") || lower.ends_with(".wav") || lower.ends_with(".vab") || lower.ends_with(".sep") || rec.kind == "audio" {
            items.push(json!({ "source": "workspace", "path": rec.path, "kind": rec.kind, "size_bytes": rec.bytes }));
        }
    }
    write_json(stream, "200 OK", &items)
}

pub(crate) fn inspect_media(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let (name, bytes) = match resolve_media_bytes(state, &req) {
        Ok(pair) => pair,
        Err(err) => return write_error(stream, "400 Bad Request", &err),
    };
    let kind = MediaKind::classify_path(Path::new(&name)).or_else(|| match req["kind"].as_str() {
        Some("xa_audio" | "xa") => Some(MediaKind::XaAudio),
        Some("str_video" | "str") => Some(MediaKind::StrVideo),
        Some("cdda") => Some(MediaKind::CdDa),
        Some("wav") => Some(MediaKind::Wav),
        _ => None,
    });
    let Some(kind) = kind else {
        return write_error(stream, "400 Bad Request", "unsupported media format (expected .xa, .str, .cdda, or .wav)");
    };
    match media::inspect_media_metadata_json(&name, kind, &bytes) {
        Ok(info) => write_json(stream, "200 OK", &info),
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}

pub(crate) fn export_wav(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let (name, bytes) = match resolve_media_bytes(state, &req) {
        Ok(pair) => pair,
        Err(err) => return write_error(stream, "400 Bad Request", &err),
    };
    let kind = MediaKind::classify_path(Path::new(&name));
    match kind {
        Some(MediaKind::XaAudio) => {
            let ch = req["channel"].as_u64().unwrap_or(0) as u8;
            match media::export_xa_channel_wav(&bytes, ch) {
                Ok(out) => write_download(stream, out.mime, &out.filename, &out.bytes),
                Err(err) => write_error(stream, "400 Bad Request", &err),
            }
        }
        Some(MediaKind::CdDa) => match media::export_cdda_wav(&bytes) {
            Ok(wav) => write_download(stream, "audio/wav", "track.wav", &wav),
            Err(err) => write_error(stream, "400 Bad Request", &err),
        },
        _ => write_error(stream, "400 Bad Request", "WAV export supports .xa and .cdda streams"),
    }
}

fn resolve_media_bytes(state: &ServerState, req: &Value) -> Result<(String, Vec<u8>), String> {
    if let Some(b64) = req["data_base64"].as_str() {
        let name = req["name"].as_str().unwrap_or("upload.xa").to_string();
        return Ok((name, base64_decode(b64)?));
    }
    let rel = validate_safe_rel_path(req["path"].as_str().unwrap_or(""))?;
    let source = req["source"].as_str().unwrap_or("media_dir");
    if source == "workspace" {
        let ws = state.workspace.lock().map_err(|_| "workspace lock poisoned".to_string())?;
        return Ok((rel.clone(), ws.read_asset(&rel)?));
    }
    let Some(ref root) = state.media_dir else {
        return Err("no media directory configured".into());
    };
    let full = root.join(&rel);
    let canon_root = root.canonicalize().map_err(|e| format!("media dir: {e}"))?;
    let canon_file = full.canonicalize().map_err(|e| format!("read {rel}: {e}"))?;
    if !canon_file.starts_with(&canon_root) {
        return Err("path traversal is forbidden".into());
    }
    let bytes = fs::read(&canon_file).map_err(|e| format!("read {rel}: {e}"))?;
    Ok((rel, bytes))
}

pub(crate) fn save_status(stream: &mut TcpStream, state: &ServerState) -> Result<(), String> {
    let guard = state.memcard.lock().map_err(|_| "memcard lock poisoned".to_string())?;
    let Some((name, card)) = guard.as_ref() else {
        return write_json(stream, "200 OK", &json!({ "loaded": false }));
    };
    match save::inspect_card(card) {
        Ok(report) => write_json(stream, "200 OK", &json!({ "loaded": true, "filename": name, "report": report })),
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}

pub(crate) fn save_load(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let name = req["filename"].as_str().unwrap_or("memorycard.mcr").to_string();
    let bytes = match req["data_base64"].as_str() {
        Some(b64) => match base64_decode(b64) {
            Ok(b) => b,
            Err(e) => return write_error(stream, "400 Bad Request", &e),
        },
        None => return write_error(stream, "400 Bad Request", "missing data_base64"),
    };
    let report = match save::inspect_card(&bytes) {
        Ok(r) => r,
        Err(err) => return write_error(stream, "400 Bad Request", &err),
    };
    *state.memcard.lock().map_err(|_| "memcard lock poisoned".to_string())? = Some((name.clone(), bytes));
    write_json(stream, "200 OK", &json!({ "loaded": true, "filename": name, "report": report }))
}

pub(crate) fn save_demo(stream: &mut TcpStream, state: &ServerState) -> Result<(), String> {
    let mut card = save::formatted_card();
    let mut payload = vec![0u8; bof3_save::PAYLOAD_BYTES];
    payload[0..4].copy_from_slice(b"BOF3");
    payload[0xCA8] = 12;
    payload[0xCB0..0xCB4].copy_from_slice(&2400u32.to_le_bytes());
    payload[save::DEFAULT_ZENNY_OFFSET..save::DEFAULT_ZENNY_OFFSET + 4].copy_from_slice(&3500u32.to_le_bytes());
    payload[save::DEFAULT_PLAYTIME_OFFSET..save::DEFAULT_PLAYTIME_OFFSET + 4].copy_from_slice(&5400u32.to_le_bytes());
    payload[save::DEFAULT_AREA_ID_OFFSET..save::DEFAULT_AREA_ID_OFFSET + 2].copy_from_slice(&7u16.to_le_bytes());
    let rec = &mut payload[0x90..0x90 + bof3_save::RECORD_BYTES];
    if let Ok(encoded) = name_field("Ryu", 5) {
        rec[0..5].copy_from_slice(&encoded);
    }
    rec[0x06] = 12;
    rec[0x08..0x0C].copy_from_slice(&2400u32.to_le_bytes());
    rec[0x14..0x16].copy_from_slice(&120u16.to_le_bytes());
    rec[0x16..0x18].copy_from_slice(&45u16.to_le_bytes());
    rec[0x1B] = bof3_save::NO_MASTER;
    rec[0x3C..0x3E].copy_from_slice(&120u16.to_le_bytes());
    rec[0x1C..0x1E].copy_from_slice(&120u16.to_le_bytes());
    let _ = save::write_bof3_slot(&mut card, 1, "BASLUS-00422BOF301", &payload);
    let report = save::inspect_card(&card)?;
    *state.memcard.lock().map_err(|_| "memcard lock poisoned".to_string())? = Some(("synthetic_demo.mcr".into(), card));
    write_json(stream, "200 OK", &json!({ "loaded": true, "filename": "synthetic_demo.mcr", "report": report }))
}

pub(crate) fn save_slot(stream: &mut TcpStream, state: &ServerState, query: &str) -> Result<(), String> {
    let block = query_param(query, "block").and_then(|s| s.parse::<usize>().ok()).unwrap_or(1);
    let guard = state.memcard.lock().map_err(|_| "memcard lock poisoned".to_string())?;
    let Some((_, card)) = guard.as_ref() else {
        return write_error(stream, "404 Not Found", "no memory card loaded");
    };
    match save::inspect_bof3_slot(card, block) {
        Ok(summary) => write_json(stream, "200 OK", &summary),
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}

pub(crate) fn save_patch(stream: &mut TcpStream, state: &ServerState, body: &[u8]) -> Result<(), String> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid JSON: {e}")),
    };
    let block = req["block"].as_u64().unwrap_or(1) as usize;
    let patch: Bof3SavePatch = match serde_json::from_value(req["patch"].clone()) {
        Ok(p) => p,
        Err(e) => return write_error(stream, "400 Bad Request", &format!("invalid patch: {e}")),
    };
    let mut guard = state.memcard.lock().map_err(|_| "memcard lock poisoned".to_string())?;
    let Some((_, card)) = guard.as_mut() else {
        return write_error(stream, "404 Not Found", "no memory card loaded");
    };
    match save::apply_bof3_patch(card, block, &patch) {
        Ok(summary) => write_json(stream, "200 OK", &json!({ "ok": true, "slot": summary })),
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}

pub(crate) fn save_export(stream: &mut TcpStream, state: &ServerState) -> Result<(), String> {
    let guard = state.memcard.lock().map_err(|_| "memcard lock poisoned".to_string())?;
    let Some((name, card)) = guard.as_ref() else {
        return write_error(stream, "404 Not Found", "no memory card loaded");
    };
    match save::export_card_bytes(card) {
        Ok(bytes) => write_download(stream, "application/octet-stream", name, &bytes),
        Err(err) => write_error(stream, "400 Bad Request", &err),
    }
}
