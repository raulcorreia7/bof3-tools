//! Left-hand sidebar: Game catalog / Disc archive browser, entry list, and compact Studio
//! layers/history/scaffold strip.

use bof3_formats::Format;
use gpui::{AnyElement, ClickEvent, Context, Div, FontWeight, IntoElement, div, prelude::*, px, uniform_list};

use super::{ARCHIVES_WIDTH, ENTRIES_WIDTH, INDEX_COLUMNS, NAME_COLUMNS, SIZE_COLUMNS, TAG_COLUMNS, side_panel};
use crate::app::{BrowserRow, Editor, Field};
use crate::catalog::Mode;
use crate::fonts;
use crate::studio::{LeftPaneTab, ScaffoldKind};
use crate::theme::{self, BORDER, EDITED, MUTED, TEXT, color};
use crate::widgets::{GAP, GAP_SECTION, GAP_SMALL, ROW_HEIGHT, button, field, mono, muted, selectable, strong, tab, tip};

impl Editor {
    pub(super) fn browser(&self, cx: &mut Context<Self>) -> Div {
        let edit = self.editing.as_ref().filter(|(field, _)| *field == Field::ArchiveFilter).map(|(_, edit)| edit);
        let filter_text = self.filter.clone();
        let filter = field("archive-filter", &self.filter, "Filter archives", edit, None).on_click(cx.listener(move |editor, _, _, cx| {
            editor.start_editing(Field::ArchiveFilter, filter_text.clone());
            cx.notify();
        }));

        let count = self.browser_rows().len();
        let list = uniform_list(
            "archives",
            count,
            cx.processor(|editor, range: std::ops::Range<usize>, _, cx| {
                let rows = editor.browser_rows();
                let selected = editor.archive.as_ref().map(|archive| archive.path.clone());
                range
                    .filter_map(|at| {
                        let row = rows.get(at)?;
                        Some(match row {
                            BrowserRow::Folder { name, open } => {
                                let name = name.clone();
                                let arrow = if *open { "v" } else { ">" };
                                selectable(("folder", at), false).h(px(ROW_HEIGHT)).child(format!("{arrow} {name}")).on_click(cx.listener(move |editor, _, _, cx| {
                                    editor.toggle_folder(&name);
                                    cx.notify();
                                }))
                            }
                            BrowserRow::Archive { path, edited } => {
                                let (_, file) = path.split();
                                let marker = if *edited { "*" } else { " " };
                                let path = path.clone();
                                selectable(("archive", at), selected.as_ref() == Some(&path))
                                    .h(px(ROW_HEIGHT))
                                    .pl(px(GAP_SECTION + GAP))
                                    .when(*edited, |row| row.text_color(color(EDITED)))
                                    .child(format!("{marker} {file}"))
                                    .on_click(cx.listener(move |editor, _, _, cx| {
                                        editor.select_archive(&path);
                                        cx.notify();
                                    }))
                            }
                        })
                    })
                    .collect()
            }),
        )
        .track_scroll(self.archive_scroll.clone())
        .flex_1();

        let modes = div().flex().flex_none().gap(px(GAP_SMALL)).children([Mode::Game, Mode::Disc].map(|mode| {
            tab(("mode", mode as usize), mode.label(), mode == self.mode).on_click(cx.listener(move |editor, _, _, cx| {
                editor.set_mode(mode);
                cx.notify();
            }))
        }));
        let tree = match self.mode {
            Mode::Disc => list.into_any_element(),
            Mode::Game => self.catalog_tree(cx),
        };

        let mut panel = side_panel(ARCHIVES_WIDTH).child(modes).child(filter).child(tree);
        if self.studio.dock_open {
            panel = panel.child(self.left_studio_section(cx));
        }
        panel
    }

