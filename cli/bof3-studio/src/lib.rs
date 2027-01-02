// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Thin re-export facade over `bof3-studio-core` shared by `bof3-edit` and its tests.

#![cfg_attr(not(feature = "editor-ffi"), forbid(unsafe_code))]

pub use bof3_studio_core::{Error, api, catalog, data_dir, engine_host, fixture, http as server, layers, media, pack, preview, project, save, save_v2, schema, spritesheet, workflow, workspace};
