//! Project lifecycle, archive/catalog browsing, unsaved-edit prompts, and file dialogs.

use std::path::PathBuf;

use gpui::{Context, PathPromptOptions, PromptLevel, Window};

use super::{BrowserRow, DISCARD_ANSWER, Editor, Field, PROJECT_FOLDER, SAVE_ANSWER, UNSAVED_ANSWERS};
use crate::catalog::{self, Catalog, Mode};
use crate::project::{ArchivePath, Project};
use crate::schema;
use crate::studio::{LayerStack, SubstitutionRegistry};
use crate::view::{self, Tab};
use crate::workspace::Workspace;

impl Editor {
    pub fn open(&mut self) {
        let disc_trimmed = self.disc_field.trim();
        let disc = if disc_trimmed.is_empty() { None } else { Some(PathBuf::from(disc_trimmed)) };
        self.open_optional_project(disc.as_deref());
    }

    pub fn open_standalone(&mut self) {
        let folder_trimmed = self.folder_field.trim();
        if folder_trimmed.is_empty() {
            self.folder_field = PROJECT_FOLDER.into();
        }
        self.open_optional_project(None);
    }

    fn open_optional_project(&mut self, disc: Option<&std::path::Path>) {
        match Project::open_optional(disc, self.folder_field.trim().as_ref()) {
            Ok(mut project) => {
                if let Some(disc_dir) = project.disc.clone() {
                    self.status = format!("{} archives, {} saved edits. Disc files are read only; edits go to {}.", project.archives.len(), project.edit_count(), project.folder.display());
                    let _ = project.load(&ArchivePath(schema::GAME.into()));
                    self.mode = Mode::read(&project.folder);
                    self.catalog = match catalog::scan(&disc_dir, &project.archives) {
                        Ok(scanned) => Some(Catalog::build(&scanned)),
                        Err(error) => {
                            self.status = format!("The game catalog is not available: {error}");
                            None
                        }
                    };
                } else {
                    self.catalog = None;
                    self.status = format!("Standalone workspace ready at {} (no PS1 disc required).", project.folder.display());
                }
                self.catalog_open.clear();
                let ws_dir = project.folder.join("studio-workspace");
                if let Ok(ws) = Workspace::open_or_create(&ws_dir) {
                    if let Ok(stack) = LayerStack::load_from_workspace(&ws) {
                        self.studio.layers = stack;
                    }
                    if let Ok(subs) = SubstitutionRegistry::load_from_workspace(&ws) {
                        self.studio.substitutions = subs;
                    }
                    self.studio.workspace = Some(ws);
                }
                self.studio.asset_cache.clear();
                self.project = Some(project);
                self.archive = None;
                self.entry = None;
                self.scan_disc_media();
            }
            Err(error) => self.status = error,
        }
    }

    pub fn close(&mut self) {
        self.stop_editing();
        self.project = None;
        self.catalog = None;
        self.archive = None;
        self.entry = None;
        self.studio.workspace = None;
        self.studio.media_entries.clear();
        self.studio.media_selected = None;
    }

    pub fn select_archive(&mut self, path: &ArchivePath) {
        let Some(project) = self.project.as_mut() else { return };
        match project.load(path) {
            Ok(loaded) => {
                self.status = format!("{}: {} entries", path.0, loaded.entries().len());
                self.archive = Some(loaded);
                self.entry = None;
            }
            Err(error) => self.status = error,
        }
    }

    /// Selects entry `index` of the open archive, and keeps the tab when the entry has it.
    pub fn select_entry(&mut self, index: usize) {
        self.entry = Some(index);
        let Some(entry) = self.current() else { return };
        let tabs = view::tabs(&entry);
        if !tabs.contains(&self.tab) {
            self.tab = tabs.get(1).copied().unwrap_or(Tab::Info);
        }
    }

    /// Opens the game tables.
    pub fn go_to_game_tables(&mut self) {
        self.select_archive(&ArchivePath(schema::GAME.into()));
        if self.archive.is_some() {
            self.entry = Some(0);
            self.tab = Tab::Tables;
        }
    }

    /// Whether the project holds edits the project folder does not.
    pub fn has_unsaved_edits(&self) -> bool {
        self.project.as_ref().is_some_and(|project| project.is_dirty())
    }

