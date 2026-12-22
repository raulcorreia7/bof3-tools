//! A project: a read-only disc folder, and a separate project folder that holds the edits and the
//! rebuilt archives.

use std::collections::BTreeMap;
use std::fs;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use bof3_catalog::archive::{ArchivePath, Key, Loaded};
pub use bof3_catalog::edits::Edits;

pub struct Project {
    pub disc: Option<PathBuf>,
    pub folder: PathBuf,
    pub archives: Vec<ArchivePath>,
    archives_indexed: bool,
    edits: Edits,
    cache: BTreeMap<ArchivePath, Arc<Loaded>>,
    cached_substitutions: Option<crate::studio::substitutions::SubstitutionRegistry>,
}

impl Deref for Project {
    type Target = Edits;

    fn deref(&self) -> &Edits {
        &self.edits
    }
}

impl DerefMut for Project {
    fn deref_mut(&mut self) -> &mut Edits {
        &mut self.edits
    }
}

impl Project {
    /// Opens a disc folder (the one that holds `BIN/`) with a project folder for the edits. The two
    /// folders must not contain each other, so nothing the project writes can land on a disc file.
    pub fn open(disc: &Path, folder: &Path) -> Result<Self, String> {
        Self::open_optional(Some(disc), folder)
    }

    /// Opens a standalone disc-free Studio project folder with zero PS1 `.EMI` disc required.
    pub fn open_standalone(folder: &Path) -> Result<Self, String> {
        Self::open_optional(None, folder)
    }

    /// Opens a project either in standalone mode (`disc = None`) or with an optional retail disc
    /// overlay (`disc = Some(path)`). Disc indexing is skipped completely in standalone mode.
    pub fn open_optional(disc: Option<&Path>, folder: &Path) -> Result<Self, String> {
        fs::create_dir_all(folder).map_err(|error| format!("project folder {}: {error}", folder.display()))?;
        let folder = folder.canonicalize().map_err(|error| format!("project folder: {error}"))?;
        let (disc, archives, archives_indexed) = match disc {
            Some(disc_path) => {
                let disc = disc_path.canonicalize().map_err(|error| format!("disc folder {}: {error}", disc_path.display()))?;
                if folder.starts_with(&disc) || disc.starts_with(&folder) {
                    return Err("the project folder must be outside the disc folder, and the other way round".into());
                }
                let mut archives = Vec::new();
                collect_archives(&disc, &disc, &mut archives);
                if archives.is_empty() {
                    return Err(format!("no .EMI archives under {}", disc.display()));
                }
                archives.sort();
                (Some(disc), archives, true)
            }
            None => (None, Vec::new(), true),
        };
        let mut project = Self { disc, folder, archives, archives_indexed, edits: Edits::default(), cache: BTreeMap::new(), cached_substitutions: None };
        project.load_edits();
        Ok(project)
    }

    /// Opens a disc-backed project with lazy archive indexing (zero upfront directory walk).
    pub fn open_lazy(disc: &Path, folder: &Path) -> Result<Self, String> {
        let disc = disc.canonicalize().map_err(|error| format!("disc folder {}: {error}", disc.display()))?;
        fs::create_dir_all(folder).map_err(|error| format!("project folder {}: {error}", folder.display()))?;
        let folder = folder.canonicalize().map_err(|error| format!("project folder: {error}"))?;
        if folder.starts_with(&disc) || disc.starts_with(&folder) {
            return Err("the project folder must be outside the disc folder, and the other way round".into());
        }
        Ok(Self { disc: Some(disc), folder, archives: Vec::new(), archives_indexed: false, edits: Edits::default(), cache: BTreeMap::new(), cached_substitutions: None })
    }

