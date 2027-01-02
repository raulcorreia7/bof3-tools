// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Opaque game catalog builder and query handles (`bof3-catalog`).

use std::ffi::c_char;

use bof3_catalog::archive::Path;
use bof3_catalog::catalog::{Catalog, Scanned, Which, scan_archive};
use serde::Serialize;

use crate::bytes::{Bof3Bytes, clear_out_bytes, write_out_bytes};
use crate::disc::Bof3Disc;
use crate::error::{BOF3_ERR_ENCODE, BOF3_ERR_IO, BOF3_ERR_PARSE, Bof3Status, borrow_handle, borrow_handle_mut, clear_out_ptr, ffi_guard, ffi_void_guard, read_cstr, read_slice, write_out};
use crate::formats::{Bof3Format, format_to_id};

/// Fixed-width catalog group identifier matching `enum bof3_catalog_group_id`.
pub type Bof3CatalogGroup = i32;

pub const BOF3_CATALOG_GROUP_CHARACTERS: Bof3CatalogGroup = 0;
pub const BOF3_CATALOG_GROUP_ENEMIES: Bof3CatalogGroup = 1;
pub const BOF3_CATALOG_GROUP_AREAS: Bof3CatalogGroup = 2;
pub const BOF3_CATALOG_GROUP_BATTLE: Bof3CatalogGroup = 3;
pub const BOF3_CATALOG_GROUP_INTERFACE: Bof3CatalogGroup = 4;
pub const BOF3_CATALOG_GROUP_AUDIO: Bof3CatalogGroup = 5;
pub const BOF3_CATALOG_GROUP_TEXT: Bof3CatalogGroup = 6;
pub const BOF3_CATALOG_GROUP_DATA_TABLES: Bof3CatalogGroup = 7;
pub const BOF3_CATALOG_GROUP_OTHER: Bof3CatalogGroup = 8;
pub const BOF3_CATALOG_GROUP_UNSORTED: Bof3CatalogGroup = 9;

fn group_to_id(which: Which) -> Bof3CatalogGroup {
    match which {
        Which::Characters => BOF3_CATALOG_GROUP_CHARACTERS,
        Which::Enemies => BOF3_CATALOG_GROUP_ENEMIES,
        Which::Areas => BOF3_CATALOG_GROUP_AREAS,
        Which::Battle => BOF3_CATALOG_GROUP_BATTLE,
        Which::Interface => BOF3_CATALOG_GROUP_INTERFACE,
        Which::Audio => BOF3_CATALOG_GROUP_AUDIO,
        Which::Text => BOF3_CATALOG_GROUP_TEXT,
        Which::DataTables => BOF3_CATALOG_GROUP_DATA_TABLES,
        Which::Other => BOF3_CATALOG_GROUP_OTHER,
        Which::Unsorted => BOF3_CATALOG_GROUP_UNSORTED,
    }
}

/// Opaque builder accumulating scanned EMI archives before constructing a [`Bof3Catalog`].
pub struct Bof3CatalogBuilder {
    scanned: Vec<Scanned>,
}

/// Opaque immutable game catalog handle.
pub struct Bof3Catalog {
    catalog: Catalog,
}

/// Creates a new empty catalog builder.
///
/// # Safety
/// `out_builder` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_catalog_builder_new(out_builder: *mut *mut Bof3CatalogBuilder) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_builder` is writable if non-null.
        unsafe { clear_out_ptr(out_builder) };
        let handle = Box::into_raw(Box::new(Bof3CatalogBuilder { scanned: Vec::new() }));
        // SAFETY: Caller guarantees `out_builder` is writable if non-null.
        if let Err(err) = unsafe { write_out(out_builder, handle, "out_builder") } {
            // SAFETY: `handle` was just allocated by `Box::into_raw`.
            unsafe { drop(Box::from_raw(handle)) };
            return Err(err);
        }
        Ok(())
    })
}

