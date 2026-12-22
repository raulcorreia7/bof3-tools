// SPDX-License-Identifier: MIT
//! The entry point: a source, its catalog, and players for its items.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use emi::{Archive as EmiArchive, TYPE_SEP, TYPE_VAB_BODY, TYPE_VAB_HEADER};
use psx_formats::sep::Package;
use psx_formats::vab::Bank as VabBank;

use crate::catalog::{Catalog, Item, MediaType, Naming, NoNaming};
use crate::driver::{MusicEngine, SampleEngine};
use crate::error::{Error, Result};
use crate::player::{Player, XaStream};
use crate::source::Source;
use crate::spu::ReverbModel;
use crate::{emi_error, emi_find};

/// Per-player settings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct PlayerOptions {
    /// Reverb delay-line timing for music and samples. The default is the
    /// hardware timing; [`ReverbModel::Legacy`] reproduces bof3player 0.x renders.
    pub reverb: ReverbModel,
}

/// A game's audio: its [`Source`] and the [`Catalog`] built from it.
///
/// `Library` is `Send + Sync`; any number of [`Player`]s may be created from
/// it, each used from one thread at a time.
pub struct Library<'a> {
    source: Box<dyn Source + 'a>,
    catalog: Catalog,
}

impl core::fmt::Debug for Library<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Library").field("source", &self.source.describe()).field("items", &self.catalog.len()).finish()
    }
}

impl<'a> Library<'a> {
    /// Scan `source` and build the catalog with ids and archive names only.
    pub fn open(source: impl Source + 'a) -> Result<Self> {
        Self::open_with(source, &NoNaming)
    }

    /// Scan `source` and build the catalog with `naming`.
    ///
    /// Pass [`NoNaming`] for ids and archive names
    /// only, or an implementation of [`Naming`] with the embedder's own tables.
    pub fn open_with(source: impl Source + 'a, naming: &dyn Naming) -> Result<Self> {
        let source: Box<dyn Source + 'a> = Box::new(source);
        let catalog = Catalog::build(source.as_ref(), naming)?;
        Ok(Self { source, catalog })
    }