    fn left_studio_section(&self, cx: &mut Context<Self>) -> Div {
        let active = self.unity.layout.left;
        let tabs = div()
            .flex()
            .gap(px(GAP_SMALL))
            .child(tab("left-hier", "Scene", active == LeftPaneTab::Hierarchy).on_click(cx.listener(|editor, _, _, cx| {
                editor.unity.layout.left = LeftPaneTab::Hierarchy;
                cx.notify();
            })))
            .child(tab("left-layers", "Layers", active == LeftPaneTab::Layers).on_click(cx.listener(|editor, _, _, cx| {
                editor.unity.layout.left = LeftPaneTab::Layers;
                cx.notify();
            })))
            .child(tab("left-scaf", "Scaffold", active == LeftPaneTab::Scaffold).on_click(cx.listener(|editor, _, _, cx| {
                editor.unity.layout.left = LeftPaneTab::Scaffold;
                cx.notify();
            })));

        let body = match active {
            LeftPaneTab::Hierarchy => {
                let mut col = div().flex().flex_col().gap(px(2.0));
                for ent in self.unity.entities.iter().take(6) {
                    col = col.child(mono(format!("#{} {} ({})", ent.id, ent.name, ent.kind)));
                }
                col
            }
            LeftPaneTab::Layers => {
                let mut col = div().flex().flex_col().gap(px(GAP_SMALL));
                col = col.child(
                    div()
                        .flex()
                        .gap(px(GAP_SMALL))
                        .child(button("layer-add", "+ Layer", true).on_click(cx.listener(|editor, _, _, cx| {
                            let n = editor.studio.layers.layers.len() + 1;
                            editor.add_layer(&format!("layer_{n}"), &format!("Layer {n}"));
                            cx.notify();
                        })))
                        .child(button("layer-undo", "Undo", self.studio.history.can_undo()).on_click(cx.listener(|editor, _, _, cx| {
                            editor.undo_layer_history();
                            cx.notify();
                        })))
                        .child(button("layer-redo", "Redo", self.studio.history.can_redo()).on_click(cx.listener(|editor, _, _, cx| {
                            editor.redo_layer_history();
                            cx.notify();
                        }))),
                );
                let count = self.studio.layers.layers.len();
                for (idx, layer) in self.studio.layers.layers.iter().enumerate() {
                    let id = layer.id.clone();
                    let label = if layer.enabled { format!("[x] {}", layer.name) } else { format!("[ ] {}", layer.name) };
                    let id_up = idx;
                    let id_dn = idx;
                    col = col.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(2.0))
                            .child(selectable(("layer-toggle", idx), layer.enabled).flex_1().child(label).on_click(cx.listener(move |editor, _, _, cx| {
                                editor.toggle_layer(&id);
                                cx.notify();
                            })))
                            .when(idx > 0, |r| {
                                r.child(button(("layer-up", idx), "^", true).on_click(cx.listener(move |editor, _, _, cx| {
                                    editor.reorder_layer(id_up, id_up - 1);
                                    cx.notify();
                                })))
                            })
                            .when(idx + 1 < count, |r| {
                                r.child(button(("layer-dn", idx), "v", true).on_click(cx.listener(move |editor, _, _, cx| {
                                    editor.reorder_layer(id_dn, id_dn + 1);
                                    cx.notify();
                                })))
                            }),
                    );
                }
                col
            }
            LeftPaneTab::Scaffold => {
                let edit = self.editing.as_ref().filter(|(f, _)| *f == Field::ScaffoldSlug).map(|(_, e)| e);
                let slug = self.studio.scaffold_slug.clone();
                let mut col = div().flex().flex_col().gap(px(GAP_SMALL)).child(field("scaf-slug", &self.studio.scaffold_slug, "slug (e.g. my_mod)", edit, None).on_click(cx.listener(
                    move |editor, _, _, cx| {
                        editor.start_editing(Field::ScaffoldSlug, slug.clone());
                        cx.notify();
                    },
                )));
                for (idx, kind) in ScaffoldKind::ALL.iter().enumerate() {
                    let kind = *kind;
                    col = col.child(button(("scaf", idx), kind.label(), true).on_click(cx.listener(move |editor, _, _, cx| {
                        editor.scaffold_current_item(kind);
                        cx.notify();
                    })));
                }
                col
            }
        };

        div().flex().flex_col().flex_none().gap(px(GAP_SMALL)).pt(px(GAP_SMALL)).border_t_1().border_color(color(BORDER)).child(tabs).child(body)
    }

    /// The game catalog: groups, sections, archives and entries, in the game's order.
    fn catalog_tree(&self, cx: &mut Context<Self>) -> AnyElement {
        let lines = self.catalog_lines();
        if self.catalog.is_none() {
            return muted("The game catalog is not available.").into_any_element();
        }
        let selected = self.archive.as_ref().map(|archive| archive.path.clone()).zip(self.entry);
        uniform_list(
            "catalog",
            lines.len(),
            cx.processor(move |editor, range: std::ops::Range<usize>, _, cx| {
                let lines = editor.catalog_lines();
                range
                    .filter_map(|at| {
                        let line = lines.get(at)?;
                        let key = line.key.clone();
                        let archive = line.archive.clone();
                        let entry = line.entry;
                        let is_selected = match (&archive, entry, &selected) {
                            (Some(path), Some(index), Some((open, open_index))) => path == open && index == *open_index,
                            _ => false,
                        };
                        let arrow = match line.open {
                            Some(true) => "v ",
                            Some(false) => "> ",
                            None => "",
                        };
                        let text = match line.open {
                            Some(_) => format!("{arrow}{}  ({})", line.label, line.count),
                            None => line.label.clone(),
                        };
                        let row = selectable(("catalog-line", at), is_selected)
                            .h(px(ROW_HEIGHT))
                            .pl(px(GAP_SECTION * line.depth as f32 + GAP_SMALL))
                            .when(line.depth == 0, |row| row.font_weight(FontWeight::BOLD))
                            .when(line.entry.is_some(), |row| row.font_family(fonts::mono()))
                            .child(div().overflow_hidden().whitespace_nowrap().child(text));
                        let row = if line.tip.is_empty() { row } else { row.tooltip(tip(line.tip.clone())) };
                        Some(row.on_click(cx.listener(move |editor, _, _, cx| {
                            if line_has_children(entry) {
                                editor.toggle_catalog(&key);
                            }
                            if let Some(archive) = &archive {
                                editor.select_catalog(archive, entry);
                            }
                            cx.notify();
                        })))
                    })
                    .collect()
            }),
        )
        .track_scroll(self.catalog_scroll.clone())
        .flex_1()
        .into_any_element()
    }

    pub(super) fn entries(&self, cx: &mut Context<Self>) -> Div {
        let Some(archive) = self.archive.as_ref() else { return div() };
        let count = archive.entries().len();

        let list = uniform_list(
            "entries",
            count,
            cx.processor(|editor, range: std::ops::Range<usize>, _, cx| {
                let (Some(project), Some(archive)) = (editor.project.as_ref(), editor.archive.as_ref()) else {
                    return Vec::new();
                };
                range
                    .map(|index| {
                        let toc = &archive.entries()[index];
                        let format = archive.formats[index];
                        let edited = project.is_edited(&(archive.path.clone(), index));
                        let (tag, tag_color) = theme::tag(format);
                        let size = project.payload(archive, index).len();
                        let label = format!("{index:>INDEX_COLUMNS$}  {:<NAME_COLUMNS$} {size:>SIZE_COLUMNS$}", format.name());
                        let text_color = match (edited, format) {
                            (true, _) => color(EDITED),
                            (false, Format::Unclassified) => color(MUTED),
                            (false, _) => color(TEXT),
                        };
                        selectable(("entry", index), editor.entry == Some(index))
                            .h(px(ROW_HEIGHT))
                            .gap(px(GAP))
                            .font_family(fonts::mono())
                            .child(div().font_weight(FontWeight::BOLD).text_color(color(tag_color)).child(format!("{tag:<TAG_COLUMNS$}")))
                            .child(div().text_color(text_color).whitespace_nowrap().child(label))
                            .tooltip(tip(format!("type {}  load {:#010X}", toc.file_type, toc.ram_ptr)))
                            .on_click(cx.listener(move |editor, _: &ClickEvent, _, cx| {
                                editor.select_entry(index);
                                cx.notify();
                            }))
                    })
                    .collect()
            }),
        )
        .track_scroll(self.entry_scroll.clone())
        .flex_1();

        side_panel(ENTRIES_WIDTH).child(strong(archive.path.0.clone())).child(list)
    }
}

/// Whether a catalog line opens and shuts: every line but an entry.
fn line_has_children(entry: Option<usize>) -> bool {
    entry.is_none()
}
