// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Disc-relative paths and bytes for coverage checks.

use std::fs;
use std::path::{Component, Path};

use crate::{Error, Result};

/// One disc's files. Names use forward slashes and are relative to the disc root.
pub trait Source {
    /// Every file name once, in any order.
    fn files(&self) -> Result<Vec<String>>;

    /// The original bytes of a file in the inventory.
    fn read(&self, name: &str) -> Result<Vec<u8>>;
}

/// An extracted disc. Directory links do not extend its inventory.
pub struct Directory<'a>(pub &'a Path);

impl Source for Directory<'_> {
    fn files(&self) -> Result<Vec<String>> {
        let mut files = Vec::new();
        collect(self.0, "", &mut files)?;
        Ok(files)
    }

    fn read(&self, name: &str) -> Result<Vec<u8>> {
        if name.split('/').any(|part| !matches!(Path::new(part).components().next(), Some(Component::Normal(_))) || part.contains('\\')) {
            return Err(Error::Job(format!("invalid disc path {name}")));
        }
        fs::read(self.0.join(name)).map_err(|error| Error::Job(format!("{name}: {error}")))
    }
}

fn collect(dir: &Path, prefix: &str, paths: &mut Vec<String>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let leaf = entry.file_name().into_string().map_err(|_| Error::Job(format!("invalid disc path {}", entry.path().display())))?;
        let name = format!("{prefix}{leaf}");
        if kind.is_dir() {
            collect(&entry.path(), &format!("{name}/"), paths)?;
        } else if kind.is_file() {
            paths.push(name);
        }
    }
    Ok(())
}

/// Original ISO file inventory, independent of the extracted tree.
pub struct Disc {
    image: std::cell::RefCell<psx_cd::Image>,
    pub files: std::collections::BTreeMap<String, psx_cd::Entry>,
    pub audio_bytes: std::collections::BTreeMap<u8, u64>,
}

impl Disc {
    pub fn open(path: &Path) -> Result<Self> {
        use psx_cd::cue;
        use std::collections::BTreeMap;

        let mut image = psx_cd::Image::open(path)?;
        let mut files = BTreeMap::new();
        for entry in image.entries()?.into_iter().filter(|entry| !entry.is_directory) {
            let name = entry.path.to_string_lossy().replace('\\', "/");
            if files.insert(name.clone(), entry).is_some() {
                return Err(Error::Job(format!("duplicate disc file {name}")));
            }
        }
        let mut audio_bytes = BTreeMap::new();
        if let Some(sheet) = image.cue_sheet()? {
            for (position, track) in sheet.tracks.iter().enumerate().filter(|(_, track)| track.mode == cue::TrackMode::Audio) {
                let (start, end) = cue::audio_track_range(&sheet, position)?;
                audio_bytes.insert(track.number, (end - start) * cue::AUDIO_SECTOR_SIZE);
            }
        }
        Ok(Self { image: image.into(), files, audio_bytes })
    }
}

impl Source for Disc {
    fn files(&self) -> Result<Vec<String>> {
        Ok(self.files.keys().cloned().collect())
    }

    fn read(&self, name: &str) -> Result<Vec<u8>> {
        let entry = self.files.get(name).ok_or_else(|| Error::Job(format!("missing disc file {name}")))?;
        Ok(self.image.borrow_mut().read_file(entry)?)
    }
}