    /// The items of this library.
    #[must_use]
    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// Create a player positioned at the start of `item`.
    pub fn player(&self, item: &Item) -> Result<Player<'_>> {
        self.player_with(item, PlayerOptions::default())
    }

    /// Create a player with explicit [`PlayerOptions`].
    pub fn player_with(&self, item: &Item, options: PlayerOptions) -> Result<Player<'_>> {
        if !item.playable {
            return Err(Error::State(format!("{} carries no audio - {}", item.id, item.detail)));
        }
        match item.media_type {
            MediaType::Music => {
                let blob = self.source.open(&item.path)?;
                let engine = MusicEngine::new(&blob.bytes()?, item.index, options.reverb)?;
                Ok(Player::new(engine))
            }
            MediaType::Sample => {
                let blob = self.source.open(&item.path)?;
                let engine = SampleEngine::new(&blob.bytes()?, item.bank as usize, item.sub_index, options.reverb)?;
                Ok(Player::new(engine))
            }
            MediaType::Bank => Err(Error::Unsupported(String::from("bank audition is not available; play its samples or music"))),
            MediaType::Xa => {
                let blob = self.source.open(&item.path)?;
                let stream = XaStream { channel: item.index as u8, first_sector: item.sub_index, sector_count: item.sectors, duration: item.duration.unwrap_or(0.0) };
                Ok(Player::xa(blob, stream)?)
            }
            MediaType::Cdda => {
                let blob = self.source.open(&item.path)?;
                let raw = item.path.to_ascii_lowercase().ends_with(".raw");
                Ok(Player::cdda(blob, raw)?)
            }
        }
    }

    /// Create an owned `'static` player with explicit [`PlayerOptions`].
    pub fn player_owned(&self, item: &Item, options: PlayerOptions) -> Result<Player<'static>> {
        if !item.playable {
            return Err(Error::State(format!("{} carries no audio - {}", item.id, item.detail)));
        }
        match item.media_type {
            MediaType::Music => {
                let blob = self.source.open(&item.path)?;
                let engine = MusicEngine::new(&blob.bytes()?, item.index, options.reverb)?;
                Ok(Player::new(engine))
            }
            MediaType::Sample => {
                let blob = self.source.open(&item.path)?;
                let engine = SampleEngine::new(&blob.bytes()?, item.bank as usize, item.sub_index, options.reverb)?;
                Ok(Player::new(engine))
            }
            MediaType::Bank => Err(Error::Unsupported(String::from("bank audition is not available; play its samples or music"))),
            MediaType::Xa => {
                let blob = self.source.open_owned(&item.path)?;
                let stream = XaStream { channel: item.index as u8, first_sector: item.sub_index, sector_count: item.sectors, duration: item.duration.unwrap_or(0.0) };
                Ok(Player::xa(blob, stream)?)
            }
            MediaType::Cdda => {
                let blob = self.source.open_owned(&item.path)?;
                let raw = item.path.to_ascii_lowercase().ends_with(".raw");
                Ok(Player::cdda(blob, raw)?)
            }
        }
    }

    /// A music item's sequence as a Standard MIDI File.
    pub fn export_midi(&self, item: &Item) -> Result<Vec<u8>> {
        if item.media_type != MediaType::Music {
            return Err(Error::invalid(format!("{} is not a music item", item.id)));
        }
        let blob = self.source.open(&item.path)?;
        let bytes = blob.bytes()?;
        let emi = EmiArchive::parse(&bytes).map_err(emi_error)?;
        Ok(Package::parse(emi_find(&emi, &bytes, TYPE_SEP, 0)?)?.to_midi(item.index as usize)?)
    }

    /// The raw ADPCM blocks of a sample item (the body of a `.VAG` without its header).
    pub fn export_vag(&self, item: &Item) -> Result<Vec<u8>> {
        if item.media_type != MediaType::Sample {
            return Err(Error::invalid(format!("{} is not a sample item", item.id)));
        }
        let blob = self.source.open(&item.path)?;
        let bytes = blob.bytes()?;
        let emi = EmiArchive::parse(&bytes).map_err(emi_error)?;
        let body = emi_find(&emi, &bytes, TYPE_VAB_BODY, item.bank as usize)?;
        let vab = VabBank::parse(emi_find(&emi, &bytes, TYPE_VAB_HEADER, item.bank as usize)?, body)?;
        Ok(vab.vag_bytes(body, item.sub_index)?.to_vec())
    }

    /// The sequence package of a music item: the bytes the disc stores, the
    /// `.seq` file.
    pub fn export_sequence(&self, item: &Item) -> Result<Vec<u8>> {
        if item.media_type != MediaType::Music {
            return Err(Error::invalid(format!("{} is not a music item", item.id)));
        }
        let blob = self.source.open(&item.path)?;
        let bytes = blob.bytes()?;
        let emi = EmiArchive::parse(&bytes).map_err(emi_error)?;
        Ok(emi_find(&emi, &bytes, TYPE_SEP, 0)?.to_vec())
    }

    /// The whole sound bank of a bank item: the `.vh` header followed by the
    /// `.vb` body, which is the standard VAB file.
    pub fn export_bank(&self, item: &Item) -> Result<Vec<u8>> {
        if item.media_type != MediaType::Bank {
            return Err(Error::invalid(format!("{} is not a bank item", item.id)));
        }
        let blob = self.source.open(&item.path)?;
        let bytes = blob.bytes()?;
        let emi = EmiArchive::parse(&bytes).map_err(emi_error)?;
        let mut bank = emi_find(&emi, &bytes, TYPE_VAB_HEADER, item.bank as usize)?.to_vec();
        bank.extend_from_slice(emi_find(&emi, &bytes, TYPE_VAB_BODY, item.bank as usize)?);
        Ok(bank)
    }
}
