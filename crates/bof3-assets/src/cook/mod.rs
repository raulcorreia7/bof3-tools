// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Offline conversion of catalog assets to deterministic, named pack entries.

mod art;

use std::collections::BTreeMap;

pub use art::{Indexed, indexed, sprites, upload};
use serde::Serialize;

use crate::{Error, Result};

/// One catalog resource. File names are relative to the resource, independent of its source path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Cooked {
    pub id: String,
    pub files: BTreeMap<String, Vec<u8>>,
}

impl Cooked {
    fn new(id: &str) -> Result<Self> {
        if id.trim().is_empty() || id.contains(char::is_control) {
            return Err(Error::Job("expected a catalog id".into()));
        }
        Ok(Self { id: id.into(), files: BTreeMap::new() })
    }

    fn file(&self, name: &str) -> Result<&[u8]> {
        self.files.get(name).map(Vec::as_slice).ok_or_else(|| Error::Job(format!("{}: missing {name}", self.id)))
    }

    /// Check every entry against its versioned codec without rewriting unknown metadata.
    pub fn validate(&self) -> Result<()> {
        if self.files.is_empty() {
            return Err(Error::Job(format!("{}: empty asset", self.id)));
        }
        for (name, data) in &self.files {
            art::validate(self, name, data)?;
        }
        Ok(())
    }

    fn metadata(&mut self, name: &str, value: &impl Serialize) -> Result<()> {
        self.files.insert(name.into(), serde_json::to_vec(value).map_err(|error| Error::Job(format!("{}: {error}", self.id)))?);
        Ok(())
    }
}

fn decode<T: serde::de::DeserializeOwned>(data: &[u8]) -> Result<T> {
    serde_json::from_slice(data).map_err(|error| Error::Job(error.to_string()))
}
