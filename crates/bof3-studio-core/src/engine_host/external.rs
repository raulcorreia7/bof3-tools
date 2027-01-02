// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! External Dev-Mode process host adapter syncing layered mod outputs on hot reload.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use crate::layers::Stack;
use crate::pack::{Options, SyncReport, sync_to_dev_mods_dir};
use crate::workspace::Workspace;
use crate::{Error, Result};

use super::abi::{EngineHost, HostInputState, HostMetrics, LiveEditCapabilities, LogEntry, LogLevel, PlayMode, RuntimeControlCapabilities};

/// Launches an external Dev-Mode executable and hot-reloads by syncing layered mod outputs.
pub struct DevProcess {
    executable: PathBuf,
    extra_args: Vec<String>,
    workspace_root: PathBuf,
    mods_root: PathBuf,
    options: Options,
    child: Option<Child>,
    mode: PlayMode,
    time_scale: f64,
    metrics: HostMetrics,
    logs: VecDeque<LogEntry>,
}

impl DevProcess {
    pub fn new(executable: PathBuf, extra_args: Vec<String>, workspace_root: PathBuf, mods_root: PathBuf, options: Options) -> Self {
        Self { executable, extra_args, workspace_root, mods_root, options, child: None, mode: PlayMode::Stopped, time_scale: 1.0, metrics: HostMetrics::new(), logs: VecDeque::with_capacity(64) }
    }

    pub fn sync_layers(&mut self, ws: &Workspace, stack: &Stack) -> Result<SyncReport> {
        let report = sync_to_dev_mods_dir(ws, stack, &self.mods_root, &self.options)?;
        self.metrics.hot_reload_count = self.metrics.hot_reload_count.saturating_add(1);
        self.logs.push_back(LogEntry { level: LogLevel::Info, message: format!("synced {} files ({} stale removed) to {}", report.written_files, report.removed_stale_files, report.target_dir) });
        Ok(report)
    }

