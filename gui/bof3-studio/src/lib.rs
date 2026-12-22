//! The editor's model and modern studio pipeline, shared by `bof3-edit` and its tests.

#![cfg_attr(not(feature = "editor-ffi"), forbid(unsafe_code))]

pub mod catalog;
pub mod engine_host;
#[doc(hidden)]
pub mod fixture;
pub mod media;
pub mod pack;
pub mod preview;
pub mod project;
pub mod save;
pub mod save_v2;
pub mod server;
pub mod spritesheet;
pub mod studio;
pub mod workflow;
pub mod workspace;
pub use bof3_catalog::schema;
