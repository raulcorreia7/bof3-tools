//! Live `EngineHost` synchronization plus Studio panel actions for layers, history,
//! structured editors, PBR generation, scaffolding, PS1 memory cards, and disc media.

use std::path::PathBuf;

use super::Editor;
use crate::engine_host::{EngineHostFactory, PlayMode};
use crate::media::{self, MediaKind};
use crate::pack::{PackOptionsV2, export_pk4_v2};
use crate::save;
use crate::save_v2;
use crate::studio::{AtmosphereProfile, JobState, ScaffoldKind, StudioCommand, generate_and_store_pbr_set, generate_pbr_from_albedo_png, scaffold_item, sync_to_dev_overlay};

impl Editor {
    pub fn reconnect_engine_host(&mut self) {
        let ws_root = self.project.as_ref().map(|p| p.folder.join("studio-workspace"));
        let mods_root = self.project.as_ref().map(|p| p.folder.join("mods"));
        let (kind, host) = EngineHostFactory::auto_connect(ws_root, mods_root);
        self.engine_host_kind = kind;
        self.engine_host = host;
        let _ = self.unity.refresh_hierarchy(self.engine_host.as_ref());
        self.status = format!("Connected engine host: {}", kind.label());
    }

    pub(super) fn poll_engine_and_worker(&mut self, dt_sec: f64) -> bool {
        let mut changed = false;
        if self.engine_host.mode() == PlayMode::Playing {
            let _ = self.engine_host.tick(dt_sec);
            let _ = self.unity.sync_from_host(self.engine_host.as_mut());
            changed = true;
        }
        for evt in self.worker.poll() {
            self.recent_job_status = match evt.state {
                JobState::Succeeded => evt.output.unwrap_or_else(|| "Job succeeded".into()),
                JobState::Failed { error } => format!("Job failed: {error}"),
                JobState::Cancelled => "Job cancelled".into(),
                JobState::Running { progress_pct } => format!("Job running ({progress_pct}%)"),
                JobState::Queued => "Job queued".into(),
            };
            changed = true;
        }
        changed
    }

    pub fn play(&mut self) {
        match self.engine_host.set_mode(PlayMode::Playing) {
            Ok(_) => {
                let _ = self.unity.sync_from_host(self.engine_host.as_mut());
                self.status = "Host mode: Playing".into();
            }
            Err(err) => self.status = format!("Play failed: {err}"),
        }
    }

    pub fn pause(&mut self) {
        match self.engine_host.set_mode(PlayMode::Paused) {
            Ok(_) => {
                let _ = self.unity.sync_from_host(self.engine_host.as_mut());
                self.status = "Host mode: Paused".into();
            }
            Err(err) => self.status = format!("Pause failed: {err}"),
        }
    }

    pub fn step_frame(&mut self) {
        match self.engine_host.step_frame() {
            Ok(()) => {
                let _ = self.unity.sync_from_host(self.engine_host.as_mut());
                let _ = self.unity.refresh_hierarchy(self.engine_host.as_ref());
                self.status = format!("Stepped to frame {}", self.unity.metrics.frame_index);
            }
            Err(err) => self.status = format!("Step failed: {err}"),
        }
    }

    pub fn stop_play(&mut self) {
        match self.engine_host.set_mode(PlayMode::Stopped) {
            Ok(_) => {
                let _ = self.unity.sync_from_host(self.engine_host.as_mut());
                self.status = "Host mode: Stopped".into();
            }
            Err(err) => self.status = format!("Stop failed: {err}"),
        }
    }

    pub fn hot_reload_host(&mut self) {
        match self.engine_host.hot_reload() {
            Ok(()) => {
                let _ = self.unity.sync_from_host(self.engine_host.as_mut());
                self.status = format!("Hot reload #{} complete", self.unity.metrics.hot_reload_count);
            }
            Err(err) => self.status = format!("Hot reload failed: {err}"),
        }
    }

    pub fn run_console_command(&mut self, command: &str) {
        match self.engine_host.exec_command(command) {
            Ok(reply) => {
                let _ = self.unity.sync_from_host(self.engine_host.as_mut());
                let _ = self.unity.refresh_hierarchy(self.engine_host.as_ref());
                self.status = if reply.is_empty() { "Command executed".into() } else { reply };
            }
            Err(err) => {
                let _ = self.unity.sync_from_host(self.engine_host.as_mut());
                self.status = err;
            }
        }
    }

    pub fn add_layer(&mut self, id: &str, name: &str) {
        if let Err(err) = self.studio.layers.add_layer(id, name) {
            self.status = err;
            return;
        }
        let cmd = StudioCommand::SetLayerEnabled { layer_id: id.to_string(), enabled: true };
        let _ = self.studio.history.execute(&mut self.studio.layers, cmd);
        self.persist_layers();
        self.status = format!("Added overlay layer: {name}");
    }