    /// Lazily indexes `.EMI` archives once when a retail disc is attached.
    pub fn ensure_archives_indexed(&mut self) -> Result<&[ArchivePath], String> {
        if !self.archives_indexed {
            if let Some(disc) = &self.disc {
                let mut archives = Vec::new();
                collect_archives(disc, disc, &mut archives);
                archives.sort();
                self.archives = archives;
                self.load_edits();
            }
            self.archives_indexed = true;
        }
        Ok(&self.archives)
    }

    /// Returns `true` when opened without a retail PS1 disc folder.
    pub fn is_standalone(&self) -> bool {
        self.disc.is_none()
    }

    /// Returns `"standalone"` or `"retail_disc"`.
    pub fn mode_label(&self) -> &'static str {
        if self.is_standalone() { "standalone" } else { "retail_disc" }
    }

    /// Returns the cached modern substitution registry, loading from disk once if needed.
    pub fn substitutions(&mut self) -> Result<&crate::studio::substitutions::SubstitutionRegistry, String> {
        if self.cached_substitutions.is_none() {
            let ws_dir = self.folder.join("studio-workspace");
            let reg = if ws_dir.join(crate::studio::substitutions::SUBSTITUTIONS_FILE).exists() {
                let ws = crate::workspace::Workspace::open_or_create(&ws_dir)?;
                crate::studio::substitutions::SubstitutionRegistry::load_from_workspace(&ws)?
            } else {
                crate::studio::substitutions::SubstitutionRegistry::default()
            };
            self.cached_substitutions = Some(reg);
        }
        Ok(self.cached_substitutions.as_ref().expect("populated"))
    }

    /// Clears the cached substitution manifest so the next read reloads from disk.
    pub fn invalidate_substitutions_cache(&mut self) {
        self.cached_substitutions = None;
    }

    /// Reads an archive from the disc, once.
    pub fn load(&mut self, path: &ArchivePath) -> Result<Arc<Loaded>, String> {
        if let Some(loaded) = self.cache.get(path) {
            return Ok(loaded.clone());
        }
        let disc = self.disc.as_ref().ok_or_else(|| "standalone workspace has no retail PS1 disc attached".to_string())?;
        let bytes = fs::read(disc.join(&path.0)).map_err(|error| format!("{}: {error}", path.0))?;
        let loaded = Arc::new(Loaded::parse(path.clone(), bytes).map_err(|error| format!("{}: {error}", path.0))?);
        self.cache.insert(path.clone(), loaded.clone());
        Ok(loaded)
    }

    /// An archive that [`Project::load`] has read already.
    pub fn loaded(&self, path: &ArchivePath) -> Option<&Loaded> {
        self.cache.get(path).map(Arc::as_ref)
    }

    fn edits_folder(&self) -> PathBuf {
        self.folder.join("edits")
    }

    fn edit_file(&self, (archive, index): &Key) -> PathBuf {
        self.edits_folder().join(&archive.0).join(format!("{index}.bin"))
    }

    fn load_file(&self, (archive, index): &Key) -> PathBuf {
        self.edits_folder().join(&archive.0).join(format!("{index}.load"))
    }

    fn load_edits(&mut self) {
        let (mut payloads, mut loads) = (BTreeMap::new(), BTreeMap::new());
        for archive in &self.archives {
            let folder = self.edits_folder().join(&archive.0);
            let Ok(files) = fs::read_dir(&folder) else { continue };
            for file in files.flatten() {
                let path = file.path();
                let index = path.file_stem().and_then(|stem| stem.to_str()).and_then(|stem| stem.parse().ok());
                let Some(index) = index else { continue };
                match path.extension().and_then(|extension| extension.to_str()) {
                    Some("bin") => {
                        if let Ok(bytes) = fs::read(&path) {
                            payloads.insert((archive.clone(), index), bytes);
                        }
                    }
                    Some("load") => {
                        let load = fs::read_to_string(&path).ok().and_then(|text| u32::from_str_radix(text.trim().trim_start_matches("0x"), 16).ok());
                        if let Some(load) = load {
                            loads.insert((archive.clone(), index), load);
                        }
                    }
                    _ => {}
                }
            }
        }
        self.edits.restore(payloads, loads);
    }

    fn validate(&self) -> Result<(), String> {
        use bof3_formats::game_tables::{GameTables, SHOP_SLOTS};

        let key = (ArchivePath(crate::schema::GAME.into()), 0);
        let Some(payload) = self.payloads().get(&key) else { return Ok(()) };
        let tables = GameTables::parse(payload).map_err(|error| format!("GAME.EMI entry 0: {error}"))?;
        let limits = [tables.items.len(), tables.weapons.len(), tables.armor.len(), tables.accessories.len(), tables.vital_items.len()];
        for (row, shop) in tables.shops.iter().enumerate() {
            let Some(stock) = shop.slots.get(..usize::from(shop.count)) else {
                return Err(format!("shops row {row}: {} items, legacy limit {SHOP_SLOTS}", shop.count));
            };
            for (slot, item) in stock.iter().enumerate() {
                if limits.get(usize::from(item.item_type)).is_none_or(|&limit| usize::from(item.item_index) >= limit) {
                    return Err(format!("shops row {row} slot {slot}: unknown item {}:{}", item.item_type, item.item_index));
                }
            }
        }
        Ok(())
    }

    /// Writes every edit to the project folder and removes the files of dropped edits.
    pub fn save(&mut self) -> Result<usize, String> {
        self.validate()?;
        let (payloads, loads) = self.edits.dropped();
        for key in &payloads {
            let _ = fs::remove_file(self.edit_file(key));
        }
        for key in &loads {
            let _ = fs::remove_file(self.load_file(key));
        }
        for (key, bytes) in self.edits.payloads() {
            write_file(&self.edit_file(key), bytes)?;
        }
        for (key, load_arg) in self.edits.loads() {
            write_file(&self.load_file(key), format!("{load_arg:#010x}\n").as_bytes())?;
        }
        self.edits.mark_saved();
        Ok(self.edits.edit_count())
    }

    /// Rebuilds every edited archive into `disc/` in the project folder, and checks that each rebuilt
    /// archive reads back with the edited payloads and the disc's other payloads.
    pub fn export(&mut self) -> Result<Vec<PathBuf>, String> {
        self.validate()?;
        let mut written = Vec::new();
        for plan in self.edits.plan() {
            let loaded = self.load(&plan.archive)?;
            let file = self.folder.join("disc").join(&plan.archive.0);
            write_file(&file, &plan.rebuild(&loaded)?)?;
            written.push(file);
        }
        Ok(written)
    }
}