    fn stop_child(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for DevProcess {
    fn drop(&mut self) {
        self.stop_child();
    }
}

impl EngineHost for DevProcess {
    fn mode(&self) -> PlayMode {
        self.mode
    }

    fn set_mode(&mut self, mode: PlayMode) -> Result<PlayMode> {
        let next = self.mode.transition_to(mode)?;
        match next {
            PlayMode::Playing if self.child.is_none() => {
                let child = Command::new(&self.executable).args(&self.extra_args).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
                self.child = Some(child);
                self.logs.push_back(LogEntry { level: LogLevel::Info, message: format!("started external dev host: {}", self.executable.display()) });
            }
            PlayMode::Stopped => {
                self.stop_child();
            }
            _ => {}
        }
        Ok(next)
    }

    fn tick(&mut self, dt_seconds: f64) -> Result<()> {
        if let Some(child) = self.child.as_mut()
            && let Ok(Some(status)) = child.try_wait()
        {
            self.child = None;
            self.mode = PlayMode::Stopped;
            self.logs.push_back(LogEntry { level: LogLevel::Warn, message: format!("external dev host exited: {status}") });
        }
        if self.mode == PlayMode::Playing {
            self.metrics.frame_index = self.metrics.frame_index.saturating_add(1);
            self.metrics.frame_time_ms = (dt_seconds as f32) * 1000.0;
        }
        Ok(())
    }

    fn step_frame(&mut self) -> Result<()> {
        Err(Error::EngineHost("single-frame stepping requires an in-process editor_host library".to_string()))
    }

    fn hot_reload(&mut self) -> Result<()> {
        let ws = Workspace::open_or_create(&self.workspace_root)?;
        let stack = Stack::load_from_workspace(&ws)?;
        let _ = self.sync_layers(&ws, &stack)?;
        Ok(())
    }

    fn render_rgba(&mut self, _width: u32, _height: u32, _out_rgba: &mut [u8]) -> Result<()> {
        Err(Error::EngineHost("external dev process renders in its own OS window".to_string()))
    }

    fn set_input(&mut self, _input: HostInputState) {}

    fn exec_command(&mut self, command: &str) -> Result<String> {
        if command.trim() == "reload" {
            self.hot_reload()?;
            return Ok(format!("hot-reload sync #{}", self.metrics.hot_reload_count));
        }
        Err(Error::EngineHost("external dev process only supports 'reload' over this adapter".to_string()))
    }

    fn list_entities_json(&self) -> Result<String> {
        Ok("[]".to_string())
    }

    fn get_entity_json(&self, entity_id: u64) -> Result<String> {
        Err(Error::EngineHost(format!("entity inspection unavailable for external process (id {entity_id})")))
    }

    fn set_entity_json(&mut self, entity_id: u64, _json: &str) -> Result<()> {
        Err(Error::EngineHost(format!("entity mutation unavailable for external process (id {entity_id})")))
    }

    fn poll_metrics(&self) -> HostMetrics {
        self.metrics
    }

    fn drain_logs(&mut self, out: &mut Vec<LogEntry>) {
        out.extend(self.logs.drain(..));
    }

    fn set_component_json(&mut self, entity_id: u64, component_name: &str, _component_json: &str) -> Result<()> {
        Err(Error::EngineHost(format!("component patch ({component_name} on id {entity_id}) requires an in-process editor_host library")))
    }

    fn reload_asset(&mut self, logical_path: &str) -> Result<()> {
        self.hot_reload()?;
        self.logs.push_back(LogEntry { level: LogLevel::Info, message: format!("requested external reload for asset: {logical_path}") });
        Ok(())
    }

    fn trigger_feedback_cue(&mut self, cue_name: &str, _intensity: f32, _duration_ms: u32) -> Result<()> {
        Err(Error::EngineHost(format!("feedback cue preview ({cue_name}) requires an in-process editor_host library")))
    }

    fn list_subsystems_json(&self) -> Result<String> {
        Ok("[]".to_string())
    }

    fn select_subsystem(&mut self, kind: &str, backend_name: &str) -> Result<()> {
        Err(Error::EngineHost(format!("subsystem switching ({kind} -> {backend_name}) requires an in-process editor_host library")))
    }

    fn exec_script(&mut self, _luau_source: &str) -> Result<String> {
        Err(Error::EngineHost("live Luau script execution requires an in-process editor_host library".to_string()))
    }

    fn spawn_entity(&mut self, _prefab_json: &str) -> Result<u64> {
        Err(Error::EngineHost("entity spawning requires an in-process editor_host library".to_string()))
    }

    fn destroy_entity(&mut self, entity_id: u64) -> Result<()> {
        Err(Error::EngineHost(format!("entity destruction (id {entity_id}) requires an in-process editor_host library")))
    }

    fn load_scene(&mut self, _scene_spec_json: &str) -> Result<()> {
        Err(Error::EngineHost("scene warping requires an in-process editor_host library".to_string()))
    }

    fn get_state_json(&self, domain: &str) -> Result<String> {
        Err(Error::EngineHost(format!("runtime state inspection ({domain}) requires an in-process editor_host library")))
    }

    fn set_state_json(&mut self, domain: &str, _patch_json: &str) -> Result<()> {
        Err(Error::EngineHost(format!("runtime state mutation ({domain}) requires an in-process editor_host library")))
    }

    fn set_time_scale(&mut self, time_scale: f64) -> Result<()> {
        if !time_scale.is_finite() || !(0.25..=4.0).contains(&time_scale) {
            return Err(Error::Invalid(format!("time_scale ({time_scale}) must be within [0.25, 4.0]")));
        }
        self.time_scale = time_scale;
        self.logs.push_back(LogEntry { level: LogLevel::Info, message: format!("requested external time_scale={time_scale:.2}x") });
        Ok(())
    }

    fn time_scale(&self) -> f64 {
        self.time_scale
    }

    fn capabilities(&self) -> (LiveEditCapabilities, RuntimeControlCapabilities) {
        (LiveEditCapabilities::default(), RuntimeControlCapabilities { set_time_scale: true, ..RuntimeControlCapabilities::default() })
    }
}
