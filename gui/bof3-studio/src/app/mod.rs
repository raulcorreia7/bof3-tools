//! The editor's state and what the user can do with it: open a project, pick an archive and an
//! entry, edit, undo, save, export, and drive Studio dock panels and the `EngineHost`.
//! `window` draws it.

mod engine_sync;
mod input;
mod project_io;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, FocusHandle, UniformListScrollHandle};

use crate::catalog::{Catalog, Mode};
use crate::edit::LineEdit;
use crate::engine_host::{EngineHost, EngineHostFactory, EngineHostKind};
use crate::media::{MediaEntry, MediaKind};
use crate::project::{ArchivePath, Loaded, Project};
use crate::save::{Bof3SaveSummary, MemoryCardReport};
use crate::save_v2::SaveV2InspectReport;
use crate::studio::{
    CommandHistory, CommandPalette, DataTablePatch, EnemyScaleSpec, LayerStack, LocalizationDoc, LuauTemplateKind, PbrGenParams, RenderOverridesDoc, StructuredEditorKind, StudioAssetCache,
    StudioWorker, SubstitutionRegistry, UnityWorkspaceState, WorkspacePreset, WorkspaceStateMachine,
};
use crate::view::{self, Entry, Tab, Views};
use crate::workspace::Workspace;

/// The project folder made next to the disc folder when none is named.
pub(crate) const PROJECT_FOLDER: &str = "bof3-project";
/// How often the window checks for a change it did not cause, such as a sound that ends.
const TICK: Duration = Duration::from_millis(100);
/// The buttons of the prompt about unsaved edits, and the positions of the two that go on.
pub(crate) const UNSAVED_ANSWERS: [&str; 3] = ["Save", "Discard", "Cancel"];
pub(crate) const SAVE_ANSWER: usize = 0;
pub(crate) const DISCARD_ANSWER: usize = 1;

/// A text field of the window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Field {
    Disc,
    Folder,
    ArchiveFilter,
    ConsoleInput,
    ScaffoldSlug,
    View(view::Field),
}

/// An open menu or chooser.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Menu {
    Project,
    Edit,
    Go,
    View(view::Menu),
}

/// Sub-tab shown inside the right-hand Studio dock panel.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum StudioToolTab {
    #[default]
    Editors,
    Modern,
    Pbr,
    Save,
    Media,
}

impl StudioToolTab {
    pub const ALL: [Self; 5] = [Self::Editors, Self::Modern, Self::Pbr, Self::Save, Self::Media];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Editors => "Editors",
            Self::Modern => "Modern",
            Self::Pbr => "PBR",
            Self::Save => "Save",
            Self::Media => "Media",
        }
    }
}

/// One line of the archive browser.
pub enum BrowserRow {
    Folder { name: String, open: bool },
    Archive { path: ArchivePath, edited: bool },
}

/// Cached inspection state for Studio panels (layers, editors, PBR, save card, disc media).
pub struct StudioPanelState {
    pub dock_open: bool,
    pub tool_tab: StudioToolTab,
    pub editor_kind: StructuredEditorKind,
    pub luau_kind: LuauTemplateKind,
    pub workspace: Option<Workspace>,
    pub layers: LayerStack,
    pub history: CommandHistory,
    pub scaffold_slug: String,
    pub render_doc: RenderOverridesDoc,
    pub table_patch: DataTablePatch,
    pub l10n_doc: LocalizationDoc,
    pub enemy_scale: EnemyScaleSpec,
    pub pbr_params: PbrGenParams,
    pub pbr_status: String,
    pub save_bytes: Option<Vec<u8>>,
    pub save_report: Option<MemoryCardReport>,
    pub save_slot: Option<Bof3SaveSummary>,
    pub selected_save_block: usize,
    pub media_entries: Vec<MediaEntry>,
    pub media_selected: Option<(String, MediaKind, String)>,
    pub substitutions: SubstitutionRegistry,
    pub asset_cache: StudioAssetCache,
    pub dev_sync_status: String,
    pub save_v2_bytes: Option<Vec<u8>>,
    pub save_v2_report: Option<SaveV2InspectReport>,
}

