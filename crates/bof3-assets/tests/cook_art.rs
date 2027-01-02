// SPDX-License-Identifier: LicenseRef-MITNC-1.0
mod support;

use std::fs;

use bof3_assets::{
    cook::{Indexed, indexed, sprites},
    sprites::{Sizes, minimal_section, parse, unpack},
};
use bof3_formats::{Format, classify};

#[test]
fn palette_edits_keep_masks_indices_and_identity() {
    let mut words = [0, 0x8000, 0x001f];
    let cook = |palette: &[u16]| indexed("menu", Indexed { width: 3, height: 1, indices: &[2, 0, 1], palette });
    let original = cook(&words).unwrap();
    assert_eq!(&original.files["image.idx"][16..], &[0, 0, 0, 128, 31, 0, 2, 0, 1]);
    assert_eq!(&original.files["image.tex"][12..], &[255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 128]);
    assert!(cook(&words[..2]).is_err());
    words[2] ^= 0x8000;
    let edited = cook(&words).unwrap();
    assert_eq!(edited.id, original.id);
    assert_ne!(edited.files["image.tex"], original.files["image.tex"]);
    words[2] ^= 0x8000;
    assert_eq!(cook(&words).unwrap(), original);
}

#[test]
fn sprite_cels_keep_position_and_timing_and_cannot_cross_the_sheet_edge() {
    let sizes = Sizes::from_rows([[16, 8]; 16]);
    let mut section = parse(&minimal_section()).unwrap().sections.remove(0);
    let output = sprites("hero", &section, &sizes, 0).unwrap();
    output.validate().unwrap();
    let meta: serde_json::Value = serde_json::from_slice(&output.files["sprite.json"]).unwrap();
    assert_eq!(meta["clips"][0]["steps"][0]["ticks"], 3);
    assert_eq!(meta["clips"][0]["frames"][0][0]["x"], -8);
    assert_eq!(&output.files["sheet-0.idx"][80..], section.images[0].texels());
    section.animations[0].frames[0].cells[0].u = 1;
    assert!(sprites("hero", &section, &sizes, 0).unwrap_err().to_string().contains("outside"));
}

#[test]
fn retail_sprite_sections_cook_deterministically_or_report_unresolved_data() {
    let Some(root) = support::retail_disc() else { return };
    let sizes = Sizes::from_executable(&fs::read(root.join("SLUS_004.22")).unwrap()).unwrap();
    let (mut cooked, mut unresolved, mut frames) = (0, 0, 0);
    for path in bof3_emi::archives_under(&root.join("BIN")) {
        let bytes = fs::read(path).unwrap();
        let Ok(archive) = bof3_emi::Archive::parse(&bytes) else { continue };
        for (index, entry) in archive.entries().iter().enumerate() {
            let payload = archive.payload(&bytes, index).unwrap();
            if !matches!(classify(entry, payload), Format::CharacterSprites | Format::CharacterSpritesLz77) {
                continue;
            }
            for section in parse(&unpack(payload).unwrap().1).unwrap().sections {
                match sprites("sample", &section, &sizes, 0) {
                    Ok(asset) => {
                        cooked += 1;
                        frames += section.animations.iter().map(|clip| clip.frames.len()).sum::<usize>();
                        assert_eq!(sprites("sample", &section, &sizes, 0).unwrap(), asset);
                    }
                    Err(error) if error.to_string().contains("outside sheet") || error.to_string().contains("exceeds palette") => unresolved += 1,
                    Err(error) => panic!("{error}"),
                }
            }
        }
    }
    eprintln!("cooked {cooked} sections with {frames} frames, {unresolved} unresolved");
    assert!(cooked > 0 && frames > 0);
}

#[test]
fn retail_uploads_match_every_joined_palette() {
    let Some(root) = support::retail_root() else { return };
    let mut count = 0;
    for path in bof3_formats::coverage::archives_under(&root) {
        let bytes = fs::read(&path).unwrap();
        let archive = bof3_emi::Archive::parse(&bytes).unwrap();
        let source = path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        let payloads: Vec<_> = (0..archive.entries().len()).map(|slot| archive.payload(&bytes, slot).unwrap()).collect();
        for (slot, rows) in bof3_formats::joins::joined_rows(&source, archive.entries(), &payloads) {
            let arg = archive.entries()[slot].ram_ptr;
            let images = bof3_formats::vram::indexed_images(arg, payloads[slot], &rows).unwrap();
            for (row, image) in rows.iter().zip(images) {
                let cooked = bof3_assets::cook::upload("sample", arg, payloads[slot], row).unwrap();
                cooked.validate().unwrap();
                let rgba = image.indices.iter().flat_map(|&index| image.colors[usize::from(index)]);
                assert!(rgba.eq(cooked.files["image.tex"][12..].iter().copied()));
                count += 1;
            }
        }
    }
    eprintln!("checked {count} palette rows");
    assert!(count > 0);
}

#[test]
fn a_jump_to_itself_stages_the_target_frame_once() {
    use bof3_formats::sprite::{JUMP, Playback, Player, Step};
    let mut section = parse(&minimal_section()).unwrap().sections.remove(0);
    let clip = &mut section.animations[0];
    clip.frames.push(clip.frames[0].clone());
    clip.steps.push(Step { delay: JUMP, frame: 1 });
    let mut player = Player::start(clip);
    for _ in 0..3 {
        player.tick(clip, Playback::Loop);
    }
    let output = sprites("hero", &section, &Sizes::from_rows([[16, 8]; 16]), 0).unwrap();
    let meta: serde_json::Value = serde_json::from_slice(&output.files["sprite.json"]).unwrap();
    let target = &meta["clips"][0]["steps"][1];
    assert_eq!(target["jump"], true);
    assert_eq!(target["frame"], player.frame());
    assert_eq!(target["ticks"], player.delay());
    section.animations[0].steps[1].frame = 2;
    assert!(sprites("hero", &section, &Sizes::from_rows([[16, 8]; 16]), 0).is_err());
}
