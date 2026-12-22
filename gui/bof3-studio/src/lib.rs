//! The editor's model and modern studio pipeline, shared by `bof3-edit` and its tests.

#![forbid(unsafe_code)]

pub mod catalog;
#[doc(hidden)]
pub mod fixture;
pub mod pack;
pub mod preview;
pub mod project;
pub mod server;
pub mod spritesheet;
pub mod workflow;
pub mod workspace;
pub use bof3_catalog::schema;