impl Default for StudioPanelState {
    fn default() -> Self {
        Self {
            dock_open: false,
            tool_tab: StudioToolTab::Editors,
            editor_kind: StructuredEditorKind::Lighting,
            luau_kind: LuauTemplateKind::HookOverride,
            workspace: None,
            layers: LayerStack::default(),
            history: CommandHistory::default(),
            scaffold_slug: "my_mod".into(),
            render_doc: RenderOverridesDoc::default(),
            table_patch: DataTablePatch::new("items"),
            l10n_doc: LocalizationDoc::default(),
            enemy_scale: EnemyScaleSpec::default(),
            pbr_params: PbrGenParams::default(),
            pbr_status: "Import or select an albedo PNG to generate _n, _orm, and _e maps.".into(),
            save_bytes: None,
            save_report: None,
            save_slot: None,
            selected_save_block: 1,
            media_entries: Vec::new(),
            media_selected: None,
            substitutions: SubstitutionRegistry::default(),
            asset_cache: StudioAssetCache::default(),
            dev_sync_status: "Ready to sync to dev/ overlay or export .pk4 v2.".into(),
            save_v2_bytes: None,
            save_v2_report: None,
        }
    }
}

pub struct Editor {
    pub project: Option<Project>,
    pub disc_field: String,
    pub folder_field: String,
    pub filter: String,
    pub archive: Option<Arc<Loaded>>,
    pub entry: Option<usize>,
    pub tab: Tab,
    pub views: Views,
    pub status: String,
    /// The field that has the keyboard, and its text.
    pub editing: Option<(Field, LineEdit)>,
    pub menu: Option<Menu>,
    /// The folders of the archive browser that are open.
    pub open_folders: HashSet<String>,
    /// Which tree the left panel shows.
    pub mode: Mode,
    /// The game catalog of the open project.
    pub catalog: Option<Catalog>,
    /// The keys of the catalog lines that are open.
    pub catalog_open: HashSet<String>,
    pub focus: FocusHandle,
    pub archive_scroll: UniformListScrollHandle,
    pub catalog_scroll: UniformListScrollHandle,
    pub entry_scroll: UniformListScrollHandle,
    pub preset_fsm: WorkspaceStateMachine,
    pub palette: CommandPalette,
    pub palette_open: bool,
    pub palette_query: LineEdit,
    pub palette_selected: usize,
    pub worker: StudioWorker,
    pub recent_job_status: String,
    pub engine_host_kind: EngineHostKind,
    pub engine_host: Box<dyn EngineHost>,
    pub unity: UnityWorkspaceState,
    pub console_input: String,
    pub studio: StudioPanelState,
}