/// Releases a catalog builder handle. Safe on `NULL`.
///
/// # Safety
/// `builder` must be `NULL` or a live handle returned by [`bof3_catalog_builder_new`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_catalog_builder_free(builder: *mut Bof3CatalogBuilder) {
    ffi_void_guard(|| {
        if !builder.is_null() {
            // SAFETY: Caller transfers ownership of a live `Bof3CatalogBuilder` handle.
            unsafe { drop(Box::from_raw(builder)) };
        }
    });
}

/// Scans one EMI archive and adds its classified entries to `builder`.
///
/// # Safety
/// `builder` must be a live exclusive handle; `archive_path` must be a valid C string; `data` must be readable for `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_catalog_builder_scan_archive(builder: *mut Bof3CatalogBuilder, archive_path: *const c_char, data: *const u8, len: usize) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `builder` is a live exclusive handle if non-null.
        let builder = unsafe { borrow_handle_mut(builder, "builder") }?;
        // SAFETY: Caller guarantees `archive_path` is a valid C string if non-null.
        let path = unsafe { read_cstr(archive_path, "archive_path") }?;
        // SAFETY: Caller guarantees `data` is readable for `len` bytes.
        let bytes = unsafe { read_slice(data, len, "data") }?;
        let normalized = Path(path.replace('\\', "/").trim_start_matches('/').to_string());
        let scanned = scan_archive(&normalized, bytes).map_err(|error| (BOF3_ERR_PARSE, format!("scan archive {path}: {error}")))?;
        builder.scanned.push(scanned);
        Ok(())
    })
}

/// Builds an immutable catalog handle from the archives scanned into `builder`.
///
/// # Safety
/// `builder` must be a live handle and `out_catalog` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_catalog_builder_build(builder: *const Bof3CatalogBuilder, out_catalog: *mut *mut Bof3Catalog) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_catalog` is writable if non-null.
        unsafe { clear_out_ptr(out_catalog) };
        // SAFETY: Caller guarantees `builder` is a live handle if non-null.
        let builder = unsafe { borrow_handle(builder, "builder") }?;
        let catalog = Catalog::build(&builder.scanned);
        let handle = Box::into_raw(Box::new(Bof3Catalog { catalog }));
        // SAFETY: Caller guarantees `out_catalog` is writable if non-null.
        if let Err(err) = unsafe { write_out(out_catalog, handle, "out_catalog") } {
            // SAFETY: `handle` was just allocated by `Box::into_raw`.
            unsafe { drop(Box::from_raw(handle)) };
            return Err(err);
        }
        Ok(())
    })
}

/// Scans every `.EMI` file on `disc` and builds a catalog handle.
///
/// # Safety
/// `disc` must be a live exclusive handle and `out_catalog` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_catalog_from_disc(disc: *mut Bof3Disc, out_catalog: *mut *mut Bof3Catalog) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_catalog` is writable if non-null.
        unsafe { clear_out_ptr(out_catalog) };
        // SAFETY: Caller guarantees `disc` is a live exclusive handle if non-null.
        let disc = unsafe { borrow_handle_mut(disc, "disc") }?;
        let emi_indices: Vec<(usize, String)> = disc
            .entries()
            .iter()
            .enumerate()
            .filter(|(_, item)| !item.entry.is_directory && item.path_str.rsplit_once('.').is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("EMI")))
            .map(|(index, item)| (index, item.path_str.clone()))
            .collect();

        let mut scanned = Vec::with_capacity(emi_indices.len());
        for (index, path_str) in emi_indices {
            let bytes = disc.read_entry(index).map_err(|error| (BOF3_ERR_IO, format!("read disc archive {path_str}: {error}")))?;
            let archive_path = Path(path_str.clone());
            let entry = scan_archive(&archive_path, &bytes).map_err(|error| (BOF3_ERR_PARSE, format!("scan disc archive {path_str}: {error}")))?;
            scanned.push(entry);
        }

        let catalog = Catalog::build(&scanned);
        let handle = Box::into_raw(Box::new(Bof3Catalog { catalog }));
        // SAFETY: Caller guarantees `out_catalog` is writable if non-null.
        if let Err(err) = unsafe { write_out(out_catalog, handle, "out_catalog") } {
            // SAFETY: `handle` was just allocated by `Box::into_raw`.
            unsafe { drop(Box::from_raw(handle)) };
            return Err(err);
        }
        Ok(())
    })
}

