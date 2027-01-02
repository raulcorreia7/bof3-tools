/* SPDX-License-Identifier: LicenseRef-MITNC-1.0 */
#include "bof3_tools.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define CHECK(cond, msg)                                                       \
    do {                                                                       \
        if (!(cond)) {                                                         \
            const char *err = bof3_last_error_message();                       \
            fprintf(stderr, "FAIL [%s:%d]: %s (last_error=%s)\n",              \
                    __FILE__, __LINE__, (msg), err ? err : "<none>");          \
            return 1;                                                          \
        }                                                                      \
    } while (0)

int main(int argc, char **argv) {
    if (argc < 3) {
        fprintf(stderr, "usage: %s <synthetic.iso> <synthetic.emi>\n", argv[0]);
        return 2;
    }
    const char *iso_path = argv[1];
    const char *emi_path = argv[2];

    /* 1. ABI version, status names and safe NULL cleanup. */
    CHECK(bof3_abi_version() == BOF3_ABI_VERSION, "ABI version mismatch");
    CHECK(bof3_version_string() != NULL, "version string must not be NULL");
    CHECK(strcmp(bof3_status_name(BOF3_OK), "BOF3_OK") == 0, "status name mismatch");

    bof3_free_bytes(NULL);
    bof3_disc_close(NULL);
    bof3_emi_close(NULL);
    bof3_derived_list_free(NULL);
    bof3_catalog_builder_free(NULL);
    bof3_catalog_free(NULL);

    /* Error path populates thread-local error and clears cleanly. */
    bof3_emi_t *bad_emi = NULL;
    CHECK(bof3_emi_open_bytes(NULL, 8, &bad_emi) == BOF3_ERR_NULL_POINTER,
          "NULL input with non-zero length must fail");
    CHECK(bad_emi == NULL, "out_emi must remain NULL on error");
    CHECK(bof3_last_error_message() != NULL, "last error must be set");
    bof3_clear_last_error();
    CHECK(bof3_last_error_message() == NULL, "last error must clear");

    /* 2. Open synthetic ISO disc, inspect files, read EMI and build catalog. */
    bof3_disc_t *disc = NULL;
    CHECK(bof3_disc_open(iso_path, &disc) == BOF3_OK, "bof3_disc_open");
    size_t disc_count = 0;
    CHECK(bof3_disc_file_count(disc, &disc_count) == BOF3_OK, "bof3_disc_file_count");
    CHECK(disc_count >= 1, "synthetic disc must have entries");

    bof3_disc_file_info_t disc_info;
    memset(&disc_info, 0, sizeof(disc_info));
    CHECK(bof3_disc_file_info(disc, 0, &disc_info) == BOF3_OK, "bof3_disc_file_info");
    CHECK(disc_info.path != NULL, "disc file path must not be NULL");

    bof3_bytes_t disc_emi_bytes = { NULL, 0 };
    CHECK(bof3_disc_read_file(disc, "AREA001.EMI", &disc_emi_bytes) == BOF3_OK,
          "bof3_disc_read_file(AREA001.EMI)");
    CHECK(disc_emi_bytes.data != NULL && disc_emi_bytes.len > 0, "disc EMI payload non-empty");

    bof3_catalog_t *disc_catalog = NULL;
    CHECK(bof3_catalog_from_disc(disc, &disc_catalog) == BOF3_OK, "bof3_catalog_from_disc");
    size_t catalog_entries = 0;
    CHECK(bof3_catalog_entry_count(disc_catalog, &catalog_entries) == BOF3_OK,
          "bof3_catalog_entry_count");
    CHECK(catalog_entries == 7, "catalog entry count must equal 7");

    bof3_bytes_t catalog_json = { NULL, 0 };
    CHECK(bof3_catalog_to_json(disc_catalog, &catalog_json) == BOF3_OK, "bof3_catalog_to_json");
    CHECK(catalog_json.data != NULL && catalog_json.len > 0, "catalog JSON non-empty");
    bof3_free_bytes(&catalog_json);
    CHECK(catalog_json.data == NULL && catalog_json.len == 0, "free_bytes zeroes struct");
    bof3_free_bytes(&catalog_json); /* Idempotent double-free. */

    bof3_catalog_free(disc_catalog);
    bof3_disc_close(disc);

    /* 3. Open EMI from file, inspect entries, verify formats and decode assets. */
    bof3_emi_t *emi = NULL;
    CHECK(bof3_emi_open_file(emi_path, &emi) == BOF3_OK, "bof3_emi_open_file");
    size_t emi_count = 0;
    CHECK(bof3_emi_entry_count(emi, &emi_count) == BOF3_OK, "bof3_emi_entry_count");
    CHECK(emi_count == 7, "synthetic EMI has 7 entries");

    bof3_emi_entry_info_t vh_info, vb_info, sep_info, clut_info, vram_info, map_info, msg_info;
    CHECK(bof3_emi_entry_info(emi, 0, &vh_info) == BOF3_OK, "vh info");
    CHECK(bof3_emi_entry_info(emi, 1, &vb_info) == BOF3_OK, "vb info");
    CHECK(bof3_emi_entry_info(emi, 2, &sep_info) == BOF3_OK, "sep info");
    CHECK(bof3_emi_entry_info(emi, 3, &clut_info) == BOF3_OK, "clut info");
    CHECK(bof3_emi_entry_info(emi, 4, &vram_info) == BOF3_OK, "vram info");
    CHECK(bof3_emi_entry_info(emi, 5, &map_info) == BOF3_OK, "map info");
    CHECK(bof3_emi_entry_info(emi, 6, &msg_info) == BOF3_OK, "msg info");

    CHECK(vh_info.format == BOF3_FORMAT_VAB_HEADER, "entry 0 is VAB header");
    CHECK(vb_info.format == BOF3_FORMAT_VAB_BODY, "entry 1 is VAB body");
    CHECK(sep_info.format == BOF3_FORMAT_SEP_PACKAGE, "entry 2 is SEP");
    CHECK(clut_info.format == BOF3_FORMAT_CLUT_BLOCK, "entry 3 is CLUT");
    CHECK(vram_info.format == BOF3_FORMAT_VRAM_UPLOAD, "entry 4 is VRAM");
    CHECK(map_info.format == BOF3_FORMAT_AREA_MAP_BUNDLE, "entry 5 is Map");
    CHECK(msg_info.format == BOF3_FORMAT_AREA_MESSAGE_TABLE, "entry 6 is Message");

    CHECK(bof3_format_name(vram_info.format) != NULL, "format name");
    CHECK(strcmp(bof3_format_extension(vram_info.format), "img") == 0, "VRAM ext is img");
    CHECK(strcmp(bof3_format_asset_type(map_info.format), "area-map") == 0, "map asset_type");

    /* Borrowed payload views for decoding. */
    const uint8_t *vh = NULL, *vb = NULL, *sep = NULL, *clut = NULL, *vram = NULL, *map = NULL, *msg = NULL;
    size_t vh_len = 0, vb_len = 0, sep_len = 0, clut_len = 0, vram_len = 0, map_len = 0, msg_len = 0;
    CHECK(bof3_emi_entry_payload_view(emi, 0, &vh, &vh_len) == BOF3_OK, "vh view");
    CHECK(bof3_emi_entry_payload_view(emi, 1, &vb, &vb_len) == BOF3_OK, "vb view");
    CHECK(bof3_emi_entry_payload_view(emi, 2, &sep, &sep_len) == BOF3_OK, "sep view");
    CHECK(bof3_emi_entry_payload_view(emi, 3, &clut, &clut_len) == BOF3_OK, "clut view");
    CHECK(bof3_emi_entry_payload_view(emi, 4, &vram, &vram_len) == BOF3_OK, "vram view");
    CHECK(bof3_emi_entry_payload_view(emi, 5, &map, &map_len) == BOF3_OK, "map view");
    CHECK(bof3_emi_entry_payload_view(emi, 6, &msg, &msg_len) == BOF3_OK, "msg view");

    /* VRAM -> PNG, TIM, words. */
    bof3_bytes_t png = { NULL, 0 };
    CHECK(bof3_vram_decode_png(vram_info.ram_ptr, vram, vram_len, &png) == BOF3_OK, "vram png");
    CHECK(png.len > 8 && png.data[0] == 0x89 && png.data[1] == 'P' && png.data[2] == 'N' && png.data[3] == 'G',
          "PNG magic");
    bof3_free_bytes(&png);

    bof3_bytes_t tim = { NULL, 0 };
    CHECK(bof3_vram_decode_tim(vram_info.ram_ptr, vram, vram_len, &tim) == BOF3_OK, "vram tim");
    CHECK(tim.len > 4 && tim.data[0] == 0x10, "TIM magic");
    bof3_free_bytes(&tim);

    bof3_vram_words_info_t winfo;
    bof3_bytes_t words = { NULL, 0 };
    CHECK(bof3_vram_decode_words(vram_info.ram_ptr, vram, vram_len, &winfo, &words) == BOF3_OK,
          "vram words");
    CHECK(winfo.width == 32 && winfo.height == 64 && words.len == 32 * 64 * 2, "vram words shape");
    bof3_free_bytes(&words);

    /* CLUT -> JSON + RGBA + asset codec round-trip. */
    bof3_bytes_t clut_json = { NULL, 0 };
    CHECK(bof3_clut_decode_json(clut, clut_len, &clut_json) == BOF3_OK, "clut json");
    bof3_codec_job_t import_job;
    memset(&import_job, 0, sizeof(import_job));
    import_job.input = clut_json.data;
    import_job.input_len = clut_json.len;
    bof3_bytes_t clut_reimported = { NULL, 0 };
    CHECK(bof3_asset_codec_run("palette", BOF3_CODEC_IMPORT, &import_job, &clut_reimported) == BOF3_OK,
          "codec import palette");
    CHECK(clut_reimported.len == clut_len && memcmp(clut_reimported.data, clut, clut_len) == 0,
          "palette round-trip byte exact");
    bof3_free_bytes(&clut_reimported);
    bof3_free_bytes(&clut_json);

    bof3_bytes_t clut_rgba = { NULL, 0 };
    CHECK(bof3_clut_decode_rgba(clut, clut_len, &clut_rgba) == BOF3_OK, "clut rgba");
    CHECK(clut_rgba.len == 16 * 4, "clut rgba len");
    bof3_free_bytes(&clut_rgba);

    /* Map -> GLB, OBJ/MTL, layout JSON. */
    bof3_bytes_t glb = { NULL, 0 };
    CHECK(bof3_map_decode_glb(map, map_len, "smoke_area", &glb) == BOF3_OK, "map glb");
    CHECK(glb.len > 4 && memcmp(glb.data, "glTF", 4) == 0, "GLB magic");
    bof3_free_bytes(&glb);

    bof3_bytes_t obj = { NULL, 0 }, mtl = { NULL, 0 };
    CHECK(bof3_map_decode_obj(map, map_len, "smoke.mtl", &obj, &mtl) == BOF3_OK, "map obj");
    CHECK(obj.len > 0 && mtl.len > 0, "obj/mtl non-empty");
    bof3_free_bytes(&obj);
    bof3_free_bytes(&mtl);

    bof3_bytes_t layout = { NULL, 0 };
    CHECK(bof3_map_decode_layout_json(map, map_len, &layout) == BOF3_OK, "map layout");
    CHECK(layout.len > 0, "map layout non-empty");
    bof3_free_bytes(&layout);

    /* Audio -> SF2, WAV, MIDI. */
    bof3_bytes_t sf2 = { NULL, 0 };
    CHECK(bof3_vab_decode_sf2(vh, vh_len, vb, vb_len, "smoke", &sf2) == BOF3_OK, "vab sf2");
    CHECK(sf2.len > 12 && memcmp(sf2.data, "RIFF", 4) == 0 && memcmp(sf2.data + 8, "sfbk", 4) == 0,
          "SF2 magic");
    bof3_free_bytes(&sf2);

    bof3_bytes_t wav = { NULL, 0 };
    CHECK(bof3_vab_decode_vag_wav(vh, vh_len, vb, vb_len, 1, &wav) == BOF3_OK, "vab wav");
    CHECK(wav.len > 12 && memcmp(wav.data, "RIFF", 4) == 0 && memcmp(wav.data + 8, "WAVE", 4) == 0,
          "WAV magic");
    bof3_free_bytes(&wav);

    bof3_bytes_t midi = { NULL, 0 };
    CHECK(bof3_sep_decode_midi(sep, sep_len, 0, &midi) == BOF3_OK, "sep midi");
    CHECK(midi.len > 4 && memcmp(midi.data, "MThd", 4) == 0, "MIDI magic");
    bof3_free_bytes(&midi);

    /* Message table JSON. */
    bof3_bytes_t msg_json = { NULL, 0 };
    CHECK(bof3_message_decode_json(msg, msg_len, &msg_json) == BOF3_OK, "message json");
    CHECK(msg_json.len > 0, "message json non-empty");
    bof3_free_bytes(&msg_json);

    /* LZ77, LZSS, and text round-trips. */
    const uint8_t sample[] = "BOF3 C11 ABI smoke test payload BOF3 C11 ABI smoke test payload";
    const size_t sample_len = sizeof(sample) - 1;
    bof3_bytes_t lz77_c = { NULL, 0 }, lz77_d = { NULL, 0 };
    CHECK(bof3_lz77_encode(sample, sample_len, &lz77_c) == BOF3_OK, "lz77 encode");
    CHECK(bof3_lz77_decode(lz77_c.data, lz77_c.len, &lz77_d) == BOF3_OK, "lz77 decode");
    CHECK(lz77_d.len == sample_len && memcmp(lz77_d.data, sample, sample_len) == 0, "lz77 match");
    bof3_free_bytes(&lz77_c);
    bof3_free_bytes(&lz77_d);

    bof3_bytes_t lzss_c = { NULL, 0 }, lzss_d = { NULL, 0 };
    size_t consumed = 0;
    CHECK(bof3_lzss_encode(sample, sample_len, &lzss_c) == BOF3_OK, "lzss encode");
    CHECK(bof3_lzss_decode(lzss_c.data, lzss_c.len, sample_len, &lzss_d, &consumed) == BOF3_OK,
          "lzss decode");
    CHECK(consumed == lzss_c.len && lzss_d.len == sample_len &&
              memcmp(lzss_d.data, sample, sample_len) == 0,
          "lzss match");
    bof3_free_bytes(&lzss_c);
    bof3_free_bytes(&lzss_d);

    const char *text = "Nina{END}";
    bof3_bytes_t txt_enc = { NULL, 0 }, txt_dec = { NULL, 0 };
    CHECK(bof3_text_encode(BOF3_TEXT_MESSAGE, (const uint8_t *)text, strlen(text), &txt_enc) == BOF3_OK,
          "text encode");
    CHECK(bof3_text_decode(BOF3_TEXT_MESSAGE, txt_enc.data, txt_enc.len, &txt_dec) == BOF3_OK,
          "text decode");
    CHECK(txt_dec.len == strlen(text) && memcmp(txt_dec.data, text, strlen(text)) == 0, "text match");
    bof3_free_bytes(&txt_enc);
    bof3_free_bytes(&txt_dec);

    /* Derived outputs handle. */
    bof3_derived_list_t *derived = NULL;
    CHECK(bof3_asset_derive(BOF3_FORMAT_CLUT_BLOCK, clut_info.ram_ptr, clut, clut_len, &derived) == BOF3_OK,
          "asset derive");
    size_t derived_count = 0;
    CHECK(bof3_derived_list_count(derived, &derived_count) == BOF3_OK && derived_count == 2,
          "derived count == 2");
    bof3_derived_item_t ditem;
    CHECK(bof3_derived_list_get(derived, 1, &ditem) == BOF3_OK, "derived item 1");
    CHECK(strcmp(ditem.role, "png") == 0 && ditem.len > 8, "derived png");
    bof3_derived_list_free(derived);

    /* Catalog builder from raw archive bytes. */
    bof3_catalog_builder_t *builder = NULL;
    CHECK(bof3_catalog_builder_new(&builder) == BOF3_OK, "builder new");
    CHECK(bof3_catalog_builder_scan_archive(builder, "WORLD02/AREA105.EMI",
                                            disc_emi_bytes.data, disc_emi_bytes.len) == BOF3_OK,
          "builder scan");
    bof3_catalog_t *built = NULL;
    CHECK(bof3_catalog_builder_build(builder, &built) == BOF3_OK, "builder build");
    size_t built_count = 0;
    CHECK(bof3_catalog_entry_count(built, &built_count) == BOF3_OK && built_count == 7,
          "built catalog count == 7");
    bof3_catalog_free(built);
    bof3_catalog_builder_free(builder);

    bof3_free_bytes(&disc_emi_bytes);
    bof3_emi_close(emi);

    return 0;
}