impl Editor {
    pub fn new(disc: Option<PathBuf>, folder: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        let folder = folder.or_else(|| disc.as_ref().and_then(|disc| disc.parent()).map(|parent| parent.join(PROJECT_FOLDER)));
        let ws_root = folder.as_ref().map(|p| p.join("studio-workspace"));
        let mods_root = folder.as_ref().map(|p| p.join("mods"));
        let (engine_host_kind, engine_host) = EngineHostFactory::auto_connect(ws_root, mods_root);

        let mut editor = Self {
            project: None,
            disc_field: disc.as_ref().map(|path| path.display().to_string()).unwrap_or_default(),
            folder_field: folder.as_ref().map(|path| path.display().to_string()).unwrap_or_default(),
            filter: String::new(),
            archive: None,
            entry: None,
            tab: Tab::Info,
            views: Views::default(),
            status: format!("Open a standalone workspace or extracted disc folder (BIN/). Host: {}.", engine_host_kind.label()),
            editing: None,
            menu: None,
            open_folders: HashSet::new(),
            mode: Mode::Game,
            catalog: None,
            catalog_open: HashSet::new(),
            focus: cx.focus_handle(),
            archive_scroll: UniformListScrollHandle::new(),
            catalog_scroll: UniformListScrollHandle::new(),
            entry_scroll: UniformListScrollHandle::new(),
            preset_fsm: WorkspaceStateMachine::default(),
            palette: CommandPalette::new(),
            palette_open: false,
            palette_query: LineEdit::default(),
            palette_selected: 0,
            worker: StudioWorker::spawn(),
            recent_job_status: String::new(),
            engine_host_kind,
            engine_host,
            unity: UnityWorkspaceState::default(),
            console_input: String::new(),
            studio: StudioPanelState::default(),
        };
        let _ = editor.unity.refresh_hierarchy(editor.engine_host.as_ref());
        if disc.is_some() {
            editor.open();
        }

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let Ok(()) = this.update(cx, |editor, cx| {
                    let mut changed = editor.views.tick();
                    if editor.poll_engine_and_worker(TICK.as_secs_f64()) {
                        changed = true;
                    }
                    if changed {
                        cx.notify();
                    }
                }) else {
                    break;
                };
            }
        })
        .detach();
        editor
    }

    /// The entry the views show.
    pub fn current(&self) -> Option<Entry<'_>> {
        let (project, archive, index) = (self.project.as_ref()?, self.archive.as_deref()?, self.entry?);
        Some(Entry { project, archive, index })
    }

    /// Replaces the payload of the shown entry; undo, save and export see the change.
    pub fn set_payload(&mut self, bytes: Vec<u8>) {
        if let (Some(project), Some(archive), Some(index)) = (self.project.as_mut(), self.archive.as_deref(), self.entry)
            && project.payload(archive, index) != bytes.as_slice()
        {
            project.set(archive, index, bytes);
        }
    }

    /// Rewrites the payload of entry `index` of `archive` with `rewrite`. A prompt names the entry before it
    /// opens, so the change lands there even when the selection moved meanwhile.
    pub fn rewrite_entry(&mut self, archive: &ArchivePath, index: usize, rewrite: impl FnOnce(&[u8]) -> Result<Vec<u8>, String>) -> Result<(), String> {
        self.rewrite_entries(archive, &[index], |payloads| Ok(vec![rewrite(payloads[0])?]))
    }

    /// Rewrites the payloads of entries `indices` of `archive` with `rewrite`, as one undo step. `rewrite`
    /// gets the payloads in the order of `indices` and returns the new ones in the same order.
    pub fn rewrite_entries(&mut self, archive: &ArchivePath, indices: &[usize], rewrite: impl FnOnce(Vec<&[u8]>) -> Result<Vec<Vec<u8>>, String>) -> Result<(), String> {
        let project = self.project.as_mut().ok_or("no project is open")?;
        let loaded = project.load(archive)?;
        let payloads = indices.iter().map(|&index| project.payload(&loaded, index)).collect();
        let rewritten = rewrite(payloads)?;
        project.set_together(&loaded, indices.iter().copied().zip(rewritten).collect());
        Ok(())
    }

    pub fn is_entry_edited(&self) -> bool {
        let (Some(project), Some(archive), Some(index)) = (&self.project, &self.archive, self.entry) else {
            return false;
        };
        project.is_edited(&(archive.path.clone(), index))
    }

    pub fn revert_entry(&mut self) {
        if let (Some(project), Some(archive), Some(index)) = (self.project.as_mut(), &self.archive, self.entry) {
            project.revert(&(archive.path.clone(), index));
        }
    }

    /// Takes back the last step. An open field closes first, so its text cannot write the entry again.
    pub fn undo(&mut self) {
        self.stop_editing();
        if let Some(project) = self.project.as_mut() {
            project.undo();
        }
    }

    pub fn redo(&mut self) {
        self.stop_editing();
        if let Some(project) = self.project.as_mut() {
            project.redo();
        }
    }

    /// Starts an undo step that collects every change of the gesture or field that begins now.
    pub fn begin_step(&mut self) {
        if let Some(project) = self.project.as_mut() {
            project.begin_step();
        }
    }

    /// Ends the open undo step.
    pub fn end_step(&mut self) {
        if let Some(project) = self.project.as_mut() {
            project.end_step();
        }
    }

    pub fn set_preset(&mut self, preset: WorkspacePreset) {
        self.preset_fsm.transition_to(preset);
        self.unity.layout.apply_preset(preset);
        self.status = format!("Workspace: {} ({})", preset.label(), preset.description());
    }
}

#[cfg(all(test, feature = "gpui-test"))]
mod tests {
    use bof3_studio::fixture::{ARCHIVE, Disc, Entry as DiscEntry};
    use gpui::{Entity, Keystroke, TestAppContext, VisualTestContext};

    use super::*;
    use crate::engine_host::PlayMode;
    use crate::studio::ScaffoldKind;

    /// The bytes of the one entry the tests edit.
    const STORED: [u8; 4] = [1, 2, 3, 4];

