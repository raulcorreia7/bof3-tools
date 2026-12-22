//! Unrestricted spritesheet and animation authoring for modern BOF3 mods.
//!
//! Removes legacy 16-color, VRAM page, and fixed frame-count limits: artists can author new
//! spritesheets from scratch, add arbitrary RGBA frames, tune FPS/durations/pivots/hitboxes, and
//! export both `sprite.toml` (`schema = 1`) and `atlas.json`.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::workspace::WORKSPACE_SCHEMA;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Pivot {
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Hitbox {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SpriteFrame {
    pub index: usize,
    pub name: String,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub duration_ms: u32,
    pub pivot: Pivot,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hitbox: Option<Hitbox>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct AnimationClip {
    pub name: String,
    pub looping: bool,
    pub frames: Vec<usize>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SpriteSheet {
    pub schema: u32,
    pub id: String,
    pub image: String,
    pub frame_width: u32,
    pub frame_height: u32,
    pub default_fps: u32,
    pub frames: Vec<SpriteFrame>,
    pub animations: Vec<AnimationClip>,
}

impl SpriteSheet {
    /// Creates an unrestricted spritesheet manifest with zero legacy color or frame limits.
    pub fn new(id: &str, frame_width: u32, frame_height: u32, default_fps: u32) -> Self {
        Self {
            schema: WORKSPACE_SCHEMA,
            id: id.to_string(),
            image: format!("{id}.png"),
            frame_width: frame_width.max(1),
            frame_height: frame_height.max(1),
            default_fps: default_fps.max(1),
            frames: Vec::new(),
            animations: Vec::new(),
        }
    }

    /// Appends a frame with optional custom duration, pivot, and hitbox.
    pub fn add_frame(&mut self, name: &str, duration_ms: Option<u32>, pivot: Option<Pivot>, hitbox: Option<Hitbox>) -> usize {
        let index = self.frames.len();
        let columns = 8u32;
        let col = (index as u32) % columns;
        let row = (index as u32) / columns;
        let dur = duration_ms.unwrap_or_else(|| (1000 / self.default_fps).max(1));
        self.frames.push(SpriteFrame {
            index,
            name: name.to_string(),
            x: col * self.frame_width,
            y: row * self.frame_height,
            width: self.frame_width,
            height: self.frame_height,
            duration_ms: dur,
            pivot: pivot.unwrap_or(Pivot { x: (self.frame_width / 2) as i32, y: self.frame_height as i32 }),
            hitbox,
        });
        index
    }

    /// Doubles frame count by inserting midpoint duplicate placeholders ready for interpolation.
    pub fn expand_frames_2x(&mut self, clip_name: &str) {
        let orig_len = self.frames.len();
        let mut new_order = Vec::with_capacity(orig_len * 2);
        for i in 0..orig_len {
            self.frames[i].duration_ms = (self.frames[i].duration_ms / 2).max(1);
            new_order.push(i);
            let name = format!("{}_tween", self.frames[i].name);
            let dur = self.frames[i].duration_ms;
            let pivot = self.frames[i].pivot.clone();
            let hitbox = self.frames[i].hitbox.clone();
            let tween_idx = self.add_frame(&name, Some(dur), Some(pivot), hitbox);
            new_order.push(tween_idx);
        }
        self.animations.retain(|a| a.name != clip_name);
        self.animations.push(AnimationClip { name: clip_name.to_string(), looping: true, frames: new_order });
    }

    /// Persists `sprite.toml` and `atlas.json` under `dir`.
    pub fn save_to_dir(&self, dir: &Path) -> Result<(), String> {
        fs::create_dir_all(dir).map_err(|e| format!("create sprite dir: {e}"))?;
        let toml_text = toml::to_string_pretty(self).map_err(|e| format!("serialize sprite.toml: {e}"))?;
        let json_text = serde_json::to_string_pretty(self).map_err(|e| format!("serialize atlas.json: {e}"))?;
        fs::write(dir.join("sprite.toml"), toml_text).map_err(|e| format!("write sprite.toml: {e}"))?;
        fs::write(dir.join("atlas.json"), json_text).map_err(|e| format!("write atlas.json: {e}"))
    }

    pub fn load_from_toml(path: &Path) -> Result<Self, String> {
        let raw = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
        let sheet: Self = toml::from_str(&raw).map_err(|e| format!("parse {}: {e}", path.display()))?;
        if sheet.schema != WORKSPACE_SCHEMA {
            return Err(format!("unsupported sprite schema {}; expected {WORKSPACE_SCHEMA}", sheet.schema));
        }
        Ok(sheet)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_and_expands_unrestricted_spritesheet() {
        let mut sheet = SpriteSheet::new("ryu_hd", 256, 256, 30);
        for i in 0..12 {
            sheet.add_frame(&format!("idle_{i:02}"), None, None, None);
        }
        assert_eq!(sheet.frames.len(), 12);
        sheet.expand_frames_2x("idle");
        assert_eq!(sheet.frames.len(), 24);
        assert_eq!(sheet.animations[0].frames.len(), 24);

        let dir = std::env::temp_dir().join(format!("bof3-studio-spr-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        sheet.save_to_dir(&dir).expect("save sheet");
        let loaded = SpriteSheet::load_from_toml(&dir.join("sprite.toml")).expect("reload");
        assert_eq!(loaded, sheet);
        let _ = fs::remove_dir_all(&dir);
    }
}
