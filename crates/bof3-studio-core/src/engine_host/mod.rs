//! Narrow `EngineHost` seam enabling integrated player and editor execution.
//!
//! Provides:
//! 1. The exact C11 `editor_host` ABI v1 contract and optional dynamic loader behind
//!    `--features editor-ffi` (zero mandatory C++ dependency).
//! 2. `ExternalDevProcessHost` for launching and hot-reload syncing an external Dev-Mode process.
//! 3. `MockEngineHost` for deterministic offline unit tests, live RGBA viewport preview,
//!    input injection, JSON hierarchy/inspector round-trips, and DevConsole command streaming.
//! 4. `EngineHostFactory::auto_connect()` probing `OPENBOF_EDITOR_HOST` -> external dev process
//!    -> `MockEngineHost`.

pub mod abi;
pub mod dynamic;
pub mod external;
pub mod mock;

use std::path::PathBuf;

use crate::pack::PackOptions;

pub use abi::{
    EDITOR_HOST_ABI_VERSION, EDITOR_HOST_SYMBOLS, ENGINE_STATE_DOMAINS, EditorHostConfigC, EngineHost, HostInputState, HostMetrics, LiveEditCapabilities, LogEntry, LogLevel, PlayMode,
    RuntimeControlCapabilities,
};
pub use dynamic::DynamicEditorHost;
pub use external::ExternalDevProcessHost;
pub use mock::MockEngineHost;

/// Selected backend descriptor returned by [`EngineHostFactory::auto_connect`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EngineHostKind {
    DynamicFfi,
    ExternalProcess,
    Mock,
}

impl EngineHostKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::DynamicFfi => "dynamic_ffi",
            Self::ExternalProcess => "external_process",
            Self::Mock => "mock",
        }
    }
}

/// Automatic connection resolver: `OPENBOF_EDITOR_HOST` -> `ExternalDevProcessHost` -> `MockEngineHost`.
pub struct EngineHostFactory;