    pub fn toggle_layer(&mut self, id: &str) {
        let Some(next) = self.studio.layers.layer(id).map(|l| !l.enabled) else { return };
        let cmd = StudioCommand::SetLayerEnabled { layer_id: id.to_string(), enabled: next };
        match self.studio.history.execute(&mut self.studio.layers, cmd) {
            Ok(()) => {
                self.persist_layers();
                self.status = format!("Layer {id}: {}", if next { "enabled" } else { "hidden" });
            }
            Err(err) => self.status = err,
        }
    }

    pub fn reorder_layer(&mut self, from: usize, to: usize) {
        if to >= self.studio.layers.layers.len() || from == to {
            return;
        }
        let cmd = StudioCommand::ReorderLayer { from_index: from, to_index: to };
        match self.studio.history.execute(&mut self.studio.layers, cmd) {
            Ok(()) => {
                self.persist_layers();
                self.status = format!("Moved layer #{from} -> #{to}");
            }
            Err(err) => self.status = err,
        }
    }

    pub fn undo_layer_history(&mut self) {
        match self.studio.history.undo(&mut self.studio.layers) {
            Ok(Some(label)) => {
                self.persist_layers();
                self.status = format!("Undid layer op: {label}");
            }
            Ok(None) => self.status = "Layer history is empty.".into(),
            Err(err) => self.status = err,
        }
    }

    pub fn redo_layer_history(&mut self) {
        match self.studio.history.redo(&mut self.studio.layers) {
            Ok(Some(label)) => {
                self.persist_layers();
                self.status = format!("Redid layer op: {label}");
            }
            Ok(None) => self.status = "Nothing to redo in layer history.".into(),
            Err(err) => self.status = err,
        }
    }

    fn persist_layers(&self) {
        if let Some(ws) = self.studio.workspace.as_ref() {
            let _ = self.studio.layers.save_to_workspace(ws);
        }
    }

    pub fn apply_atmosphere_preset(&mut self, name: &str) {
        let mut profile = AtmosphereProfile::default();
        match name {
            "night" => {
                profile.fog_density = 0.035;
                profile.fog_color_rgb = [0.10, 0.14, 0.28];
                profile.daylight_phase = 0.08;
                profile.ao_strength = 1.25;
            }
            "sunset" => {
                profile.fog_density = 0.018;
                profile.fog_color_rgb = [0.92, 0.48, 0.28];
                profile.daylight_phase = 0.78;
                profile.solar_azimuth_deg = 245.0;
            }
            "rain" => {
                profile.fog_density = 0.042;
                profile.fog_color_rgb = [0.42, 0.48, 0.56];
                profile.weather_kind = "rain".into();
                profile.weather_intensity = 0.75;
                profile.planar_reflection_strength = 0.65;
            }
            "snow" => {
                profile.fog_density = 0.05;
                profile.fog_color_rgb = [0.80, 0.86, 0.94];
                profile.weather_kind = "snow".into();
                profile.weather_intensity = 0.6;
            }
            _ => {}
        }
        self.studio.render_doc.atmosphere = profile;
        if let Ok(toml) = self.studio.render_doc.to_toml() {
            let cmd = StudioCommand::SetStructuredDoc { layer_id: "user".into(), path: "media/materials/render.toml".into(), content: Some(toml) };
            let _ = self.studio.history.execute(&mut self.studio.layers, cmd);
            self.persist_layers();
        }
        self.status = format!("Atmosphere preset: {name} (weather={})", self.studio.render_doc.atmosphere.weather_kind);
    }

    pub fn scaffold_current_item(&mut self, kind: ScaffoldKind) {
        let slug = self.studio.scaffold_slug.trim().to_string();
        let root = self.project.as_ref().map_or_else(|| PathBuf::from("bof3-studio-scaffolds"), |p| p.folder.join("scaffolds"));
        match scaffold_item(&root, kind, &slug, &slug) {
            Ok(files) => self.status = format!("Scaffolded {} ({} files) at {}", kind.label(), files.len(), root.join(&slug).display()),
            Err(err) => self.status = format!("Scaffold failed: {err}"),
        }
    }

    pub fn generate_pbr_from_bytes(&mut self, stem: &str, png_bytes: &[u8]) {
        let params = self.studio.pbr_params;
        if let Some(ws) = self.studio.workspace.as_ref() {
            match generate_and_store_pbr_set(ws, &mut self.studio.layers, "user", stem, png_bytes, &params) {
                Ok(report) => {
                    self.persist_layers();
                    self.studio.pbr_status = format!("Generated PBR set for {} ({} files stored in layer 'user')", report.stem, report.imported_count);
                }
                Err(err) => self.studio.pbr_status = format!("PBR generation failed: {err}"),
            }
        } else {
            match generate_pbr_from_albedo_png(stem, png_bytes, &params) {
                Ok(set) => {
                    self.studio.pbr_status = format!("Generated PBR preview for {} ({}x{}, _n/_orm/_e ready)", set.stem, set.width, set.height);
                }
                Err(err) => self.studio.pbr_status = format!("PBR generation failed: {err}"),
            }
        }
        self.status = self.studio.pbr_status.clone();
    }

