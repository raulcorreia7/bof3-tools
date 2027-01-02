// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Shallow, transport-agnostic helpers eliminating boilerplate across Studio API routes.

use std::sync::MutexGuard;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::engine_host::EngineHost;

use super::{Response, StudioState};

/// Parses a JSON request body, returning `Err(Response(400))` on failure.
pub(crate) fn parse_json_body<T: DeserializeOwned>(body: &[u8], label: &str) -> Result<T, Response> {
    serde_json::from_slice::<T>(body).map_err(|e| Response::error(400, &format!("invalid {label}: {e}")))
}

/// Locks the shared `EngineHost` mutex with a uniform `500` error response.
pub(crate) fn lock_engine(state: &StudioState) -> Result<MutexGuard<'_, Box<dyn EngineHost + Send>>, Response> {
    state.engine_host.lock().map_err(|_| Response::error(500, "engine host lock poisoned"))
}

/// Runs a read-only `EngineHost` query returning raw JSON text.
pub(crate) fn engine_raw_json(state: &StudioState, not_found_on_err: bool, f: impl FnOnce(&dyn EngineHost) -> crate::Result<String>) -> Response {
    let host = match lock_engine(state) {
        Ok(h) => h,
        Err(resp) => return resp,
    };
    match f(host.as_ref()) {
        Ok(text) => Response::bytes(200, "application/json", text.into_bytes()),
        Err(err) => Response::error(if not_found_on_err { 404 } else { 400 }, &err.to_string()),
    }
}

/// Runs a mutating JSON-body `EngineHost` command, invalidating the frame cache on success.
pub(crate) fn engine_json_mutation<R: Serialize>(state: &StudioState, body: &[u8], invalidate_frame: bool, f: impl FnOnce(&mut dyn EngineHost, &Value) -> crate::Result<R>) -> Response {
    let req = match parse_json_body::<Value>(body, "JSON") {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let mut host = match lock_engine(state) {
        Ok(h) => h,
        Err(resp) => return resp,
    };
    match f(host.as_mut(), &req) {
        Ok(resp) => {
            if invalidate_frame {
                state.invalidate_frame_cache();
            }
            Response::ok_json(&resp)
        }
        Err(err) => Response::error(400, &err.to_string()),
    }
}

/// Extracts a JSON payload string from either a string field (`str_key`) or nested JSON field (`obj_key`).
pub(crate) fn json_field_text(req: &Value, str_key: &str, obj_key: &str) -> String {
    if let Some(s) = req[str_key].as_str() { s.to_string() } else { req[obj_key].to_string() }
}

/// Returns a standard `{"ok": true}` acknowledgement body.
pub(crate) fn ok_value() -> Value {
    json!({ "ok": true })
}
