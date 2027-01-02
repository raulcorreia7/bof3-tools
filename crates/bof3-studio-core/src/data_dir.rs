// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Zero-friction `--data-dir` / `BOF3_DATA_DIR` auto-discovery matching the
//! unified Studio server layout (`disc/`, `mods/`, `saves/`, `vfs/`, `slices/`, `projects/`).

use std::path::{Path, PathBuf};

/// Standard subdirectories auto-discovered under a single BOF3 data root.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    pub root: PathBuf,
    pub disc_dir: Option<PathBuf>,
    pub disc_image: Option<PathBuf>,
    pub cue_file: Option<PathBuf>,
    pub mods_dir: Option<PathBuf>,
    pub saves_dir: Option<PathBuf>,
    pub vfs_dir: Option<PathBuf>,
    pub slices_dir: Option<PathBuf>,
    pub projects_dir: Option<PathBuf>,
}

impl Layout {
    /// Scans `root` for standard BOF3 subdirectories (`disc/`, `mods/`, `saves/`,
    /// `vfs/`, `slices/`, `projects/`) and the first sorted disc image/CUE under `disc/`.
    /// Missing directories are left as `None` without error.
    pub fn discover(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref().to_path_buf();
        let mut layout = Self { root: root.clone(), ..Self::default() };
        if !root.is_dir() {
            return layout;
        }

        let disc_sub = root.join("disc");
        if disc_sub.is_dir() {
            layout.disc_dir = Some(disc_sub.clone());
            if let Ok(read_dir) = std::fs::read_dir(&disc_sub) {
                let mut files: Vec<PathBuf> = read_dir.filter_map(|e| e.ok().map(|entry| entry.path())).filter(|p| p.is_file()).collect();
                files.sort();
                layout.disc_image = files.iter().find(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "bin" | "img" | "iso"))).cloned();
                layout.cue_file = files.iter().find(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("cue"))).cloned();
            }
        }

        for (sub, target) in
            [("mods", &mut layout.mods_dir), ("saves", &mut layout.saves_dir), ("vfs", &mut layout.vfs_dir), ("slices", &mut layout.slices_dir), ("projects", &mut layout.projects_dir)]
        {
            let candidate = root.join(sub);
            if candidate.is_dir() {
                *target = Some(candidate);
            }
        }
        layout
    }

    /// Reads `BOF3_DATA_DIR` from the environment and discovers its layout if set.
    pub fn from_env() -> Option<Self> {
        let val = std::env::var("BOF3_DATA_DIR").ok()?;
        let trimmed = val.trim();
        if trimmed.is_empty() { None } else { Some(Self::discover(trimmed)) }
    }

    /// Returns the preferred workspace directory (`<root>/projects`), even if it has
    /// not been created yet.
    pub fn default_projects_dir(&self) -> PathBuf {
        self.projects_dir.clone().unwrap_or_else(|| self.root.join("projects"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bof3-data-dir-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp root");
        dir
    }

    #[test]
    fn discovers_all_six_subdirs_and_sorted_disc_media() {
        let root = temp_root("all");
        for sub in ["disc", "mods", "saves", "vfs", "slices", "projects"] {
            std::fs::create_dir_all(root.join(sub)).unwrap();
        }
        std::fs::write(root.join("disc/b_track.bin"), b"b").unwrap();
        std::fs::write(root.join("disc/a_track.bin"), b"a").unwrap();
        std::fs::write(root.join("disc/game.cue"), b"FILE").unwrap();

        let layout = Layout::discover(&root);
        assert_eq!(layout.disc_dir, Some(root.join("disc")));
        assert_eq!(layout.disc_image, Some(root.join("disc/a_track.bin")));
        assert_eq!(layout.cue_file, Some(root.join("disc/game.cue")));
        assert_eq!(layout.mods_dir, Some(root.join("mods")));
        assert_eq!(layout.saves_dir, Some(root.join("saves")));
        assert_eq!(layout.vfs_dir, Some(root.join("vfs")));
        assert_eq!(layout.slices_dir, Some(root.join("slices")));
        assert_eq!(layout.projects_dir, Some(root.join("projects")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_subdirs_and_missing_root_degrade_cleanly() {
        let missing = std::env::temp_dir().join(format!("bof3-data-dir-nonexistent-{}", std::process::id()));
        let layout = Layout::discover(&missing);
        assert!(layout.disc_dir.is_none());
        assert!(layout.mods_dir.is_none());
        assert!(layout.projects_dir.is_none());
        assert_eq!(layout.default_projects_dir(), missing.join("projects"));
    }

    #[test]
    fn serve_options_preserves_explicit_overrides_and_health_leaks_no_paths() {
        let root = temp_root("health");
        for sub in ["disc", "mods", "saves", "vfs", "slices", "projects"] {
            std::fs::create_dir_all(root.join(sub)).unwrap();
        }
        let explicit_mods = root.join("custom-mods");
        std::fs::create_dir_all(&explicit_mods).unwrap();
        let mut opts = crate::api::ServeOptions { data_dir: Some(root.clone()), mods_dir: Some(explicit_mods.clone()), ..crate::api::ServeOptions::default() };
        let resolved = opts.resolve_data_dir().expect("resolved layout");
        assert_eq!(opts.mods_dir.as_deref(), Some(explicit_mods.as_path()));
        assert_eq!(opts.disc_dir.as_deref(), Some(root.join("disc").as_path()));
        assert_eq!(opts.saves_dir.as_deref(), Some(root.join("saves").as_path()));
        assert_eq!(opts.vfs_dir.as_deref(), Some(root.join("vfs").as_path()));
        assert_eq!(opts.slices_dir.as_deref(), Some(root.join("slices").as_path()));

        let ws = crate::workspace::Workspace::open_or_create(&root.join("projects")).unwrap();
        let state = crate::api::StudioState::from_workspace_with_options(ws, "127.0.0.1:0".into(), None, opts.disc_dir, None).with_data_dirs(Some(resolved));
        let resp = crate::api::routes::dispatch(&state, &crate::api::Request::get("/api/v1/health"));
        assert_eq!(resp.status, 200);
        let text = String::from_utf8(resp.body).unwrap();
        assert!(!text.contains(&root.to_string_lossy().to_string()), "health must not leak host paths: {text}");
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["data_dir"], true);
        assert_eq!(v["disc"], true);
        assert_eq!(v["mods"], true);
        assert_eq!(v["saves"], true);
        assert_eq!(v["vfs"], true);
        assert_eq!(v["slices"], true);
        let _ = std::fs::remove_dir_all(&root);
    }
}
