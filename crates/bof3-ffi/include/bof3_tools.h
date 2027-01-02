/* SPDX-License-Identifier: LicenseRef-MITNC-1.0 */
#ifndef BOF3_TOOLS_H
#define BOF3_TOOLS_H

#include <stddef.h>
#include <stdint.h>

#if defined(_WIN32) && defined(BOF3_FFI_SHARED)
#  if defined(BOF3_FFI_BUILDING)
#    define BOF3_API __declspec(dllexport)
#  else
#    define BOF3_API __declspec(dllimport)
#  endif
#else
#  define BOF3_API
#endif

#ifdef __cplusplus
extern "C" {
#endif

/* =========================================================================
 * ABI versioning, status codes, errors and owned buffers
 * ========================================================================= */

#define BOF3_ABI_VERSION_MAJOR 1u
#define BOF3_ABI_VERSION_MINOR 0u
#define BOF3_ABI_VERSION_PATCH 0u
#define BOF3_ABI_VERSION                                                       \
    (((uint32_t)BOF3_ABI_VERSION_MAJOR << 16) |                                \
     ((uint32_t)BOF3_ABI_VERSION_MINOR << 8) |                                 \
     ((uint32_t)BOF3_ABI_VERSION_PATCH))

/* Fixed-width return status for all fallible calls. */
typedef int32_t bof3_status_t;

enum bof3_status_code {
    BOF3_OK = 0,
    BOF3_ERR_NULL_POINTER = 1,
    BOF3_ERR_INVALID_ARGUMENT = 2,
    BOF3_ERR_INVALID_UTF8 = 3,
    BOF3_ERR_OUT_OF_RANGE = 4,
    BOF3_ERR_NOT_FOUND = 5,
    BOF3_ERR_IO = 6,
    BOF3_ERR_PARSE = 7,
    BOF3_ERR_ENCODE = 8,
    BOF3_ERR_UNSUPPORTED = 9,
    BOF3_ERR_INTERNAL_PANIC = 10
};

/* Heap buffer allocated by the library; release with bof3_free_bytes(). */
typedef struct bof3_bytes {
    uint8_t *data;
    size_t len;
} bof3_bytes_t;

/* Returns the packed ABI version: (major << 16) | (minor << 8) | patch. */
BOF3_API uint32_t bof3_abi_version(void);

/* Returns the static NUL-terminated crate version string. Caller must not free. */
BOF3_API const char *bof3_version_string(void);

/* Returns a static NUL-terminated name for status. Caller must not free. */
BOF3_API const char *bof3_status_name(bof3_status_t status);

/* Returns the calling thread's last error message, or NULL if none.
 * The returned pointer stays valid until the next FFI call on the same thread. */
BOF3_API const char *bof3_last_error_message(void);

/* Clears the calling thread's last error message. */
BOF3_API void bof3_clear_last_error(void);

/* Releases a buffer allocated by this library and zeroes its fields.
 * Passing NULL or an empty/already-freed buffer is a safe no-op. */
BOF3_API void bof3_free_bytes(bof3_bytes_t *bytes);

/* =========================================================================
 * Disc image reader (psx-cd / bof3-emi)
 * ========================================================================= */

typedef struct bof3_disc bof3_disc_t;

typedef struct bof3_disc_file_info {
    const char *path;     /* Borrowed UTF-8 disc path; valid while disc is open. */
    uint32_t lba;
    uint32_t size;
    uint8_t is_directory; /* 1 for directory, 0 for file. */
    uint8_t is_xa;        /* 1 for Mode 2 Form 2 / XA stream, 0 otherwise. */
} bof3_disc_file_info_t;

/* Opens a PlayStation disc image (.cue, .bin, .iso) and reads its ISO 9660 table. */
BOF3_API bof3_status_t bof3_disc_open(const char *path, bof3_disc_t **out_disc);

/* Closes a disc handle. Safe on NULL. */
BOF3_API void bof3_disc_close(bof3_disc_t *disc);

/* Writes the number of ISO 9660 entries in disc. */
BOF3_API bof3_status_t bof3_disc_file_count(const bof3_disc_t *disc, size_t *out_count);

/* Writes metadata for ISO 9660 entry at index. */
BOF3_API bof3_status_t bof3_disc_file_info(
    const bof3_disc_t *disc,
    size_t index,
    bof3_disc_file_info_t *out_info
);

/* Reads a file from disc by disc-relative path (slashes normalized). */
BOF3_API bof3_status_t bof3_disc_read_file(
    bof3_disc_t *disc,
    const char *disc_path,
    bof3_bytes_t *out_bytes
);

/* Reads a non-directory file from disc by entry index. */
BOF3_API bof3_status_t bof3_disc_read_file_at(
    bof3_disc_t *disc,
    size_t index,
    bof3_bytes_t *out_bytes
);

/* =========================================================================
 * EMI container, compression and text codecs (bof3-emi / bof3-formats)
 * ========================================================================= */

typedef struct bof3_emi bof3_emi_t;

typedef int32_t bof3_format_t;

enum bof3_format_id {
    BOF3_FORMAT_VRAM_UPLOAD = 0,
    BOF3_FORMAT_CLUT_BLOCK = 1,
    BOF3_FORMAT_VAB_HEADER = 2,
    BOF3_FORMAT_VAB_BODY = 3,
    BOF3_FORMAT_SEP_PACKAGE = 4,
    BOF3_FORMAT_CHARACTER_SPRITES_LZ77 = 5,
    BOF3_FORMAT_CHARACTER_SPRITES = 6,
    BOF3_FORMAT_AREA_MESSAGE_TABLE = 7,
    BOF3_FORMAT_AREA_CELL_GRID = 8,
    BOF3_FORMAT_AREA_SCRIPT_TABLE = 9,
    BOF3_FORMAT_BATTLE_SCRIPT_TABLE = 10,
    BOF3_FORMAT_AREA_ACTOR_DEFS_TABLE = 11,
    BOF3_FORMAT_AREA_ENCOUNTER_TABLE = 12,
    BOF3_FORMAT_AREA_MAP_BUNDLE = 13,
    BOF3_FORMAT_AREA_AUX_WINDOW = 14,
    BOF3_FORMAT_SHARED_RESOURCE_TABLE = 15,
    BOF3_FORMAT_CUE_TABLE = 16,
    BOF3_FORMAT_MAGIC_SCRIPT_TABLE = 17,
    BOF3_FORMAT_CODE_IMAGE = 18,
    BOF3_FORMAT_RESERVE = 19,
    BOF3_FORMAT_UNCLASSIFIED = 20
};

typedef struct bof3_emi_entry_info {
    uint32_t size;
    uint32_t ram_ptr;
    uint32_t first_word;
    uint16_t file_type;
    uint64_t offset;
    bof3_format_t format;
} bof3_emi_entry_info_t;

typedef struct bof3_emi_pack_entry {
    const uint8_t *data;
    size_t len;
    uint16_t file_type;
    uint32_t ram_ptr;
} bof3_emi_pack_entry_t;

/* Parses an EMI container from bytes (copied into the handle) and classifies its entries. */
BOF3_API bof3_status_t bof3_emi_open_bytes(
    const uint8_t *data,
    size_t len,
    bof3_emi_t **out_emi
);

/* Opens an EMI container from a file path on disk and classifies its entries. */
BOF3_API bof3_status_t bof3_emi_open_file(const char *path, bof3_emi_t **out_emi);

/* Closes an EMI handle. Safe on NULL. */
BOF3_API void bof3_emi_close(bof3_emi_t *emi);

/* Writes the container header version field. */
BOF3_API bof3_status_t bof3_emi_version(const bof3_emi_t *emi, uint32_t *out_version);

/* Writes the number of entries in emi. */
BOF3_API bof3_status_t bof3_emi_entry_count(const bof3_emi_t *emi, size_t *out_count);

/* Writes table metadata and classified format for entry index. */
BOF3_API bof3_status_t bof3_emi_entry_info(
    const bof3_emi_t *emi,
    size_t index,
    bof3_emi_entry_info_t *out_info
);

/* Copies entry index's payload into an owned buffer. */
BOF3_API bof3_status_t bof3_emi_entry_payload(
    const bof3_emi_t *emi,
    size_t index,
    bof3_bytes_t *out_bytes
);

/* Returns a borrowed read-only view of entry index's payload; valid while emi is open. */
BOF3_API bof3_status_t bof3_emi_entry_payload_view(
    const bof3_emi_t *emi,
    size_t index,
    const uint8_t **out_data,
    size_t *out_len
);

/* Serializes the container's emi.json manifest with registry format labels as UTF-8 JSON. */
BOF3_API bof3_status_t bof3_emi_manifest_json(
    const bof3_emi_t *emi,
    uint8_t typed_names,
    bof3_bytes_t *out_json
);

/* Packs payloads into a byte-exact retail EMI container. */
BOF3_API bof3_status_t bof3_emi_pack(
    uint32_t archive_version,
    const bof3_emi_pack_entry_t *entries,
    size_t entry_count,
    bof3_bytes_t *out_archive
);

/* Type-1 LZ77 payload codec (bof3-emi::lz77). */
BOF3_API bof3_status_t bof3_lz77_decode(
    const uint8_t *data,
    size_t len,
    bof3_bytes_t *out_bytes
);
BOF3_API bof3_status_t bof3_lz77_encode(
    const uint8_t *data,
    size_t len,
    bof3_bytes_t *out_bytes
);

/* Transfer-queue LZSS image codec (bof3-emi::lzss). out_consumed may be NULL. */
BOF3_API bof3_status_t bof3_lzss_decode(
    const uint8_t *data,
    size_t len,
    size_t expected_len,
    bof3_bytes_t *out_bytes,
    size_t *out_consumed
);
BOF3_API bof3_status_t bof3_lzss_encode(
    const uint8_t *data,
    size_t len,
    bof3_bytes_t *out_bytes
);

/* Game text encodings (bof3-emi::text::codec). */
typedef int32_t bof3_text_encoding_t;

enum bof3_text_encoding_id {
    BOF3_TEXT_MESSAGE = 0,
    BOF3_TEXT_NAME = 1,
    BOF3_TEXT_ASCII = 2
};

BOF3_API bof3_status_t bof3_text_decode(
    bof3_text_encoding_t encoding,
    const uint8_t *data,
    size_t len,
    bof3_bytes_t *out_utf8
);
BOF3_API bof3_status_t bof3_text_encode(
    bof3_text_encoding_t encoding,
    const uint8_t *utf8,
    size_t utf8_len,
    bof3_bytes_t *out_bytes
);

/* =========================================================================
 * Format registry and direct format decoders (bof3-formats)
 * ========================================================================= */

/* Static metadata lookups for a format id; return NULL on unknown format id. */
BOF3_API const char *bof3_format_name(bof3_format_t format);
BOF3_API const char *bof3_format_extension(bof3_format_t format);
BOF3_API const char *bof3_format_asset_type(bof3_format_t format);

/* Classifies an EMI entry from its header fields and payload bytes. */
BOF3_API bof3_status_t bof3_format_classify(
    uint16_t file_type,
    uint32_t ram_ptr,
    const uint8_t *payload,
    size_t payload_len,
    bof3_format_t *out_format
);

/* VRAM upload (type 3) decoders. */
typedef struct bof3_vram_words_info {
    uint32_t x;
    uint32_t y;
    size_t width;
    size_t height;
} bof3_vram_words_info_t;

BOF3_API bof3_status_t bof3_vram_decode_png(
    uint32_t load_arg,
    const uint8_t *payload,
    size_t payload_len,
    bof3_bytes_t *out_png
);

BOF3_API bof3_status_t bof3_vram_decode_indexed_png(
    uint32_t load_arg,
    const uint8_t *payload,
    size_t payload_len,
    uint32_t bits,
    const uint16_t *palette_words,
    size_t palette_len,
    bof3_bytes_t *out_png
);

BOF3_API bof3_status_t bof3_vram_decode_tim(
    uint32_t load_arg,
    const uint8_t *payload,
    size_t payload_len,
    bof3_bytes_t *out_tim
);

/* Decodes VRAM placement and row-major little-endian 16-bit VRAM words. */
BOF3_API bof3_status_t bof3_vram_decode_words(
    uint32_t load_arg,
    const uint8_t *payload,
    size_t payload_len,
    bof3_vram_words_info_t *out_info,
    bof3_bytes_t *out_words_le
);

/* CLUT palette decoders: JSON document or packed RGBA8888 bytes (4 bytes per color). */
BOF3_API bof3_status_t bof3_clut_decode_json(
    const uint8_t *payload,
    size_t payload_len,
    bof3_bytes_t *out_json
);
BOF3_API bof3_status_t bof3_clut_decode_rgba(
    const uint8_t *payload,
    size_t payload_len,
    bof3_bytes_t *out_rgba
);

/* Area map bundle (0x80104000) decoders: binary glTF 2.0, Wavefront OBJ/MTL, layout JSON. */
BOF3_API bof3_status_t bof3_map_decode_glb(
    const uint8_t *payload,
    size_t payload_len,
    const char *name,
    bof3_bytes_t *out_glb
);

/* out_mtl may be NULL if only OBJ output is needed. */
BOF3_API bof3_status_t bof3_map_decode_obj(
    const uint8_t *payload,
    size_t payload_len,
    const char *mtl_name,
    bof3_bytes_t *out_obj,
    bof3_bytes_t *out_mtl
);

BOF3_API bof3_status_t bof3_map_decode_layout_json(
    const uint8_t *payload,
    size_t payload_len,
    bof3_bytes_t *out_json
);

/* Audio decoders: VAB bank to SoundFont 2 or WAV sample, SEP package to MIDI. */
BOF3_API bof3_status_t bof3_vab_decode_sf2(
    const uint8_t *vh,
    size_t vh_len,
    const uint8_t *vb,
    size_t vb_len,
    const char *title,
    bof3_bytes_t *out_sf2
);

BOF3_API bof3_status_t bof3_vab_decode_vag_wav(
    const uint8_t *vh,
    size_t vh_len,
    const uint8_t *vb,
    size_t vb_len,
    uint32_t vag_index,
    bof3_bytes_t *out_wav
);

BOF3_API bof3_status_t bof3_sep_decode_midi(
    const uint8_t *sep,
    size_t sep_len,
    size_t seq_index,
    bof3_bytes_t *out_midi
);

/* Structured JSON decoders for message tables, fixed game tables and encounter blocks. */
BOF3_API bof3_status_t bof3_message_decode_json(
    const uint8_t *payload,
    size_t payload_len,
    bof3_bytes_t *out_json
);

BOF3_API bof3_status_t bof3_game_tables_decode_json(
    const uint8_t *payload,
    size_t payload_len,
    bof3_bytes_t *out_json
);

BOF3_API bof3_status_t bof3_encounter_decode_json(
    const uint8_t *payload,
    size_t payload_len,
    bof3_bytes_t *out_json
);

/* Character sprites (raw or LZ77): unpack, palette JSON and Aseprite sprite sheet export. */
BOF3_API bof3_status_t bof3_sprite_unpack(
    const uint8_t *payload,
    size_t payload_len,
    bof3_bytes_t *out_sprites,
    uint8_t *out_was_lz77
);

BOF3_API bof3_status_t bof3_sprite_export_palettes_json(
    const uint8_t *decoded_sprites,
    size_t len,
    bof3_bytes_t *out_json
);

BOF3_API bof3_status_t bof3_sprite_export_sheet(
    const uint8_t *payload,
    size_t payload_len,
    const uint8_t *executable,
    size_t executable_len,
    size_t section,
    size_t palette,
    const char *image_name,
    bof3_bytes_t *out_png,
    bof3_bytes_t *out_json
);

/* =========================================================================
 * Generic asset codec runner and derived outputs (bof3-assets)
 * ========================================================================= */

typedef int32_t bof3_codec_direction_t;

enum bof3_codec_direction_id {
    BOF3_CODEC_EXPORT = 0,
    BOF3_CODEC_IMPORT = 1
};

typedef struct bof3_codec_job {
    const char *name;         /* Optional table name, or NULL. */
    const uint8_t *input;     /* Main input bytes. */
    size_t input_len;
    const uint8_t *companion; /* Optional companion bytes (VAB body / --payload / --base), or NULL. */
    size_t companion_len;
    uint8_t has_index;        /* 1 if index is provided, 0 otherwise. */
    uint32_t index;
    uint8_t has_load_arg;     /* 1 if load_arg is provided, 0 otherwise. */
    uint32_t load_arg;
} bof3_codec_job_t;

/* Runs any codec in bof3_assets::codec::CODECS by asset_type name. */
BOF3_API bof3_status_t bof3_asset_codec_run(
    const char *asset_type,
    bof3_codec_direction_t direction,
    const bof3_codec_job_t *job,
    bof3_bytes_t *out_bytes
);

/* Returns a UTF-8 JSON array describing every registered asset codec. */
BOF3_API bof3_status_t bof3_asset_codec_list_json(bof3_bytes_t *out_json);

typedef struct bof3_derived_list bof3_derived_list_t;

typedef struct bof3_derived_item {
    const char *role;      /* Borrowed role ("png", "json", "decoded"); valid while list is open. */
    const char *extension; /* Borrowed file extension without dot; valid while list is open. */
    const uint8_t *data;   /* Borrowed bytes; valid while list is open. */
    size_t len;
} bof3_derived_item_t;

/* Runs bof3_assets::decode::derive for a format, returning an opaque list of derived files. */
BOF3_API bof3_status_t bof3_asset_derive(
    bof3_format_t format,
    uint32_t load_arg,
    const uint8_t *payload,
    size_t payload_len,
    bof3_derived_list_t **out_list
);

/* Releases a derived list handle. Safe on NULL. */
BOF3_API void bof3_derived_list_free(bof3_derived_list_t *list);

/* Writes the number of derived items in list. */
BOF3_API bof3_status_t bof3_derived_list_count(
    const bof3_derived_list_t *list,
    size_t *out_count
);

/* Writes borrowed metadata and byte view for derived item index. */
BOF3_API bof3_status_t bof3_derived_list_get(
    const bof3_derived_list_t *list,
    size_t index,
    bof3_derived_item_t *out_item
);

/* =========================================================================
 * Game catalog builder and query (bof3-catalog)
 * ========================================================================= */

typedef struct bof3_catalog_builder bof3_catalog_builder_t;
typedef struct bof3_catalog bof3_catalog_t;

typedef int32_t bof3_catalog_group_t;

enum bof3_catalog_group_id {
    BOF3_CATALOG_GROUP_CHARACTERS = 0,
    BOF3_CATALOG_GROUP_ENEMIES = 1,
    BOF3_CATALOG_GROUP_AREAS = 2,
    BOF3_CATALOG_GROUP_BATTLE = 3,
    BOF3_CATALOG_GROUP_INTERFACE = 4,
    BOF3_CATALOG_GROUP_AUDIO = 5,
    BOF3_CATALOG_GROUP_TEXT = 6,
    BOF3_CATALOG_GROUP_DATA_TABLES = 7,
    BOF3_CATALOG_GROUP_OTHER = 8,
    BOF3_CATALOG_GROUP_UNSORTED = 9
};

/* Creates a new empty catalog builder. */
BOF3_API bof3_status_t bof3_catalog_builder_new(bof3_catalog_builder_t **out_builder);

/* Releases a catalog builder handle. Safe on NULL. */
BOF3_API void bof3_catalog_builder_free(bof3_catalog_builder_t *builder);

/* Scans one EMI archive and adds its classified entries to builder.
 * archive_path is the disc-relative path with '/' separators, e.g. "WORLD02/AREA105.EMI". */
BOF3_API bof3_status_t bof3_catalog_builder_scan_archive(
    bof3_catalog_builder_t *builder,
    const char *archive_path,
    const uint8_t *data,
    size_t len
);

/* Builds an immutable catalog handle from the archives scanned into builder. */
BOF3_API bof3_status_t bof3_catalog_builder_build(
    const bof3_catalog_builder_t *builder,
    bof3_catalog_t **out_catalog
);

/* Scans every .EMI file on disc and builds a catalog handle. */
BOF3_API bof3_status_t bof3_catalog_from_disc(
    bof3_disc_t *disc,
    bof3_catalog_t **out_catalog
);

/* Releases a catalog handle. Safe on NULL. */
BOF3_API void bof3_catalog_free(bof3_catalog_t *catalog);

/* Writes the total number of entries placed in catalog. */
BOF3_API bof3_status_t bof3_catalog_entry_count(
    const bof3_catalog_t *catalog,
    size_t *out_count
);

/* Serializes catalog (groups, sections, units and placed entries) as UTF-8 JSON. */
BOF3_API bof3_status_t bof3_catalog_to_json(
    const bof3_catalog_t *catalog,
    bof3_bytes_t *out_json
);

#ifdef __cplusplus
}
#endif

#endif /* BOF3_TOOLS_H */
