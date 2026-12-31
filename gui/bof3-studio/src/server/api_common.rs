//! Shallow, type-safe HTTP handler helpers eliminating boilerplate across Studio API routes.

use std::net::TcpStream;
use std::sync::MutexGuard;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::engine_host::EngineHost;

use super::{ServerState, write_error, write_json, write_response};

/// Parses a JSON request body, writing `400 Bad Request` on failure.
pub(crate) fn parse_json_body<T: DeserializeOwned>(stream: &mut TcpStream, body: &[u8], label: &str) -> Result<Option<T>, String> {
    match serde_json::from_slice::<T>(body) {
        Ok(val) => Ok(Some(val)),
        Err(e) => {
            write_error(stream, "400 Bad Request", &format!("invalid {label}: {e}"))?;
            Ok(None)
        }
    }
}

/// Locks the shared `EngineHost` mutex with a uniform error message.
pub(crate) fn lock_engine(state: &ServerState) -> Result<MutexGuard<'_, Box<dyn EngineHost + Send>>, String> {
    state.engine_host.lock().map_err(|_| "engine host lock poisoned".to_string())
}

/// Runs a read-only `EngineHost` query returning raw JSON text.
pub(crate) fn engine_raw_json(stream: &mut TcpStream, state: &ServerState, not_found_on_err: bool, f: impl FnOnce(&dyn EngineHost) -> Result<String, String>) -> Result<(), String> {
    let host = lock_engine(state)?;
    match f(host.as_ref()) {
        Ok(text) => write_response(stream, "200 OK", "application/json", text.as_bytes()),
        Err(err) => write_error(stream, if not_found_on_err { "404 Not Found" } else { "400 Bad Request" }, &err),
    }
}

/// Runs a mutating JSON-body `EngineHost` command, invalidating the frame cache on success.
pub(crate) fn engine_json_mutation<R: Serialize>(
    stream: &mut TcpStream,
    state: &ServerState,
    body: &[u8],
    invalidate_frame: bool,
    f: impl FnOnce(&mut dyn EngineHost, &Value) -> Result<R, String>,
) -> Result<(), String> {
    let Some(req) = parse_json_body::<Value>(stream, body, "JSON")? else {
        return Ok(());
    };
    let mut host = lock_engine(state)?;
    match f(host.as_mut(), &req) {
        Ok(resp) => {
            if invalidate_frame {
                state.invalidate_frame_cache();
            }
            write_json(stream, "200 OK", &resp)
        }
        Err(err) => write_error(stream, "400 Bad Request", &err),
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
