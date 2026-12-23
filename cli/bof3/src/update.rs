// SPDX-License-Identifier: MIT
//! `bof3 update check`: channel-aware, offline-safe release checker with local caching.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use clap::{Args, Subcommand, ValueEnum};
use serde::{Deserialize, Serialize};

const DEFAULT_CACHE_TTL_SECS: u64 = 24 * 60 * 60;
const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Update release channel selector.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    #[default]
    Stable,
    Beta,
    Dev,
}

impl Channel {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Beta => "beta",
            Self::Dev => "dev",
        }
    }
}

#[derive(Subcommand)]
pub enum UpdateCommand {
    /// Check for a newer release on the selected channel.
    Check(CheckArgs),
}

#[derive(Args)]
pub struct CheckArgs {
    /// Release channel to compare against.
    #[arg(long, value_enum, default_value_t = Channel::Stable)]
    pub channel: Channel,
    /// Ignore the cached check result and refresh immediately.
    #[arg(long)]
    pub force: bool,
    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct UpdateCheckResult {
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

    fn matches_channel(&self, channel: Channel) -> bool {
        let Some(pre) = self.pre.as_deref() else {
            return true;
        };
        let lower = pre.to_ascii_lowercase();
        match channel {
            Channel::Stable => false,
            Channel::Beta => lower.starts_with("beta") || lower.starts_with("rc"),
            Channel::Dev => true,
        }
    }

    fn pre_rank(pre: Option<&str>) -> (u8, String) {
        let Some(p) = pre else {
            return (4, String::new());
        };
        let lower = p.to_ascii_lowercase();
        let rank = if lower.starts_with("rc") {
            3
        } else if lower.starts_with("beta") {
            2
        } else if lower.starts_with("alpha") {
            1
        } else {
            0
        };
        (rank, lower)
    }

    fn cmp_version(&self, other: &Self) -> std::cmp::Ordering {
        (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch)).then_with(|| Self::pre_rank(self.pre.as_deref()).cmp(&Self::pre_rank(other.pre.as_deref())))
    }
}

pub fn run(cmd: UpdateCommand) -> Result<i32, String> {
    match cmd {
        UpdateCommand::Check(args) => {
            let result = check_for_updates(args.channel, args.force, CURRENT_VERSION);
            if args.json {
                let text = serde_json::to_string_pretty(&result).map_err(|e| format!("encode JSON: {e}"))?;
                println!("{text}");
            } else {
                print_human(&result);
            }
            Ok(0)
        }
    }
}

