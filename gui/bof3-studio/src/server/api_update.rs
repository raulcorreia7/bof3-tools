//! Studio update status and check endpoints (`/api/update/status`, `/api/update/check`).
//!
//! Offline-safe and zero-dependency: reads optional cached release status, supports local
//! `BOF3_UPDATE_MANIFEST_PATH` overrides for testing, and degrades cleanly when offline.

use std::env;
use std::fs;
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::write_json;

const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const CACHE_TTL_SECS: u64 = 24 * 60 * 60;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct StudioUpdateStatus {
    pub status: String,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub channel: String,
    pub update_available: bool,
    pub release_url: Option<String>,
    pub checked_at_epoch: u64,
    pub from_cache: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ReleaseEntry {
    tag_name: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    html_url: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Semver {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Option<String>,
}

impl Semver {
    fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim().trim_start_matches('v');
        let (core, pre) = match trimmed.split_once('-') {
            Some((c, p)) => (c, Some(p.to_string())),
            None => (trimmed, None),
        };
        let mut parts = core.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch = parts.next()?.parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self { major, minor, patch, pre })
    }

    fn matches_channel(&self, channel: &str) -> bool {
        let Some(pre) = self.pre.as_deref() else {
            return true;
        };
        let lower = pre.to_ascii_lowercase();
        match channel {
            "beta" => lower.starts_with("beta") || lower.starts_with("rc"),
            "dev" => true,
            _ => false,
        }
    }

    fn cmp_version(&self, other: &Self) -> std::cmp::Ordering {
        let rank = |p: Option<&str>| -> (u8, String) {
            let Some(s) = p else { return (4, String::new()) };
            let l = s.to_ascii_lowercase();
            let r = if l.starts_with("rc") {
                3
            } else if l.starts_with("beta") {
                2
            } else if l.starts_with("alpha") {
                1
            } else {
                0
            };
            (r, l)
        };
        (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch)).then_with(|| rank(self.pre.as_deref()).cmp(&rank(other.pre.as_deref())))
    }
}

fn now_epoch() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn cache_path() -> Option<PathBuf> {
    if let Ok(custom) = env::var("BOF3_UPDATE_CACHE")
        && !custom.trim().is_empty()
    {
        return Some(PathBuf::from(custom));
    }
    if let Ok(xdg) = env::var("XDG_CACHE_HOME")
        && !xdg.trim().is_empty()
    {
        return Some(PathBuf::from(xdg).join("bof3-tools").join("update-check.json"));
    }
    env::var("HOME").ok().filter(|h| !h.trim().is_empty()).map(|h| PathBuf::from(h).join(".cache").join("bof3-tools").join("update-check.json"))
}

fn read_cached(channel: Option<&str>) -> Option<StudioUpdateStatus> {
    let path = cache_path()?;
    let bytes = fs::read(path).ok()?;
    let mut cached: StudioUpdateStatus = serde_json::from_slice(&bytes).ok()?;
    if let Some(ch) = channel
        && cached.channel != ch
    {
        return None;
    }
    if now_epoch().saturating_sub(cached.checked_at_epoch) > CACHE_TTL_SECS {
        return None;
    }
    cached.from_cache = true;
    Some(cached)
}

fn write_cached(st: &StudioUpdateStatus) {
    let Some(path) = cache_path() else { return };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(st) {
        let _ = fs::write(path, bytes);
    }
}

fn load_manifest_json() -> Result<String, String> {
    if let Ok(local) = env::var("BOF3_UPDATE_MANIFEST_PATH")
        && !local.trim().is_empty()
    {
        return fs::read_to_string(local.trim()).map_err(|e| format!("read manifest: {e}"));
    }
    let url = env::var("BOF3_UPDATE_URL").ok().filter(|u| !u.trim().is_empty()).unwrap_or_else(|| "https://api.github.com/repos/raulcorreia7/bof3-tools/releases".to_string());
    let output = Command::new("curl")
        .args(["-fsSL", "--max-time", "3", "-H", "Accept: application/vnd.github+json", "-H", "User-Agent: bof3-edit", &url])
        .output()
        .map_err(|e| format!("network tool unavailable: {e}"))?;
    if !output.status.success() {
        return Err("could not reach release endpoint".to_string());
    }
    String::from_utf8(output.stdout).map_err(|_| "manifest was not valid UTF-8".to_string())
}

pub(crate) fn status(stream: &mut TcpStream) -> Result<(), String> {
    let st = read_cached(None).unwrap_or_else(|| StudioUpdateStatus {
        status: "unchecked".into(),
        current_version: CURRENT_VERSION.to_string(),
        latest_version: None,
        channel: "stable".into(),
        update_available: false,
        release_url: None,
        checked_at_epoch: 0,
        from_cache: false,
        message: Some("no cached update check yet".into()),
    });
    write_json(stream, "200 OK", &st)
}

pub(crate) fn check(stream: &mut TcpStream, body: &[u8]) -> Result<(), String> {
    let req: Value = if body.is_empty() { Value::Null } else { serde_json::from_slice(body).unwrap_or(Value::Null) };
    let channel = match req["channel"].as_str().unwrap_or("stable") {
        "beta" => "beta",
        "dev" => "dev",
        _ => "stable",
    };
    let force = req["force"].as_bool().unwrap_or(false);
    if !force && let Some(cached) = read_cached(Some(channel)) {
        return write_json(stream, "200 OK", &cached);
    }

    let now = now_epoch();
    let res = match load_manifest_json().and_then(|raw| serde_json::from_str::<Vec<ReleaseEntry>>(&raw).map_err(|e| format!("parse manifest: {e}"))) {
        Ok(entries) => {
            let mut best: Option<(Semver, Option<String>)> = None;
            for entry in entries {
                let Some(ver) = Semver::parse(&entry.tag_name) else { continue };
                if channel == "stable" && (entry.prerelease || ver.pre.is_some()) {
                    continue;
                }
                if !ver.matches_channel(channel) {
                    continue;
                }
                if best.as_ref().is_none_or(|(b, _)| ver.cmp_version(b).is_gt()) {
                    best = Some((ver, entry.html_url));
                }
            }
            if let Some((latest, url)) = best {
                let latest_str = match &latest.pre {
                    Some(p) => format!("{}.{}.{}-{p}", latest.major, latest.minor, latest.patch),
                    None => format!("{}.{}.{}", latest.major, latest.minor, latest.patch),
                };
                let available = Semver::parse(CURRENT_VERSION).is_some_and(|c| latest.cmp_version(&c).is_gt());
                StudioUpdateStatus {
                    status: if available { "update_available".into() } else { "up_to_date".into() },
                    current_version: CURRENT_VERSION.to_string(),
                    latest_version: Some(latest_str),
                    channel: channel.into(),
                    update_available: available,
                    release_url: url,
                    checked_at_epoch: now,
                    from_cache: false,
                    message: None,
                }
            } else {
                StudioUpdateStatus {
                    status: "up_to_date".into(),
                    current_version: CURRENT_VERSION.to_string(),
                    latest_version: None,
                    channel: channel.into(),
                    update_available: false,
                    release_url: None,
                    checked_at_epoch: now,
                    from_cache: false,
                    message: Some("no matching releases found".into()),
                }
            }
        }
        Err(err) => StudioUpdateStatus {
            status: "offline".into(),
            current_version: CURRENT_VERSION.to_string(),
            latest_version: None,
            channel: channel.into(),
            update_available: false,
            release_url: None,
            checked_at_epoch: now,
            from_cache: false,
            message: Some(err),
        },
    };
    write_cached(&res);
    write_json(stream, "200 OK", &res)
}
