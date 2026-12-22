//! Bottom drawer (Console, Profiler, Pipeline) and right-hand Studio dock panel exposing
//! structured editors, PBR map generation, PS1 memory card inspection, and disc media browsing.

use gpui::{Context, Div, div, prelude::*, px};

use super::STUDIO_DOCK_WIDTH;
use crate::app::{Editor, Field, StudioToolTab};
use crate::studio::{BottomPaneTab, StructuredEditorKind, luau_template};
use crate::theme::{BORDER, PANEL, color};
use crate::widgets::{GAP_SECTION, GAP_SMALL, button, field, mono, muted, selectable, strong, tab};

impl Editor {
    pub(super) fn bottom_drawer(&self, cx: &mut Context<Self>) -> Div {
        let active = self.unity.layout.bottom;
        let tabs = div()
            .flex()
            .items_center()
            .gap(px(GAP_SMALL))
            .child(tab("console-tab", "Console", active == BottomPaneTab::Console).on_click(cx.listener(|editor, _, _, cx| {
                editor.unity.layout.bottom = BottomPaneTab::Console;
                cx.notify();
            })))
            .child(tab("profiler-tab", "Profiler", active == BottomPaneTab::Profiler).on_click(cx.listener(|editor, _, _, cx| {
                editor.unity.layout.bottom = BottomPaneTab::Profiler;
                cx.notify();
            })))
            .child(tab("pipeline-tab", "Pipeline", active == BottomPaneTab::Pipeline).on_click(cx.listener(|editor, _, _, cx| {
                editor.unity.layout.bottom = BottomPaneTab::Pipeline;
                cx.notify();
            })));

        let body = match active {
            BottomPaneTab::Console => {
                let mut lines = div().flex().flex_col().gap(px(2.0)).flex_1().overflow_hidden();
                let count = self.unity.console.len();
                for entry in self.unity.console.iter().skip(count.saturating_sub(6)) {
                    lines = lines.child(mono(format!("[{}] {}", entry.level.prefix(), entry.message)));
                }
                let edit = self.editing.as_ref().filter(|(f, _)| *f == Field::ConsoleInput).map(|(_, e)| e);
                let current_text = self.console_input.clone();
                div().flex().flex_col().gap(px(GAP_SMALL)).flex_1().child(lines).child(
                    field("console-input", &self.console_input, "DevConsole command (help, status, reload, spawn <name>)", edit, None).on_click(cx.listener(move |editor, _, _, cx| {
                        editor.start_editing(Field::ConsoleInput, current_text.clone());
                        cx.notify();
                    })),
                )
            }
            BottomPaneTab::Profiler => {
                let m = self.unity.metrics;
                div()
                    .flex()
                    .items_center()
                    .gap(px(GAP_SECTION))
                    .child(mono(format!("Host: {}", self.engine_host_kind.label())))
                    .child(mono(format!("Mode: {}", self.engine_host.mode().label())))
                    .child(mono(format!("Frame: {}", m.frame_index)))
                    .child(mono(format!("FPS: {:.1} ({:.2} ms)", m.fps, m.frame_time_ms)))
                    .child(mono(format!("Draws: {}", m.draw_calls)))
                    .child(mono(format!("Entities: {}", m.entity_count)))
                    .child(mono(format!("Reloads: {}", m.hot_reload_count)))
            }
            BottomPaneTab::Pipeline => {
                let mut jobs = div().flex().flex_col().gap(px(2.0));
                if self.worker.jobs().is_empty() {
                    jobs = jobs.child(muted("No background jobs queued. Use Commands (Ctrl+K) to launch ComfyUI/chaiNNer presets."));
                } else {
                    for job in self.worker.jobs().iter().rev().take(5) {
                        jobs = jobs.child(mono(format!("#{} {} [{}]", job.id, job.label, job.state.label())));
                    }
                }
                jobs
            }
        };
        div().flex().flex_col().flex_none().h(px(140.0)).p(px(GAP_SMALL)).gap(px(GAP_SMALL)).bg(color(PANEL)).border_t_1().border_color(color(BORDER)).child(tabs).child(body)
    }

    pub(super) fn studio_right_dock(&self, cx: &mut Context<Self>) -> Div {
        let active = self.studio.tool_tab;
        let tabs = div().flex().flex_none().gap(px(GAP_SMALL)).children(StudioToolTab::ALL.iter().copied().map(|tool| {
            tab(("studio-tool", tool as usize), tool.label(), tool == active).on_click(cx.listener(move |editor, _, _, cx| {
                editor.studio.tool_tab = tool;
                cx.notify();
            }))
        }));
        let body = match active {
            StudioToolTab::Editors => self.studio_editors_panel(cx),
            StudioToolTab::Modern => self.studio_modern_panel(cx),
            StudioToolTab::Pbr => self.studio_pbr_panel(cx),
            StudioToolTab::Save => self.studio_save_panel(cx),
            StudioToolTab::Media => self.studio_media_panel(cx),
        };
        div().flex().flex_col().flex_none().w(px(STUDIO_DOCK_WIDTH)).h_full().gap(px(GAP_SMALL)).p(px(GAP_SMALL)).bg(color(PANEL)).border_l_1().border_color(color(BORDER)).child(tabs).child(body)
    }