/// Releases a catalog handle. Safe on `NULL`.
///
/// # Safety
/// `catalog` must be `NULL` or a live handle returned by [`bof3_catalog_builder_build`] or [`bof3_catalog_from_disc`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_catalog_free(catalog: *mut Bof3Catalog) {
    ffi_void_guard(|| {
        if !catalog.is_null() {
            // SAFETY: Caller transfers ownership of a live `Bof3Catalog` handle.
            unsafe { drop(Box::from_raw(catalog)) };
        }
    });
}

/// Writes the total number of entries placed in `catalog`.
///
/// # Safety
/// `catalog` must be a live handle and `out_count` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_catalog_entry_count(catalog: *const Bof3Catalog, out_count: *mut usize) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `catalog` is a live handle if non-null.
        let catalog = unsafe { borrow_handle(catalog, "catalog") }?;
        // SAFETY: Caller guarantees `out_count` is writable if non-null.
        unsafe { write_out(out_count, catalog.catalog.entries(), "out_count") }
    })
}

#[derive(Serialize)]
struct PlacedJson<'a> {
    index: usize,
    format_id: Bof3Format,
    format: &'static str,
    asset_type: &'static str,
    note: &'a str,
}

#[derive(Serialize)]
struct UnitJson<'a> {
    archive: &'a str,
    title: &'a str,
    entries: Vec<PlacedJson<'a>>,
}

#[derive(Serialize)]
struct SectionJson<'a> {
    title: &'static str,
    source: &'static str,
    entries: usize,
    units: Vec<UnitJson<'a>>,
}

#[derive(Serialize)]
struct GroupJson<'a> {
    group_id: Bof3CatalogGroup,
    title: &'static str,
    archives: usize,
    entries: usize,
    sections: Vec<SectionJson<'a>>,
}

#[derive(Serialize)]
struct CatalogJson<'a> {
    entries: usize,
    groups: Vec<GroupJson<'a>>,
}

/// Serializes `catalog` as UTF-8 JSON (groups, sections, units and placed entries).
///
/// # Safety
/// `catalog` must be a live handle and `out_json` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_catalog_to_json(catalog: *const Bof3Catalog, out_json: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_json` is writable if non-null.
        unsafe { clear_out_bytes(out_json) };
        // SAFETY: Caller guarantees `catalog` is a live handle if non-null.
        let catalog = unsafe { borrow_handle(catalog, "catalog") }?;
        let doc = CatalogJson {
            entries: catalog.catalog.entries(),
            groups: catalog
                .catalog
                .groups
                .iter()
                .map(|group| GroupJson {
                    group_id: group_to_id(group.which),
                    title: group.which.title(),
                    archives: group.archives(),
                    entries: group.entries(),
                    sections: group
                        .sections
                        .iter()
                        .map(|section| SectionJson {
                            title: section.title,
                            source: section.source,
                            entries: section.entries(),
                            units: section
                                .units
                                .iter()
                                .map(|unit| UnitJson {
                                    archive: &unit.archive.0,
                                    title: &unit.title,
                                    entries: unit
                                        .entries
                                        .iter()
                                        .map(|placed| PlacedJson {
                                            index: placed.index,
                                            format_id: format_to_id(placed.format),
                                            format: placed.format.name(),
                                            asset_type: placed.format.describe().asset_type,
                                            note: &placed.note,
                                        })
                                        .collect(),
                                })
                                .collect(),
                        })
                        .collect(),
                })
                .collect(),
        };
        let json = serde_json::to_vec_pretty(&doc).map_err(|error| (BOF3_ERR_ENCODE, format!("serialize catalog: {error}")))?;
        // SAFETY: Caller guarantees `out_json` is writable if non-null.
        unsafe { write_out_bytes(out_json, json, "out_json") }
    })
}
