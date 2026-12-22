//! Keyboard shortcuts, inline text editing, and the `Ctrl+K` Command Palette controller.

use gpui::{Context, KeyDownEvent, Keystroke, Window};

use super::{Editor, Field, StudioToolTab};
use crate::edit::{LineEdit, Outcome};
use crate::studio::{PaletteAction, RightPaneTab, WorkspacePreset};
use crate::view;

impl Editor {
    /// Gives `field` the keyboard, starting from `text`.
    pub fn start_editing(&mut self, field: Field, text: String) {
        self.stop_editing();
        self.menu = None;
        self.editing = Some((field, LineEdit::new(text)));
        self.begin_step();
    }

    /// Takes the keyboard from the open field, which ends its undo step.
    pub fn stop_editing(&mut self) {
        if self.editing.take().is_some() {
            self.end_step();
        }
    }

    pub fn toggle_palette(&mut self) {
        self.palette_open = !self.palette_open;
        if self.palette_open {
            self.stop_editing();
            self.menu = None;
            self.palette_query = LineEdit::default();
            self.palette_selected = 0;
        }
    }

    pub fn execute_palette_action(&mut self, action: PaletteAction) {
        self.palette_open = false;
        match action {
            PaletteAction::SwitchPreset(preset) => self.set_preset(preset),
            PaletteAction::Undo => self.undo(),
            PaletteAction::Redo => self.redo(),
            PaletteAction::SaveEdits => self.save(),
            PaletteAction::ExportPackPk4 => self.export(),
            PaletteAction::ExportPackDir => {
                self.status = "Use `bof3-edit pack-dir <WS> <OUT> <ID> <NAME>` to export unpacked schema=1 packs.".into();
            }
            PaletteAction::DevHotReloadSync => {
                self.status = "Use `bof3-edit sync <WS> <MODS_ROOT> <ID> <NAME>` for hot-reload sync.".into();
            }
            PaletteAction::OpenEditor(kind) => {
                self.set_preset(WorkspacePreset::DataL10n);
                self.studio.dock_open = true;
                self.unity.layout.right = RightPaneTab::StructuredEditors;
                self.studio.tool_tab = StudioToolTab::Editors;
                self.studio.editor_kind = kind;
                self.status = format!("Opened structured editor: {kind:?}");
            }
            PaletteAction::RunComfyWorkflow(task) => {
                self.set_preset(WorkspacePreset::PipelineExport);
                self.status = format!("Prepared ComfyUI workflow preset: {task:?}");
            }
            PaletteAction::RunChainnerTemplate(task) => {
                self.set_preset(WorkspacePreset::PipelineExport);
                self.status = format!("Prepared chaiNNer workflow preset: {task:?}");
            }
            PaletteAction::GeneratePbrMaps => {
                self.studio.dock_open = true;
                self.unity.layout.right = RightPaneTab::StructuredEditors;
                self.studio.tool_tab = StudioToolTab::Pbr;
                self.status = "Opened PBR map generator panel.".into();
            }
            PaletteAction::InspectSaveCard => {
                self.studio.dock_open = true;
                self.unity.layout.right = RightPaneTab::StructuredEditors;
                self.studio.tool_tab = StudioToolTab::Save;
                self.status = "Opened PS1 Memory Card inspector panel.".into();
            }
            PaletteAction::ScanDiscMedia => {
                self.studio.dock_open = true;
                self.unity.layout.right = RightPaneTab::StructuredEditors;
                self.studio.tool_tab = StudioToolTab::Media;
                self.scan_disc_media();
            }
            PaletteAction::ToggleStudioDock => {
                self.studio.dock_open = !self.studio.dock_open;
                self.status = if self.studio.dock_open { "Studio dock opened.".into() } else { "Studio dock closed.".into() };
            }
            PaletteAction::ScaffoldItem(kind) => {
                self.studio.dock_open = true;
                self.scaffold_current_item(kind);
            }
            PaletteAction::OpenStandaloneWorkspace => {
                self.open_standalone();
            }
            PaletteAction::RegisterModernReplacement => {
                self.studio.dock_open = true;
                self.unity.layout.right = RightPaneTab::Substitutions;
                self.studio.tool_tab = StudioToolTab::Modern;
                self.status = "Opened Modern Replacements panel.".into();
            }
            PaletteAction::SyncDevOverlay => {
                self.studio.dock_open = true;
                self.studio.tool_tab = StudioToolTab::Modern;
                self.sync_dev_overlay_action();
            }
            PaletteAction::ExportPackPk4V2 => {
                self.studio.dock_open = true;
                self.studio.tool_tab = StudioToolTab::Modern;
                self.export_pk4_v2_action();
            }
            PaletteAction::InspectSaveV2 => {
                self.studio.dock_open = true;
                self.studio.tool_tab = StudioToolTab::Modern;
                let msg = self.inspect_save_v2_bytes(crate::save_v2::demo_save_v2());
                self.status = msg;
            }
        }
    }