    fn studio_editors_panel(&self, cx: &mut Context<Self>) -> Div {
        let kind = self.studio.editor_kind;
        let mut col = div().flex().flex_col().gap(px(GAP_SMALL)).child(strong("Structured Editors"));
        let selector = div()
            .flex()
            .flex_wrap()
            .gap(px(GAP_SMALL))
            .child(button("ed-light", "Lighting", kind != StructuredEditorKind::Lighting).on_click(cx.listener(|editor, _, _, cx| {
                editor.studio.editor_kind = StructuredEditorKind::Lighting;
                cx.notify();
            })))
            .child(button("ed-tbl", "Tables", kind != StructuredEditorKind::DataTables).on_click(cx.listener(|editor, _, _, cx| {
                editor.studio.editor_kind = StructuredEditorKind::DataTables;
                cx.notify();
            })))
            .child(button("ed-l10n", "L10n", kind != StructuredEditorKind::Localization).on_click(cx.listener(|editor, _, _, cx| {
                editor.studio.editor_kind = StructuredEditorKind::Localization;
                cx.notify();
            })))
            .child(button("ed-scale", "Scale", kind != StructuredEditorKind::EnemyScaling).on_click(cx.listener(|editor, _, _, cx| {
                editor.studio.editor_kind = StructuredEditorKind::EnemyScaling;
                cx.notify();
            })))
            .child(button("ed-luau", "Luau", kind != StructuredEditorKind::LuauTemplates).on_click(cx.listener(|editor, _, _, cx| {
                editor.studio.editor_kind = StructuredEditorKind::LuauTemplates;
                cx.notify();
            })));
        col = col.child(selector);

        match kind {
            StructuredEditorKind::Lighting => {
                let atm = &self.studio.render_doc.atmosphere;
                let presets = div().flex().flex_wrap().gap(px(GAP_SMALL)).children(["day", "sunset", "night", "rain", "snow"].into_iter().enumerate().map(|(idx, preset)| {
                    button(("atm", idx), preset, true).on_click(cx.listener(move |editor, _, _, cx| {
                        editor.apply_atmosphere_preset(preset);
                        cx.notify();
                    }))
                }));
                let diffs = self.studio.render_doc.diff_against_default();
                col = col
                    .child(presets)
                    .child(mono(format!("weather: {} ({:.2})", atm.weather_kind, atm.weather_intensity)))
                    .child(mono(format!("fog: {:.3}  daylight: {:.2}", atm.fog_density, atm.daylight_phase)))
                    .child(mono(format!("diffs vs default: {}", diffs.len())));
            }
            StructuredEditorKind::DataTables => {
                let diffs = self.studio.table_patch.diff_against_retail();
                col = col
                    .child(mono(format!("table: {}", self.studio.table_patch.table)))
                    .child(mono(format!("edits: {} (diffs: {})", self.studio.table_patch.edits.len(), diffs.len())))
                    .child(muted("Use the web Studio or table view for bulk editing."));
            }
            StructuredEditorKind::Localization => {
                col = col.child(mono(format!("strings: {}", self.studio.l10n_doc.strings.len()))).child(mono(format!(
                    "game: {}  master: {}  area: {}",
                    self.studio.l10n_doc.game.len(),
                    self.studio.l10n_doc.master.len(),
                    self.studio.l10n_doc.area.len()
                )));
            }
            StructuredEditorKind::EnemyScaling => {
                let diffs = self.studio.enemy_scale.diff_against_retail();
                col = col
                    .child(mono(format!("HP x{:.2}  PWR x{:.2}  DEF x{:.2}", self.studio.enemy_scale.hp_scale, self.studio.enemy_scale.power_scale, self.studio.enemy_scale.defense_scale)))
                    .child(mono(format!("EXP x{:.2}  diffs: {}", self.studio.enemy_scale.exp_scale, diffs.len())));
            }
            StructuredEditorKind::LuauTemplates => {
                let (file, _src, summary) = luau_template(self.studio.luau_kind, &self.studio.scaffold_slug);
                col = col.child(mono(file)).child(muted(summary));
            }
        }
        col
    }