/// Writes `bytes` to `file`, making its folder first.
fn write_file(file: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    fs::write(file, bytes).map_err(|error| format!("{}: {error}", file.display()))
}

fn collect_archives(root: &Path, folder: &Path, archives: &mut Vec<ArchivePath>) {
    let Ok(entries) = fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_archives(root, &path, archives);
        } else if path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("emi"))
            && let Ok(relative) = path.strip_prefix(root)
        {
            let parts: Vec<_> = relative.components().map(|part| part.as_os_str().to_string_lossy()).collect();
            archives.push(ArchivePath(parts.join("/")));
        }
    }
}

#[cfg(test)]
mod tests {
    use bof3_emi::Archive;

    use super::*;
    use crate::fixture::{ARCHIVE, Disc, Entry};

    /// A disc of two type-0 entries, opened as a project with its archive loaded.
    fn open(name: &str) -> (Disc, Project, Arc<Loaded>) {
        let entries = [b"first".as_slice(), b"second".as_slice()].map(|bytes| Entry { file_type: 0, ram_ptr: 0, bytes });
        let disc = Disc::new(name, &entries);
        let mut project = Project::open(&disc.disc(), &disc.project()).expect("project opens");
        let loaded = project.load(&ArchivePath(ARCHIVE.into())).expect("archive loads");
        (disc, project, loaded)
    }

