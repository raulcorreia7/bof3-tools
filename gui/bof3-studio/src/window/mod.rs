//! Drawing the editor window: menu/toolbar on top, archive/catalog browser and optional Studio
//! dock sidebar on the left, entry list and views in the center, optional Studio dock inspector on
//! the right, bottom drawer, and status line.

mod sidebar;
mod toolbar;
mod workspace_panels;

use gpui::{AnyElement, Context, Div, FontWeight, IntoElement, Render, Window, div, prelude::*, px};

use crate::app::{Editor, Field};
use crate::fonts;
use crate::theme::{self, BACKGROUND, BORDER, PANEL, TEXT, color};
use crate::view;
use crate::widgets::{CONTROL_HEIGHT, GAP, GAP_SMALL, button, field, mono, muted, separator};

/// Width of the archive list, entry list, and right Studio dock panel, in pixels.
pub(super) const ARCHIVES_WIDTH: f32 = 300.0;
pub(super) const ENTRIES_WIDTH: f32 = 400.0;
pub(super) const STUDIO_DOCK_WIDTH: f32 = 320.0;
/// Width of the folder fields on the welcome screen, and of their labels, in pixels.
const PATH_WIDTH: f32 = 520.0;
const PATH_LABEL_WIDTH: f32 = 110.0;
/// Space above the welcome heading and below its text, in pixels.
const WELCOME_TOP: f32 = 40.0;
const WELCOME_GAP: f32 = 24.0;
/// Side of the icon in the menu bar and on the welcome screen, in pixels.
pub(super) const MENU_ICON: f32 = 18.0;
const WELCOME_ICON: f32 = 64.0;
/// Columns of an entry row: the format tag, the index and the format name.
pub(super) const TAG_COLUMNS: usize = 3;
pub(super) const INDEX_COLUMNS: usize = 3;
pub(super) const NAME_COLUMNS: usize = 20;
pub(super) const SIZE_COLUMNS: usize = 8;

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The fields are drawn by the window, so the window keeps the key focus.
        if !self.focus.is_focused(window) {
            self.focus.focus(window);
        }
        view::prepare(self);

        let body = if self.project.is_none() { self.welcome(cx).into_any_element() } else { self.workspace(cx) };

        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            // A press closes the open field and starts the undo step of what the press does; the release
            // ends it, so one undo takes back a whole drag.
            .capture_any_mouse_down(cx.listener(|editor, _, _, _| {
                editor.stop_editing();
                editor.begin_step();
            }))
            .capture_any_mouse_up(cx.listener(|editor, _, _, _| {
                if editor.editing.is_none() {
                    editor.end_step();
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(color(BACKGROUND))
            .text_color(color(TEXT))
            .font_family(fonts::sans())
            .text_sm()
            .child(self.menu_bar(cx))
            .child(div().flex_1().min_h_0().flex().child(body))
            .when(self.unity.layout.bottom_open, |root| root.child(self.bottom_drawer(cx)))
            .child(self.status_line())
            .when(self.palette_open, |root| root.child(self.command_palette_overlay(cx)))
    }
}

impl Editor {
    fn welcome(&self, cx: &mut Context<Self>) -> Div {
        let path_row = |label: &'static str, which: Field, text: &str, hint: &'static str, cx: &mut Context<Self>| {
            let edit = self.editing.as_ref().filter(|(field, _)| *field == which).map(|(_, edit)| edit);
            let text_owned = text.to_string();
            div()
                .flex()
                .items_center()
                .gap(px(GAP))
                .child(div().w(px(PATH_LABEL_WIDTH)).child(label))
                .child(field(label, text, hint, edit, Some(PATH_WIDTH)).on_click(cx.listener(move |editor, _, _, cx| {
                    editor.start_editing(which, text_owned.clone());
                    cx.notify();
                })))
                .child(button((label, 1usize), "Browse...", true).on_click(cx.listener(move |editor, _, _, cx| {
                    editor.browse(which, cx);
                })))
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .pt(px(WELCOME_TOP))
            .gap(px(GAP))
            .child(theme::icon(WELCOME_ICON))
            .child(div().text_xl().font_weight(FontWeight::BOLD).child("BOF3 Studio"))
            .child("Browse, view and edit every entry of the game's EMI archives.")
            .child("The disc files are never written: edits and rebuilt archives go to the project folder.")
            .child(div().h(px(WELCOME_GAP)))
            .child(path_row("Disc folder", Field::Disc, &self.disc_field, "the folder that holds BIN/", cx))
            .child(path_row("Project folder", Field::Folder, &self.folder_field, "where edits go", cx))
            .child(
                div()
                    .flex()
                    .gap(px(GAP))
                    .mt(px(GAP))
                    .child(button("open", "Open", true).font_weight(FontWeight::BOLD).on_click(cx.listener(|editor, _, _, cx| {
                        editor.open();
                        cx.notify();
                    })))
                    .child(button("open-standalone", "Open Standalone", true).on_click(cx.listener(|editor, _, _, cx| {
                        editor.open_standalone();
                        cx.notify();
                    })))
                    .child(button("open-studio-dock", "Toggle Studio Dock", true).on_click(cx.listener(|editor, _, _, cx| {
                        editor.studio.dock_open = !editor.studio.dock_open;
                        cx.notify();
                    }))),
            )
    }

    fn workspace(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut row = div().size_full().flex().child(self.browser(cx));
        if self.archive.is_some() {
            row = row.child(self.entries(cx));
        }
        row = row.child(self.central(cx));
        if self.studio.dock_open {
            row = row.child(self.studio_right_dock(cx));
        }
        row.into_any_element()
    }

    fn central(&self, cx: &mut Context<Self>) -> Div {
        let content = match self.current() {
            Some(_) => view::show(self, cx),
            None => muted("Pick an archive, then an entry.").into_any_element(),
        };
        div().flex_1().min_w_0().h_full().flex().flex_col().p(px(GAP)).gap(px(GAP)).child(content)
    }

    fn status_line(&self) -> Div {
        let mut line = div().flex().flex_none().items_center().gap(px(GAP)).h(px(CONTROL_HEIGHT)).px(px(GAP)).bg(color(PANEL)).border_t_1().border_color(color(BORDER));
        line = line.child(mono(self.preset_fsm.current().label())).child(separator(true));
        line = line.child(mono(format!("host:{}", self.engine_host_kind.label()))).child(separator(true));
        if let Some(project) = self.project.as_ref() {
            let dirty = if project.is_dirty() { "unsaved" } else { "saved" };
            line = line.child(mono(format!("{} edits ({dirty})", project.edit_count()))).child(separator(true));
        }
        if !self.recent_job_status.is_empty() {
            line = line.child(muted(self.recent_job_status.clone())).child(separator(true));
        }
        line.child(div().overflow_hidden().whitespace_nowrap().child(self.status.clone()))
    }
}

/// A list column at the side of the window.
pub(super) fn side_panel(width: f32) -> Div {
    div().flex().flex_col().flex_none().w(px(width)).h_full().gap(px(GAP_SMALL)).p(px(GAP_SMALL)).bg(color(PANEL)).border_r_1().border_color(color(BORDER))
}