    pub fn inspect_save_card_bytes(&mut self, bytes: Vec<u8>) -> String {
        match save::inspect_card(&bytes) {
            Ok(report) => {
                let first_used = report.slots.iter().find(|s| s.is_bof3).map(|s| s.block).unwrap_or(1);
                self.studio.selected_save_block = first_used;
                self.studio.save_slot = save::inspect_bof3_slot(&bytes, first_used).ok();
                let msg = format!("MemCard: {} used block(s), header_ok={}, bof3_slots={}", report.used_blocks, report.header_magic_ok && report.header_checksum_ok, report.bof3_slots);
                self.studio.save_report = Some(report);
                self.studio.save_bytes = Some(bytes);
                msg
            }
            Err(err) => format!("Save card error: {err}"),
        }
    }

    pub fn select_save_slot(&mut self, block: usize) {
        self.studio.selected_save_block = block;
        if let Some(bytes) = self.studio.save_bytes.as_deref() {
            self.studio.save_slot = save::inspect_bof3_slot(bytes, block).ok();
            self.status = format!("Selected memory card block {block}");
        }
    }

    pub fn scan_disc_media(&mut self) {
        let Some(disc) = self.project.as_ref().and_then(|p| p.disc.as_deref()) else {
            self.studio.media_entries.clear();
            if self.project.is_some() {
                self.status = "Standalone workspace active (no retail disc media attached).".into();
            } else {
                self.status = "Open a project to scan disc media.".into();
            }
            return;
        };
        match media::enumerate_media_dir(disc) {
            Ok(entries) => {
                let count = entries.len();
                self.studio.media_entries = entries;
                self.status = format!("Found {count} media file(s) in disc folder.");
            }
            Err(err) => self.status = format!("Media scan failed: {err}"),
        }
    }

    pub fn inspect_media_entry(&mut self, rel_path: &str, kind: MediaKind) {
        let Some(disc) = self.project.as_ref().and_then(|p| p.disc.as_deref()) else { return };
        let full = disc.join(rel_path);
        match std::fs::read(&full) {
            Ok(bytes) => {
                let summary = match media::inspect_media_metadata_json(rel_path, kind, &bytes) {
                    Ok(val) => serde_json::to_string_pretty(&val).unwrap_or_else(|_| val.to_string()),
                    Err(err) => format!("Inspect error: {err}"),
                };
                self.studio.media_selected = Some((rel_path.to_string(), kind, summary));
                self.status = format!("Inspected media: {rel_path}");
            }
            Err(err) => self.status = format!("Read {rel_path}: {err}"),
        }
    }

    pub fn sync_dev_overlay_action(&mut self) {
        let Some(ws) = self.studio.workspace.as_ref() else {
            self.studio.dev_sync_status = "Open a standalone or disc workspace first.".into();
            self.status = self.studio.dev_sync_status.clone();
            return;
        };
        match sync_to_dev_overlay(ws, &self.studio.layers, &self.studio.substitutions, self.engine_host.as_mut()) {
            Ok(rep) => {
                for p in &rep.reloaded_paths {
                    self.studio.asset_cache.invalidate_path(p);
                }
                self.unity.mark_dirty();
                let _ = self.unity.sync_from_host(self.engine_host.as_mut());
                self.studio.dev_sync_status = format!("Synced {} files to dev/ ({} stale removed, {} reloaded)", rep.written_files, rep.removed_stale_files, rep.reloaded_paths.len());
            }
            Err(err) => self.studio.dev_sync_status = format!("dev/ sync failed: {err}"),
        }
        self.status = self.studio.dev_sync_status.clone();
    }

    pub fn export_pk4_v2_action(&mut self) {
        let Some(ws) = self.studio.workspace.as_ref() else {
            self.studio.dev_sync_status = "Open a standalone or disc workspace first.".into();
            self.status = self.studio.dev_sync_status.clone();
            return;
        };
        let slug = self.studio.scaffold_slug.trim();
        let id = if slug.is_empty() { "custom-modern" } else { slug };
        let opts = PackOptionsV2::default_for(id, id, "1.0.0");
        let out = ws.root.join("dist").join(format!("{id}-v2.pk4"));
        match export_pk4_v2(ws, &self.studio.layers, &self.studio.substitutions, &out, &opts) {
            Ok(rep) => {
                self.studio.dev_sync_status = format!("Exported .pk4 v2 ({} files, sha256={}...)", rep.file_count, &rep.archive_sha256[..12]);
            }
            Err(err) => self.studio.dev_sync_status = format!(".pk4 v2 export failed: {err}"),
        }
        self.status = self.studio.dev_sync_status.clone();
    }

    pub fn inspect_save_v2_bytes(&mut self, bytes: Vec<u8>) -> String {
        match save_v2::inspect_save_v2(&bytes, &[]) {
            Ok(report) => {
                let msg = format!("Save v2: {} records, {} mods, sha256_ok={}", report.record_count, report.mods.len(), report.valid_sha256);
                self.studio.save_v2_report = Some(report);
                self.studio.save_v2_bytes = Some(bytes);
                msg
            }
            Err(err) => format!("Save v2 error: {err}"),
        }
    }
}
