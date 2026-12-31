//! Headless Studio domain engine, non-destructive workspace, transport-agnostic API,
//! and optional Axum HTTP/WebSocket router for Breath of Fire III.

#![cfg_attr(not(feature = "editor-ffi"), forbid(unsafe_code))]

pub mod api;
pub mod catalog;
pub mod data_dir;
pub mod engine_host;
#[doc(hidden)]
pub mod fixture;
#[cfg(feature = "http")]
pub mod http;
pub mod media;
pub mod pack;
pub mod preview;
pub mod project;
pub mod save;
pub mod save_v2;
pub mod spritesheet;
pub mod studio;
pub mod workflow;
pub mod workspace;

pub use bof3_catalog::schema;