fn print_human(res: &UpdateCheckResult) {
    let cache_note = if res.from_cache { " (cached)" } else { "" };
    match res.status.as_str() {
        "update_available" => {
            println!("Update available on {}: {} -> {}{cache_note}", res.channel, res.current_version, res.latest_version.as_deref().unwrap_or("unknown"));
            if let Some(url) = &res.release_url {
                println!("Release notes: {url}");
            }
        }
        "up_to_date" => {
            println!("Up to date on {} ({}){cache_note}", res.channel, res.current_version);
        }
        _ => {
            println!("Update check offline on {} ({}){cache_note}", res.channel, res.current_version);
            if let Some(msg) = &res.message {
                println!("{msg}");
            }
        }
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

fn read_cache(channel: Channel, now: u64) -> Option<UpdateCheckResult> {
    let path = cache_path()?;
    let bytes = fs::read(path).ok()?;
    let mut cached: UpdateCheckResult = serde_json::from_slice(&bytes).ok()?;
    if cached.channel != channel.as_str() {
        return None;
    }
    if now.saturating_sub(cached.checked_at_epoch) > DEFAULT_CACHE_TTL_SECS {
        return None;
    }
    cached.from_cache = true;
    Some(cached)
}

fn write_cache(result: &UpdateCheckResult) {
    let Some(path) = cache_path() else { return };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(result) {
        let _ = fs::write(path, bytes);
    }
}

fn load_manifest_json() -> Result<String, String> {
    if let Ok(local) = env::var("BOF3_UPDATE_MANIFEST_PATH")
        && !local.trim().is_empty()
    {
        return fs::read_to_string(local.trim()).map_err(|e| format!("read manifest file: {e}"));
    }
    let url = env::var("BOF3_UPDATE_URL").ok().filter(|u| !u.trim().is_empty()).unwrap_or_else(|| "https://api.github.com/repos/raulcorreia7/bof3-tools/releases".to_string());
    let output = Command::new("curl")
        .args(["-fsSL", "--max-time", "3", "-H", "Accept: application/vnd.github+json", "-H", "User-Agent: bof3-cli", &url])
        .output()
        .map_err(|e| format!("network tool unavailable: {e}"))?;
    if !output.status.success() {
        return Err("could not reach release endpoint".to_string());
    }
    String::from_utf8(output.stdout).map_err(|_| "release manifest was not valid UTF-8".to_string())
}

fn select_latest(manifest_json: &str, channel: Channel) -> Result<Option<(Semver, Option<String>)>, String> {
    let entries: Vec<ReleaseEntry> = serde_json::from_str(manifest_json).map_err(|e| format!("parse release manifest: {e}"))?;
    let mut best: Option<(Semver, Option<String>)> = None;
    for entry in entries {
        let Some(ver) = Semver::parse(&entry.tag_name) else { continue };
        if channel == Channel::Stable && (entry.prerelease || ver.pre.is_some()) {
            continue;
        }
        if !ver.matches_channel(channel) {
            continue;
        }
        let is_newer = best.as_ref().is_none_or(|(b, _)| ver.cmp_version(b).is_gt());
        if is_newer {
            best = Some((ver, entry.html_url));
        }
    }
    Ok(best)
}

pub fn check_for_updates(channel: Channel, force: bool, current_version: &str) -> UpdateCheckResult {
    let now = now_epoch();
    if !force && let Some(cached) = read_cache(channel, now) {
        return cached;
    }

    let result = match load_manifest_json().and_then(|json| select_latest(&json, channel)) {
        Ok(Some((latest, url))) => {
            let latest_str = match &latest.pre {
                Some(p) => format!("{}.{}.{}-{p}", latest.major, latest.minor, latest.patch),
                None => format!("{}.{}.{}", latest.major, latest.minor, latest.patch),
            };
            let current_parsed = Semver::parse(current_version);
            let available = current_parsed.is_some_and(|c| latest.cmp_version(&c).is_gt());
            UpdateCheckResult {
                status: if available { "update_available".into() } else { "up_to_date".into() },
                current_version: current_version.to_string(),
                latest_version: Some(latest_str),
                channel: channel.as_str().to_string(),
                update_available: available,
                release_url: url,
                checked_at_epoch: now,
                from_cache: false,
                message: None,
            }
        }
        Ok(None) => UpdateCheckResult {
            status: "up_to_date".into(),
            current_version: current_version.to_string(),
            latest_version: None,
            channel: channel.as_str().to_string(),
            update_available: false,
            release_url: None,
            checked_at_epoch: now,
            from_cache: false,
            message: Some("no matching releases found for channel".into()),
        },
        Err(err) => UpdateCheckResult {
            status: "offline".into(),
            current_version: current_version.to_string(),
            latest_version: None,
            channel: channel.as_str().to_string(),
            update_available: false,
            release_url: None,
            checked_at_epoch: now,
            from_cache: false,
            message: Some(err),
        },
    };
    write_cache(&result);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_ordering_and_channel_filtering() {
        let stable = Semver::parse("v1.5.0").expect("stable");
        let rc = Semver::parse("1.5.0-rc.1").expect("rc");
        let beta = Semver::parse("1.5.0-beta.2").expect("beta");
        let dev = Semver::parse("1.5.0-dev.1").expect("dev");
        assert!(stable.cmp_version(&rc).is_gt());
        assert!(rc.cmp_version(&beta).is_gt());
        assert!(beta.cmp_version(&dev).is_gt());

        assert!(stable.matches_channel(Channel::Stable));
        assert!(!beta.matches_channel(Channel::Stable));
        assert!(beta.matches_channel(Channel::Beta));
        assert!(rc.matches_channel(Channel::Beta));
        assert!(!dev.matches_channel(Channel::Beta));
        assert!(dev.matches_channel(Channel::Dev));
    }

    #[test]
    fn manifest_selection_respects_channel() {
        let manifest = r#"[
            {"tag_name": "v1.4.0", "prerelease": false, "html_url": "https://example.invalid/1.4.0"},
            {"tag_name": "v1.5.0-beta.1", "prerelease": true, "html_url": "https://example.invalid/1.5.0-beta.1"},
            {"tag_name": "v1.5.1-dev.3", "prerelease": true, "html_url": "https://example.invalid/1.5.1-dev.3"}
        ]"#;
        let (st, _) = select_latest(manifest, Channel::Stable).expect("ok").expect("some");
        assert_eq!(st, Semver::parse("1.4.0").unwrap());
        let (bt, _) = select_latest(manifest, Channel::Beta).expect("ok").expect("some");
        assert_eq!(bt, Semver::parse("1.5.0-beta.1").unwrap());
        let (dv, _) = select_latest(manifest, Channel::Dev).expect("ok").expect("some");
        assert_eq!(dv, Semver::parse("1.5.1-dev.3").unwrap());
    }
}