    fn studio_modern_panel(&self, cx: &mut Context<Self>) -> Div {
        let mode = self.project.as_ref().map_or("unopened", |p| p.mode_label());
        let cache = self.studio.asset_cache.metrics();
        let mut col = div()
            .flex()
            .flex_col()
            .gap(px(GAP_SMALL))
            .child(strong("Modern Replacements & .pk4 v2"))
            .child(mono(format!("mode: {mode}  subs: {}", self.studio.substitutions.entries.len())))
            .child(mono(format!("cache: {} B / {} B  hit={:.0}%", cache.used_bytes, cache.max_bytes, cache.hit_rate() * 100.0)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(GAP_SMALL))
                    .child(button("mod-sync-dev", "Sync dev/", true).on_click(cx.listener(|editor, _, _, cx| {
                        editor.sync_dev_overlay_action();
                        cx.notify();
                    })))
                    .child(button("mod-export-v2", "Export .pk4 v2", true).on_click(cx.listener(|editor, _, _, cx| {
                        editor.export_pk4_v2_action();
                        cx.notify();
                    })))
                    .child(button("mod-save-v2", "Demo Save v2", true).on_click(cx.listener(|editor, _, _, cx| {
                        editor.status = editor.inspect_save_v2_bytes(crate::save_v2::demo_save_v2());
                        cx.notify();
                    }))),
            )
            .child(muted(self.studio.dev_sync_status.clone()));
        if let Some(rep) = &self.studio.save_v2_report {
            col = col.child(mono(format!("Save v2: {} rec, {} mods, sha={}", rep.record_count, rep.mods.len(), rep.valid_sha256)));
        }
        col
    }

    fn studio_pbr_panel(&self, cx: &mut Context<Self>) -> Div {
        let p = self.studio.pbr_params;
        div()
            .flex()
            .flex_col()
            .gap(px(GAP_SMALL))
            .child(strong("PBR Map Generator"))
            .child(mono(format!("normal_strength: {:.2}", p.normal_strength)))
            .child(mono(format!("roughness_base: {:.2}", p.roughness_base)))
            .child(mono(format!("metallic_threshold: {:.2}", p.metallic_threshold)))
            .child(mono(format!("emissive_luma: {:.2}", p.emissive_luma_threshold)))
            .child(button("pbr-import-btn", "Open Albedo PNG...", true).on_click(cx.listener(|editor, _, _, cx| {
                editor.open_file("Select albedo PNG", cx, |editor, bytes| {
                    editor.generate_pbr_from_bytes("albedo", &bytes);
                    editor.studio.pbr_status.clone()
                });
            })))
            .child(muted(self.studio.pbr_status.clone()))
    }

    fn studio_save_panel(&self, cx: &mut Context<Self>) -> Div {
        let mut col =
            div().flex().flex_col().gap(px(GAP_SMALL)).child(strong("PS1 Memory Card")).child(button("save-open-btn", "Open .mcr / .mcd / .srm...", true).on_click(cx.listener(|editor, _, _, cx| {
                editor.open_file("Open PS1 memory card", cx, |editor, bytes| editor.inspect_save_card_bytes(bytes));
            })));
        if let Some(report) = &self.studio.save_report {
            col = col.child(mono(format!("used: {}/15  bof3: {}", report.used_blocks, report.bof3_slots)));
            for slot in report.slots.iter().filter(|s| s.is_bof3) {
                let block = slot.block;
                let selected = self.studio.selected_save_block == block;
                col = col.child(selectable(("save-slot", block), selected).child(format!("#{block} {}", slot.title)).on_click(cx.listener(move |editor, _, _, cx| {
                    editor.select_save_slot(block);
                    cx.notify();
                })));
            }
        }
        if let Some(summary) = &self.studio.save_slot {
            col = col
                .child(mono(format!("checksum ok: {}", summary.checksum_valid)))
                .child(mono(format!("zenny: {}  area: {}", summary.zenny, summary.area_id)))
                .child(mono(format!("party records: {}", summary.party.len())));
        }
        col
    }

    fn studio_media_panel(&self, cx: &mut Context<Self>) -> Div {
        let mut col = div().flex().flex_col().gap(px(GAP_SMALL)).child(strong("Disc Media (XA / STR / CD-DA)")).child(button("media-scan-btn", "Rescan Disc Media", true).on_click(cx.listener(
            |editor, _, _, cx| {
                editor.scan_disc_media();
                cx.notify();
            },
        )));
        if self.studio.media_entries.is_empty() {
            col = col.child(muted("No XA/STR/CD-DA files discovered yet."));
        } else {
            for (idx, entry) in self.studio.media_entries.iter().take(8).enumerate() {
                let path = entry.rel_path.clone();
                let kind = entry.kind;
                col = col.child(selectable(("media-row", idx), false).child(format!("{} ({} B)", entry.rel_path, entry.size_bytes)).on_click(cx.listener(move |editor, _, _, cx| {
                    editor.inspect_media_entry(&path, kind);
                    cx.notify();
                })));
            }
        }
        if let Some((path, _kind, summary)) = &self.studio.media_selected {
            col = col.child(mono(path.clone())).child(muted(summary.chars().take(240).collect::<String>()));
        }
        col
    }
}