    /// Runs `then` when no edit would be lost: at once when every edit is saved, otherwise after the user
    /// saves or discards them. Cancel, or a save that fails, leaves everything as it was.
    pub fn when_saved(&mut self, window: &mut Window, cx: &mut Context<Self>, then: fn(&mut Self, &mut Window, &mut Context<Self>)) {
        if !self.has_unsaved_edits() {
            then(self, window, cx);
            return;
        }
        let answer = window.prompt(PromptLevel::Warning, "Save the edits before closing?", Some("Discard drops every edit made since the last save."), &UNSAVED_ANSWERS, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(answer) = answer.await else { return };
            let _ = this.update_in(cx, |editor, window, cx| {
                match answer {
                    SAVE_ANSWER => {
                        editor.save();
                        if editor.has_unsaved_edits() {
                            return;
                        }
                    }
                    DISCARD_ANSWER => {}
                    _ => return,
                }
                then(editor, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether the window may close now. With unsaved edits it asks first, and closes itself after a save
    /// or a discard.
    pub fn should_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.has_unsaved_edits() {
            return true;
        }
        self.when_saved(window, cx, |_, window, _| window.remove_window());
        false
    }

    pub fn save(&mut self) {
        if let Some(project) = self.project.as_mut() {
            self.status = match project.save() {
                Ok(count) => format!("Saved {count} edited entries to {}", project.folder.join("edits").display()),
                Err(error) => format!("Save failed: {error}"),
            };
        }
    }

    pub fn export(&mut self) {
        if let Some(project) = self.project.as_mut() {
            self.status = match project.export() {
                Ok(files) if files.is_empty() => "Nothing to export: no entry is edited.".into(),
                Ok(files) => format!("Rebuilt and verified {} archives in {}", files.len(), project.folder.join("disc").display()),
                Err(error) => format!("Export failed: {error}"),
            };
        }
    }

    /// The archive browser's lines: folders, and the archives of each open folder. A filter opens
    /// every folder that has a match.
    pub fn browser_rows(&self) -> Vec<BrowserRow> {
        let Some(project) = self.project.as_ref() else { return Vec::new() };
        let filter = self.filter.to_ascii_uppercase();
        let mut rows = Vec::new();
        let mut folder = "";
        let mut open = true;

        for path in project.archives.iter().filter(|path| path.0.to_ascii_uppercase().contains(&filter)) {
            let (parent, _) = path.split();
            if parent != folder {
                folder = parent;
                open = !filter.is_empty() || self.open_folders.contains(parent);
                rows.push(BrowserRow::Folder { name: parent.to_string(), open });
            }
            if open {
                rows.push(BrowserRow::Archive { path: path.clone(), edited: project.archive_is_edited(path) });
            }
        }
        rows
    }

    /// The lines of the game catalog under the panel's filter.
    pub fn catalog_lines(&self) -> Vec<catalog::Line> {
        self.catalog.as_ref().map_or_else(Vec::new, |catalog| catalog.lines(&self.filter, &self.catalog_open))
    }

    /// Opens or shuts a catalog line.
    pub fn toggle_catalog(&mut self, key: &str) {
        if !self.catalog_open.remove(key) {
            self.catalog_open.insert(key.to_string());
        }
    }

    /// Switches the panel between the disc tree and the game catalog, and remembers the choice.
    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
        if let Some(project) = self.project.as_ref() {
            mode.write(&project.folder);
        }
    }

    /// Selects the entry a catalog line names, or only its archive when the line is an archive.
    pub fn select_catalog(&mut self, archive: &ArchivePath, entry: Option<usize>) {
        if self.archive.as_ref().map(|loaded| &loaded.path) != Some(archive) {
            self.select_archive(archive);
        }
        if let Some(entry) = entry.filter(|_| self.archive.is_some()) {
            self.select_entry(entry);
        }
    }

    pub fn toggle_folder(&mut self, name: &str) {
        if !self.open_folders.remove(name) {
            self.open_folders.insert(name.to_string());
        }
    }

    /// Asks for a folder and puts it in `field`. The disc folder also names a project folder next
    /// to it when none is set.
    pub fn browse(&mut self, field: Field, cx: &mut Context<Self>) {
        let prompt = match field {
            Field::Disc => "Extracted disc folder",
            _ => "Project folder for edits",
        };
        let picked = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(prompt.into()) });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(folder) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |editor, cx| {
                if field == Field::Disc {
                    if editor.folder_field.is_empty()
                        && let Some(parent) = folder.parent()
                    {
                        editor.folder_field = parent.join(PROJECT_FOLDER).display().to_string();
                    }
                    editor.disc_field = folder.display().to_string();
                } else {
                    editor.folder_field = folder.display().to_string();
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks where to save `name` and writes `bytes` there. The status line reports the result.
    pub fn save_file(&mut self, name: String, bytes: Result<Vec<u8>, String>, cx: &mut Context<Self>) {
        let bytes = match bytes {
            Ok(bytes) => bytes,
            Err(error) => {
                self.status = error;
                return;
            }
        };
        let folder = self.project.as_ref().map_or_else(|| PathBuf::from("."), |project| project.folder.clone());
        let picked = cx.prompt_for_new_path(&folder, Some(&name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = picked.await else { return };
            let status = match std::fs::write(&path, bytes) {
                Ok(()) => format!("Wrote {}", path.display()),
                Err(error) => format!("{}: {error}", path.display()),
            };
            let _ = this.update(cx, |editor, cx| {
                editor.status = status;
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks for a file and hands its bytes to `then`. The status line shows what `then` returns, or why the
    /// file cannot be read.
    pub fn open_file(&mut self, prompt: &'static str, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Vec<u8>) -> String + 'static) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(prompt.into()) });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let read = std::fs::read(&path).map_err(|error| format!("{}: {error}", path.display()));
            let _ = this.update(cx, |editor, cx| {
                editor.status = match read {
                    Ok(bytes) => then(editor, bytes),
                    Err(error) => error,
                };
                cx.notify();
            });
        })
        .detach();
    }
}
