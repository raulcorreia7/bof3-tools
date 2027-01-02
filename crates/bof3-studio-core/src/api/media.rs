// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Disc media (XA / STR / CD-DA / WAV) and PS1 Memory Card (`.mcr`/`.mcd`/`.srm`) API routes.

use std::fs;
use std::path::Path;

use bof3_emi::text::codec::name_field;
use bof3_formats::save as bof3_save;
use serde_json::{Value, json};

use crate::media::{self, Kind};
use crate::save::{self, Bof3SavePatch};

use super::common::parse_json_body;
use super::{Response, StudioState, base64_decode, query_param, validate_safe_rel_path};

pub(crate) fn list_media(state: &StudioState) -> Response {
    let mut items = Vec::new();
    if let Some(ref dir) = state.media_dir
        && let Ok(entries) = media::enumerate_media_dir(dir)
    {
        for e in entries {
            items.push(json!({ "source": "media_dir", "path": e.rel_path, "kind": e.kind, "size_bytes": e.size_bytes }));
        }
    }
    let Ok(ws) = state.workspace.lock() else { return Response::error(500, "workspace lock poisoned") };
    for rec in ws.index.assets.values() {
        let lower = rec.path.to_ascii_lowercase();
        if lower.ends_with(".xa") || lower.ends_with(".str") || lower.ends_with(".cdda") || lower.ends_with(".wav") || lower.ends_with(".vab") || lower.ends_with(".sep") || rec.kind == "audio" {
            items.push(json!({ "source": "workspace", "path": rec.path, "kind": rec.kind, "size_bytes": rec.bytes }));
        }
    }
    Response::ok_json(&items)
}