    /// An editor on a one-entry disc, with that entry shown and its hex inspector's `u8` field open.
    fn editing<'a>(name: &str, cx: &'a mut TestAppContext) -> (Disc, Entity<Editor>, &'a mut VisualTestContext) {
        let disc = Disc::new(name, &[DiscEntry { file_type: 0, ram_ptr: 0, bytes: &STORED }]);
        let (disc_folder, project_folder) = (disc.disc(), disc.project());
        let (editor, cx) = cx.add_window_view(|_, cx| Editor::new(Some(disc_folder), Some(project_folder), cx));
        editor.update(cx, |editor, _| {
            editor.select_archive(&ArchivePath(ARCHIVE.into()));
            editor.select_entry(0);
            editor.start_editing(Field::View(view::Field::Inspector(0)), String::new());
        });
        (disc, editor, cx)
    }

    fn type_keys(editor: &Entity<Editor>, keys: &str, cx: &mut VisualTestContext) {
        editor.update(cx, |editor, cx| {
            for key in keys.split(' ') {
                let mut keystroke = Keystroke::parse(key).expect("a key");
                if key.chars().count() == 1 {
                    keystroke.key_char = Some(key.into());
                }
                editor.edit_key(&keystroke, cx);
            }
        });
    }

    fn first_byte(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> u8 {
        editor.read_with(cx, |editor, _| editor.current().expect("an entry").payload()[0])
    }

    #[gpui::test]
    fn a_typed_field_undoes_as_one_step(cx: &mut TestAppContext) {
        let (_disc, editor, cx) = editing("field-step", cx);
        type_keys(&editor, "1 2 7 enter", cx);
        assert_eq!(first_byte(&editor, cx), 127);

        editor.update(cx, |editor, _| editor.undo());
        assert_eq!(first_byte(&editor, cx), STORED[0]);
        assert!(editor.read_with(cx, |editor, _| !editor.project.as_ref().expect("a project").can_undo()));
    }

    #[gpui::test]
    fn unsaved_edits_keep_the_window_open(cx: &mut TestAppContext) {
        let (_disc, editor, cx) = editing("close", cx);
        assert!(editor.update_in(cx, |editor, window, cx| editor.should_close(window, cx)));

        type_keys(&editor, "5 enter", cx);
        assert!(!editor.update_in(cx, |editor, window, cx| editor.should_close(window, cx)));
    }

    #[gpui::test]
    fn command_palette_filters_and_switches_workspace_presets(cx: &mut TestAppContext) {
        let (_disc, editor, cx) = editing("palette", cx);
        editor.update(cx, |editor, cx| {
            let mut k = Keystroke::parse("ctrl-k").expect("ctrl-k");
            k.modifiers.control = true;
            k.key = "k".into();
            assert!(editor.shortcut(&k));
            assert!(editor.palette_open);
            let mut q = Keystroke::parse("s").expect("s");
            q.key_char = Some("sprite".into());
            editor.palette_key(&q, cx);
            let enter = Keystroke::parse("enter").expect("enter");
            editor.palette_key(&enter, cx);
            assert!(!editor.palette_open);
            assert_eq!(editor.preset_fsm.current(), WorkspacePreset::SpriteAnim);

            editor.play();
            assert_eq!(editor.engine_host.mode(), PlayMode::Playing);
            editor.step_frame();
            assert_eq!(editor.engine_host.mode(), PlayMode::Paused);
            assert!(editor.unity.metrics.frame_index >= 1);
            editor.run_console_command("spawn Boss");
            assert!(editor.unity.entities.len() >= 4);
            editor.stop_play();
            assert_eq!(editor.engine_host.mode(), PlayMode::Stopped);
        });
    }

    #[gpui::test]
    fn studio_panels_wire_layers_editors_pbr_scaffold_save_and_media(cx: &mut TestAppContext) {
        let (_disc, editor, cx) = editing("studio-wire", cx);
        editor.update(cx, |editor, _| {
            assert!(matches!(editor.engine_host_kind, EngineHostKind::Mock | EngineHostKind::DynamicFfi | EngineHostKind::ExternalProcess));
            editor.add_layer("hd_pass", "HD Pass");
            assert!(editor.studio.history.can_undo());
            editor.toggle_layer("hd_pass");
            editor.undo_layer_history();
            editor.redo_layer_history();
            editor.apply_atmosphere_preset("night");
            assert_eq!(editor.studio.render_doc.atmosphere.weather_kind, "clear");
            assert!(editor.studio.render_doc.atmosphere.fog_density > 0.0);
            editor.studio.scaffold_slug = "test_gpui_mod".into();
            editor.scaffold_current_item(ScaffoldKind::NewModPack);
            assert!(editor.status.contains("Scaffolded"));
            let card = bof3_studio::save::formatted_card();
            assert!(editor.inspect_save_card_bytes(card).contains("0 used"));
            let png = {
                let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 100, 50, 255]));
                let mut buf = Vec::new();
                img.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png).expect("encode png");
                buf
            };
            editor.generate_pbr_from_bytes("sample", &png);
            assert!(editor.studio.pbr_status.contains("Generated PBR"));
            editor.scan_disc_media();
            assert!(editor.status.contains("media file"));
        });
    }
}