    #[test]
    fn a_placement_undoes_saves_and_rebuilds() {
        let disc = Disc::new("placement", &[Entry { file_type: 3, ram_ptr: 0x1608_0100, bytes: b"texture" }, Entry { file_type: 0, ram_ptr: 0x8003_3800, bytes: b"bank" }]);
        let mut project = Project::open(&disc.disc(), &disc.project()).expect("project opens");
        let loaded = project.load(&ArchivePath(ARCHIVE.into())).expect("archive loads");
        assert_eq!(project.load_arg(&loaded, 0), 0x1608_0100);

        project.set_load_arg(&loaded, 0, 0x0204_0100);
        assert_eq!(project.load_arg(&loaded, 0), 0x0204_0100);
        assert_eq!(project.entries_of(&loaded)[0].ram_ptr, 0x0204_0100);
        assert_eq!(loaded.entries()[0].ram_ptr, 0x1608_0100, "the disc's table is untouched");
        assert!(project.is_edited(&(loaded.path.clone(), 0)) && project.is_dirty());
        let rebuilt = project.current_archive(&loaded).expect("rebuilds");
        let table = Archive::parse(&rebuilt).expect("parses");
        assert_eq!((table.entries()[0].ram_ptr, table.entries()[1].ram_ptr), (0x0204_0100, 0x8003_3800));

        project.save().expect("saves");
        assert!(!project.is_dirty());
        let mut again = Project::open(&disc.disc(), &disc.project()).expect("reopens");
        let loaded = again.load(&ArchivePath(ARCHIVE.into())).expect("loads");
        assert_eq!(again.load_arg(&loaded, 0), 0x0204_0100);
        assert_eq!(again.export().expect("exports").len(), 1);

        again.set_load_arg(&loaded, 0, 0x0306_0100);
        again.undo();
        assert_eq!(again.load_arg(&loaded, 0), 0x0204_0100);
        again.redo();
        assert_eq!(again.load_arg(&loaded, 0), 0x0306_0100);
        again.set_load_arg(&loaded, 0, 0x1608_0100);
        assert!(!again.is_edited(&(loaded.path.clone(), 0)), "the disc's value drops the placement");
        assert!(again.is_dirty(), "the saved file is still to be removed");
        again.save().expect("saves");
        assert!(!again.export().is_ok_and(|written| !written.is_empty()));
    }

    #[test]
    fn two_entries_set_together_undo_as_one_step() {
        let (_disc, mut project, loaded) = open("together");

        project.set_together(&loaded, vec![(0, b"FIRST".to_vec()), (1, b"SECOND".to_vec())]);
        assert_eq!(project.payload(&loaded, 1), b"SECOND");

        project.undo();
        assert_eq!((project.payload(&loaded, 0), project.payload(&loaded, 1)), (&b"first"[..], &b"second"[..]));
        assert!(!project.can_undo());

        project.redo();
        assert_eq!((project.payload(&loaded, 0), project.payload(&loaded, 1)), (&b"FIRST"[..], &b"SECOND"[..]));
    }

    #[test]
    fn standalone_project_opens_without_disc_and_caches_substitutions() {
        let dir = std::env::temp_dir().join(format!("bof3-studio-standalone-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut project = Project::open_standalone(&dir).expect("standalone opens");
        assert!(project.is_standalone());
        assert_eq!(project.mode_label(), "standalone");
        assert!(project.archives.is_empty());
        assert!(project.load(&ArchivePath(ARCHIVE.into())).is_err());
        assert_eq!(project.substitutions().expect("cached subs").entries.len(), 0);
        let opt = Project::open_optional(None, &dir).expect("open optional none");
        assert!(opt.is_standalone());
        assert_eq!(project.export().expect("no disc export"), Vec::<PathBuf>::new());
        let _ = fs::remove_dir_all(&dir);
    }
}