pub(crate) fn inspect_media(state: &StudioState, body: &[u8]) -> Response {
    let req = match parse_json_body::<Value>(body, "JSON") {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let (name, bytes) = match resolve_media_bytes(state, &req) {
        Ok(pair) => pair,
        Err(err) => return Response::error(400, &err.to_string()),
    };
    let kind = Kind::classify_path(Path::new(&name)).or_else(|| match req["kind"].as_str() {
        Some("xa_audio" | "xa") => Some(Kind::XaAudio),
        Some("str_video" | "str") => Some(Kind::StrVideo),
        Some("cdda") => Some(Kind::CdDa),
        Some("wav") => Some(Kind::Wav),
        _ => None,
    });
    let Some(kind) = kind else {
        return Response::error(400, "unsupported media format (expected .xa, .str, .cdda, or .wav)");
    };
    match media::inspect_media_metadata_json(&name, kind, &bytes) {
        Ok(info) => Response::ok_json(&info),
        Err(err) => Response::error(400, &err.to_string()),
    }
}

pub(crate) fn export_wav(state: &StudioState, body: &[u8]) -> Response {
    let req = match parse_json_body::<Value>(body, "JSON") {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let (name, bytes) = match resolve_media_bytes(state, &req) {
        Ok(pair) => pair,
        Err(err) => return Response::error(400, &err.to_string()),
    };
    let kind = Kind::classify_path(Path::new(&name));
    match kind {
        Some(Kind::XaAudio) => {
            let ch = req["channel"].as_u64().unwrap_or(0) as u8;
            match media::export_xa_channel_wav(&bytes, ch) {
                Ok(out) => Response::download(out.mime, &out.filename, out.bytes),
                Err(err) => Response::error(400, &err.to_string()),
            }
        }
        Some(Kind::CdDa) => match media::export_cdda_wav(&bytes) {
            Ok(wav) => Response::download("audio/wav", "track.wav", wav),
            Err(err) => Response::error(400, &err.to_string()),
        },
        _ => Response::error(400, "WAV export supports .xa and .cdda streams"),
    }
}

fn resolve_media_bytes(state: &StudioState, req: &Value) -> crate::Result<(String, Vec<u8>)> {
    if let Some(b64) = req["data_base64"].as_str() {
        let name = req["name"].as_str().unwrap_or("upload.xa").to_string();
        return Ok((name, base64_decode(b64)?));
    }
    let rel = validate_safe_rel_path(req["path"].as_str().unwrap_or(""))?;
    let source = req["source"].as_str().unwrap_or("media_dir");
    if source == "workspace" {
        let ws = state.workspace.lock().map_err(|_| crate::Error::LockPoisoned("workspace"))?;
        return Ok((rel.clone(), ws.read_asset(&rel)?));
    }
    let Some(ref root) = state.media_dir else {
        return Err(crate::Error::Invalid("no media directory configured".into()));
    };
    let full = root.join(&rel);
    let canon_root = root.canonicalize()?;
    let canon_file = full.canonicalize()?;
    if !canon_file.starts_with(&canon_root) {
        return Err(crate::Error::Invalid("path traversal is forbidden".into()));
    }
    Ok((rel, fs::read(&canon_file)?))
}

pub(crate) fn save_status(state: &StudioState) -> Response {
    let Ok(guard) = state.memcard.lock() else { return Response::error(500, "memcard lock poisoned") };
    let Some((name, card)) = guard.as_ref() else {
        return Response::ok_json(&json!({ "loaded": false }));
    };
    match save::inspect_card(card) {
        Ok(report) => Response::ok_json(&json!({ "loaded": true, "filename": name, "report": report })),
        Err(err) => Response::error(400, &err.to_string()),
    }
}

pub(crate) fn save_load(state: &StudioState, body: &[u8]) -> Response {
    let req = match parse_json_body::<Value>(body, "JSON") {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let name = req["filename"].as_str().unwrap_or("memorycard.mcr").to_string();
    let bytes = match req["data_base64"].as_str() {
        Some(b64) => match base64_decode(b64) {
            Ok(b) => b,
            Err(e) => return Response::error(400, &e.to_string()),
        },
        None => return Response::error(400, "missing data_base64"),
    };
    let report = match save::inspect_card(&bytes) {
        Ok(r) => r,
        Err(err) => return Response::error(400, &err.to_string()),
    };
    let Ok(mut guard) = state.memcard.lock() else { return Response::error(500, "memcard lock poisoned") };
    *guard = Some((name.clone(), bytes));
    Response::ok_json(&json!({ "loaded": true, "filename": name, "report": report }))
}

pub(crate) fn save_demo(state: &StudioState) -> Response {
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
    let report = match save::inspect_card(&card) {
        Ok(r) => r,
        Err(err) => return Response::error(500, &err.to_string()),
    };
    let Ok(mut guard) = state.memcard.lock() else { return Response::error(500, "memcard lock poisoned") };
    *guard = Some(("synthetic_demo.mcr".into(), card));
    Response::ok_json(&json!({ "loaded": true, "filename": "synthetic_demo.mcr", "report": report }))
}

pub(crate) fn save_slot(state: &StudioState, query: &str) -> Response {
    let block = query_param(query, "block").and_then(|s| s.parse::<usize>().ok()).unwrap_or(1);
    let Ok(guard) = state.memcard.lock() else { return Response::error(500, "memcard lock poisoned") };
    let Some((_, card)) = guard.as_ref() else {
        return Response::error(404, "no memory card loaded");
    };
    match save::inspect_bof3_slot(card, block) {
        Ok(summary) => Response::ok_json(&summary),
        Err(err) => Response::error(400, &err.to_string()),
    }
}

pub(crate) fn save_patch(state: &StudioState, body: &[u8]) -> Response {
    let req = match parse_json_body::<Value>(body, "JSON") {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let block = req["block"].as_u64().unwrap_or(1) as usize;
    let patch: Bof3SavePatch = match serde_json::from_value(req["patch"].clone()) {
        Ok(p) => p,
        Err(e) => return Response::error(400, &format!("invalid patch: {e}")),
    };
    let Ok(mut guard) = state.memcard.lock() else { return Response::error(500, "memcard lock poisoned") };
    let Some((_, card)) = guard.as_mut() else {
        return Response::error(404, "no memory card loaded");
    };
    match save::apply_bof3_patch(card, block, &patch) {
        Ok(summary) => Response::ok_json(&json!({ "ok": true, "slot": summary })),
        Err(err) => Response::error(400, &err.to_string()),
    }
}

pub(crate) fn save_export(state: &StudioState) -> Response {
    let Ok(guard) = state.memcard.lock() else { return Response::error(500, "memcard lock poisoned") };
    let Some((name, card)) = guard.as_ref() else {
        return Response::error(404, "no memory card loaded");
    };
    match save::export_card_bytes(card) {
        Ok(bytes) => Response::download("application/octet-stream", name, bytes),
        Err(err) => Response::error(400, &err.to_string()),
    }
}