impl EngineHostFactory {
    /// Connects to the richest available host backend using environment discovery.
    ///
    /// Order:
    /// 1. `OPENBOF_EDITOR_HOST` shared library (when built with `--features editor-ffi` on Unix).
    /// 2. `BOF3_DEV_HOST_EXE` external process pointing at an existing file (syncing to `mods_root`).
    /// 3. Deterministic offline `MockEngineHost`.
    pub fn auto_connect(workspace_root: Option<PathBuf>, mods_root: Option<PathBuf>) -> (EngineHostKind, Box<dyn EngineHost + Send>) {
        #[cfg(all(feature = "editor-ffi", unix))]
        if let Ok(lib_path) = std::env::var("OPENBOF_EDITOR_HOST")
            && !lib_path.trim().is_empty()
            && let Ok(host) = DynamicEditorHost::load(std::path::Path::new(&lib_path))
        {
            return (EngineHostKind::DynamicFfi, Box::new(host));
        }

        if let Ok(exe_str) = std::env::var("BOF3_DEV_HOST_EXE") {
            let exe = PathBuf::from(exe_str.trim());
            if exe.is_file() {
                let ws_root = workspace_root.unwrap_or_else(|| PathBuf::from("bof3-studio-workspace"));
                let m_root = mods_root.unwrap_or_else(|| ws_root.join("mods"));
                let opts = PackOptions::assets_default("studio.live", "Studio Live Sync", "0.1.0");
                return (EngineHostKind::ExternalProcess, Box::new(ExternalDevProcessHost::new(exe, Vec::new(), ws_root, m_root, opts)));
            }
        }

        (EngineHostKind::Mock, Box::new(MockEngineHost::new()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::layers::LayerStack;
    use crate::workspace::Workspace;
    use serde_json::{Value, json};
    use std::collections::BTreeMap;
    use std::fs;
    #[cfg(all(feature = "editor-ffi", unix))]
    use std::path::Path;

    #[test]
    fn editor_host_abi_contract_has_exact_30_symbols_and_layout() {
        assert_eq!(EDITOR_HOST_ABI_VERSION, 1);
        assert_eq!(EDITOR_HOST_SYMBOLS.len(), 30);
        assert!(EDITOR_HOST_SYMBOLS.contains(&"engine_editor_abi_version"));
        assert!(EDITOR_HOST_SYMBOLS.contains(&"engine_editor_create_standalone"));
        assert!(EDITOR_HOST_SYMBOLS.contains(&"engine_editor_get_timeline"));
        assert!(EDITOR_HOST_SYMBOLS.contains(&"engine_editor_list_prototypes_json"));
        assert!(EDITOR_HOST_SYMBOLS.contains(&"engine_editor_cook_recook"));

        assert_eq!(std::mem::offset_of!(EditorHostConfigC, abi_version), 0);
        assert_eq!(std::mem::offset_of!(EditorHostConfigC, struct_size), 4);
        #[cfg(target_pointer_width = "64")]
        {
            assert_eq!(std::mem::size_of::<EditorHostConfigC>(), 56);
            assert_eq!(std::mem::offset_of!(EditorHostConfigC, pack_path), 8);
            assert_eq!(std::mem::offset_of!(EditorHostConfigC, game_module_path), 16);
            assert_eq!(std::mem::offset_of!(EditorHostConfigC, fixed_dt), 24);
            assert_eq!(std::mem::offset_of!(EditorHostConfigC, rng_seed), 48);
        }

        let metrics = HostMetrics::new();
        assert_eq!(metrics.abi_version, 1);
        assert_eq!(metrics.struct_size as usize, std::mem::size_of::<HostMetrics>());
    }

    #[cfg(all(feature = "editor-ffi", unix))]
    #[test]
    fn live_editor_host_shared_library_round_trip() {
        let Ok(lib_path) = std::env::var("ENGINE_EDITOR_FFI_LIB") else {
            return;
        };
        let mut host = DynamicEditorHost::load(Path::new(&lib_path)).expect("load live libengine_editor_ffi");
        assert_eq!(EngineHost::mode(&host), PlayMode::Stopped);
        host.set_mode(PlayMode::Playing).expect("enter playing");
        host.tick(1.0 / 60.0).expect("tick");
        host.step_frame().expect("step_frame");
        assert_eq!(EngineHost::mode(&host), PlayMode::Paused);

        let mut rgba = vec![0u8; 64 * 64 * 4];
        host.render_rgba(64, 64, &mut rgba).expect("render_rgba");
        let entities = host.list_entities_json().expect("list_entities_json");
        assert!(!entities.is_empty());
        let metrics = host.poll_metrics();
        assert!(metrics.frame_index >= 2);
        host.set_mode(PlayMode::Stopped).expect("return to edit");
    }

    #[test]
    fn auto_connect_falls_back_to_mock_host() {
        let (kind, mut host) = EngineHostFactory::auto_connect(None, None);
        if kind == EngineHostKind::Mock {
            assert_eq!(host.mode(), PlayMode::Stopped);
            assert!(host.exec_command("help").is_ok());
        }
    }

    #[test]
    fn mock_host_lifecycle_viewport_input_entities_and_console_round_trip() {
        let mut host = MockEngineHost::new();
        assert_eq!(host.mode(), PlayMode::Stopped);
        host.set_mode(PlayMode::Playing).expect("play");
        host.set_input(HostInputState { buttons_mask: 1, left_x: 1.0, left_y: -0.5, right_x: 0.0, right_y: 0.0 });
        host.tick(1.0 / 60.0).expect("tick");
        assert_eq!(host.poll_metrics().frame_index, 1);

        let mut rgba = vec![0u8; 64 * 64 * 4];
        host.render_rgba(64, 64, &mut rgba).expect("render");
        assert_eq!(rgba[3], 255);

        host.step_frame().expect("step");
        assert_eq!(host.mode(), PlayMode::Paused);
        assert_eq!(host.poll_metrics().frame_index, 2);

        let list = host.list_entities_json().expect("list");
        assert!(list.contains("Hero"));
        let hero_json = host.get_entity_json(2).expect("get hero");
        let mut hero: Value = serde_json::from_str(&hero_json).expect("parse");
        hero["hp"] = json!(999);
        host.set_entity_json(2, &hero.to_string()).expect("set hero");
        assert!(host.get_entity_json(2).expect("get updated").contains("999"));

        assert!(host.exec_command("spawn Boss").expect("spawn").contains("spawned entity 4"));
        assert_eq!(host.poll_metrics().entity_count, 4);
        assert!(host.exec_command("reload").expect("reload").contains("#1"));
        let mut drained = Vec::new();
        host.drain_logs(&mut drained);
        assert!(!drained.is_empty());

        host.set_mode(PlayMode::Stopped).expect("stop");
        assert_eq!(host.poll_metrics().frame_index, 0);
    }

    #[test]
    fn mock_host_live_edit_controls_round_trip() {
        let mut host = MockEngineHost::new();

        host.set_component_json(2, "Transform", r#"{"position":[7,8,9]}"#).expect("patch transform");
        assert!(host.get_entity_json(2).expect("hero").contains("Transform"));
        assert!(host.set_component_json(999, "Transform", "{}").is_err());
        assert!(host.set_component_json(2, "", "{}").is_err());
        assert!(host.set_component_json(2, "Transform", "[1,2]").is_err());

        let before = host.poll_metrics().hot_reload_count;
        assert!(host.reload_asset("../escape.png").is_err());
        host.reload_asset("textures/hero.png").expect("reload asset");
        host.reload_asset("*").expect("reload all");
        assert_eq!(host.poll_metrics().hot_reload_count, before + 2);

        assert!(host.trigger_feedback_cue("", 0.5, 50).is_err());
        assert!(host.trigger_feedback_cue("battle.hit", 1.5, 50).is_err());
        host.trigger_feedback_cue("battle.hit", 0.75, 120).expect("cue");

        let subs = host.list_subsystems_json().expect("subsystems");
        assert!(subs.contains("\"renderer\""));
        assert!(host.select_subsystem("missing", "null").is_err());
        assert!(host.select_subsystem("renderer", "bogus").is_err());
        host.select_subsystem("renderer", "sdl_gpu").expect("switch renderer");
        assert!(host.list_subsystems_json().expect("subsystems after").contains(r#""active":"sdl_gpu""#));

        let mut logs = Vec::new();
        host.drain_logs(&mut logs);
        assert!(logs.iter().any(|l| l.message.contains("battle.hit")));
        assert!(logs.iter().any(|l| l.message.contains("sdl_gpu")));
    }

    #[test]
    fn mock_host_runtime_control_domains_scene_and_scripts_round_trip() {
        assert_eq!(ENGINE_STATE_DOMAINS.len(), 12);
        let mut host = MockEngineHost::new();

        // All 12 state domains are readable and patchable.
        for domain in ENGINE_STATE_DOMAINS {
            let txt = host.get_state_json(domain).expect("get domain");
            assert!(txt.starts_with('{'), "domain {domain} should return JSON object");
        }
        host.set_state_json("party", r#"{"zenny":9999}"#).expect("patch party");
        assert!(host.get_state_json("party").expect("party").contains("9999"));
        host.set_state_json("atmosphere", r#"{"weather_kind":"rain","weather_intensity":0.8}"#).expect("patch atmo");
        assert!(host.set_state_json("missing", "{}").is_err());

        // Spawn, inspect, render, destroy.
        let sid = host.spawn_entity(r#"{"name":"Slime","kind":"enemy","x":12,"y":4}"#).expect("spawn");
        assert!(host.get_entity_json(sid).expect("get spawned").contains("Slime"));
        host.load_scene(r#"{"mode":"battle","scene":"test_battle","encounter_id":12}"#).expect("load battle");
        assert!(host.get_state_json("battle").expect("battle").contains("\"active\": true"));
        let mut rgba = vec![0u8; 64 * 64 * 4];
        host.render_rgba(64, 64, &mut rgba).expect("render battle");
        host.destroy_entity(sid).expect("destroy");
        assert!(host.destroy_entity(sid).is_err());

        // Time scale bounds and script execution.
        assert!(host.set_time_scale(0.1).is_err());
        assert!(host.set_time_scale(8.0).is_err());
        host.set_time_scale(2.0).expect("set 2x");
        assert!((host.time_scale() - 2.0).abs() < f64::EPSILON);

        let out = host.exec_script("--!strict\nprint(\"ok\")\nreturn 42").expect("exec script");
        assert!(out.contains("42"));
        assert!(host.exec_script("function broken(").is_err());
    }

    #[test]
    fn external_dev_host_syncs_layered_workspace() {
        let base = std::env::temp_dir().join(format!("bof3-studio-exthost-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let ws_dir = base.join("ws");
        let mods_dir = base.join("mods");
        let ws = Workspace::open_or_create(&ws_dir).expect("ws");
        let mut stack = LayerStack::default();
        stack.put_in_layer(&ws, "user", "textures/test.png", "texture", b"PNG", BTreeMap::new()).expect("put");
        stack.save_to_workspace(&ws).expect("save stack");

        let mut ext = ExternalDevProcessHost::new(PathBuf::from("nonexistent-dev-bin"), Vec::new(), ws_dir, mods_dir.clone(), PackOptions::assets_default("demo.ext", "Demo Ext", "1.0.0"));
        ext.hot_reload().expect("hot reload sync");
        assert_eq!(ext.poll_metrics().hot_reload_count, 1);
        assert!(mods_dir.join("demo.ext/textures/test.png").is_file());
        let _ = fs::remove_dir_all(&base);
    }
}