    pub(super) fn palette_key(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        if !self.palette_open {
            return false;
        }
        let filtered_len = self.palette.filter(&self.palette_query.text).len();
        match keystroke.key.as_str() {
            "escape" => {
                self.palette_open = false;
            }
            "up" if filtered_len > 0 => {
                self.palette_selected = self.palette_selected.saturating_sub(1);
            }
            "down" if filtered_len > 0 => {
                self.palette_selected = (self.palette_selected + 1).min(filtered_len - 1);
            }
            "enter" => {
                let action = self.palette.filter(&self.palette_query.text).get(self.palette_selected).map(|e| e.action);
                if let Some(action) = action {
                    self.execute_palette_action(action);
                } else {
                    self.palette_open = false;
                }
            }
            _ => {
                let pasted = cx.read_from_clipboard().and_then(|item| item.text());
                if self.palette_query.key(keystroke, false, pasted) == Outcome::Changed {
                    self.palette_selected = 0;
                }
            }
        }
        true
    }

    /// The key map: shortcuts, palette, then the field that has the keyboard, then the shown view.
    pub fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if self.shortcut(keystroke) || self.palette_key(keystroke, cx) || self.edit_key(keystroke, cx) || self.view_key(keystroke) {
            cx.stop_propagation();
            cx.notify();
        }
    }

    pub(super) fn shortcut(&mut self, keystroke: &Keystroke) -> bool {
        if keystroke.modifiers.alt
            && let Some(preset) = WorkspacePreset::from_shortcut(keystroke.key.as_str())
        {
            self.set_preset(preset);
            return true;
        }
        let command = keystroke.modifiers.control || keystroke.modifiers.platform;
        if !command {
            return false;
        }
        match keystroke.key.as_str() {
            "k" => self.toggle_palette(),
            "s" => self.save(),
            "e" => self.export(),
            "z" => self.undo(),
            "y" => self.redo(),
            _ => return false,
        }
        true
    }

    pub(super) fn edit_key(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        let Some((field, edit)) = self.editing.as_mut() else {
            if keystroke.key == "escape" && self.menu.take().is_some() {
                return true;
            }
            return false;
        };
        let field = *field;
        let multiline = matches!(field, Field::View(field) if field.is_multiline());
        let pasted = cx.read_from_clipboard().and_then(|item| item.text());

        match edit.key(keystroke, multiline, pasted) {
            Outcome::Kept => {}
            Outcome::Changed => {
                let text = edit.text.clone();
                self.field_changed(field, text);
            }
            Outcome::Submit => {
                let text = edit.text.clone();
                self.stop_editing();
                self.field_submitted(field, &text);
            }
            Outcome::Cancel => self.stop_editing(),
        }
        true
    }

    fn field_changed(&mut self, field: Field, text: String) {
        match field {
            Field::Disc => self.disc_field = text,
            Field::Folder => self.folder_field = text,
            Field::ArchiveFilter => self.filter = text,
            Field::ConsoleInput => self.console_input = text,
            Field::ScaffoldSlug => self.studio.scaffold_slug = text,
            Field::View(field) => {
                if let Some(message) = view::field_changed(self, field, &text) {
                    self.status = message;
                }
            }
        }
    }

    fn field_submitted(&mut self, field: Field, text: &str) {
        match field {
            Field::Disc | Field::Folder => self.open(),
            Field::ArchiveFilter | Field::ScaffoldSlug => {}
            Field::ConsoleInput => {
                let cmd = text.to_string();
                self.console_input.clear();
                self.run_console_command(&cmd);
            }
            Field::View(field) => {
                if let Some(message) = view::field_submitted(self, field, text) {
                    self.status = message;
                }
            }
        }
    }

    fn view_key(&mut self, keystroke: &Keystroke) -> bool {
        if self.current().is_none() {
            return false;
        }
        view::key(self, keystroke)
    }
}
