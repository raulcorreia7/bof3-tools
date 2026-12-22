//! Top menu bar, workspace preset strip, engine host transport buttons, and `Ctrl+K` overlay.

use gpui::{AnyElement, Context, Div, IntoElement, anchored, deferred, div, prelude::*, px};

use super::MENU_ICON;
use crate::app::{Editor, Menu};
use crate::studio::WorkspacePreset;
use crate::theme::{self, BORDER, PANEL, color};
use crate::widgets::{CONTROL_HEIGHT, GAP, GAP_SMALL, button, field, menu_item, menu_panel, mono, muted, separator, strong, tab};

impl Editor {
    pub(super) fn menu_bar(&self, cx: &mut Context<Self>) -> Div {
        let open = self.project.is_some();
        let (undo, redo) = self.project.as_ref().map_or((false, false), |project| (project.can_undo(), project.can_redo()));
        let edited = self.is_entry_edited();

        let project_menu = self.menu(Menu::Project, "Project", cx, |cx| {
            vec![
                action("save", "Save edits", "Ctrl+S", open, cx, Editor::save),
                action("export", "Export rebuilt archives", "Ctrl+E", open, cx, Editor::export),
                separator(false).my(px(GAP_SMALL)).into_any_element(),
                close_action(cx),
            ]
        });
        let edit_menu = self.menu(Menu::Edit, "Edit", cx, |cx| {
            vec![
                action("undo", "Undo", "Ctrl+Z", undo, cx, Editor::undo),
                action("redo", "Redo", "Ctrl+Y", redo, cx, Editor::redo),
                action("revert", "Revert entry to disc", "", edited, cx, Editor::revert_entry),
            ]
        });
        let go_menu = self.menu(Menu::Go, "Go", cx, |cx| vec![action("tables", "Game tables (ETC/GAME.EMI)", "", open, cx, Editor::go_to_game_tables)]);

        let mut bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(GAP_SMALL))
            .px(px(GAP))
            .py(px(GAP_SMALL))
            .bg(color(PANEL))
            .border_b_1()
            .border_color(color(BORDER))
            .child(theme::icon(MENU_ICON).mr(px(GAP_SMALL)))
            .child(project_menu)
            .child(edit_menu)
            .child(go_menu)
            .child(separator(true).mx(px(GAP_SMALL)));

        let active = self.preset_fsm.current();
        for preset in WorkspacePreset::ALL {
            bar = bar.child(tab(preset.label(), preset.label(), active == preset).on_click(cx.listener(move |editor, _, _, cx| {
                editor.set_preset(preset);
                cx.notify();
            })));
        }

        bar.child(div().flex_1())
            .child(mono(self.engine_host_kind.label()))
            .child(button("reconnect-btn", "Host", true).on_click(cx.listener(|editor, _, _, cx| {
                editor.reconnect_engine_host();
                cx.notify();
            })))
            .child(button("play-btn", "Play", true).on_click(cx.listener(|editor, _, _, cx| {
                editor.play();
                cx.notify();
            })))
            .child(button("pause-btn", "Pause", true).on_click(cx.listener(|editor, _, _, cx| {
                editor.pause();
                cx.notify();
            })))
            .child(button("step-btn", "Step", true).on_click(cx.listener(|editor, _, _, cx| {
                editor.step_frame();
                cx.notify();
            })))
            .child(button("stop-btn", "Stop", true).on_click(cx.listener(|editor, _, _, cx| {
                editor.stop_play();
                cx.notify();
            })))
            .child(button("reload-btn", "Reload", true).on_click(cx.listener(|editor, _, _, cx| {
                editor.hot_reload_host();
                cx.notify();
            })))
            .child(separator(true).mx(px(GAP_SMALL)))
            .child(button("studio-dock-btn", "Studio", true).on_click(cx.listener(|editor, _, _, cx| {
                editor.studio.dock_open = !editor.studio.dock_open;
                cx.notify();
            })))
            .child(button("drawer-btn", "Drawer", true).on_click(cx.listener(|editor, _, _, cx| {
                editor.unity.layout.bottom_open = !editor.unity.layout.bottom_open;
                cx.notify();
            })))
            .child(button("palette-btn", "Commands (Ctrl+K)", true).on_click(cx.listener(|editor, _, _, cx| {
                editor.toggle_palette();
                cx.notify();
            })))
    }

    pub(super) fn command_palette_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let matches = self.palette.filter(&self.palette_query.text);
        let mut list = div().flex().flex_col().gap(px(2.0)).max_h(px(320.0)).overflow_hidden();
        for (idx, entry) in matches.iter().take(12).enumerate() {
            let act = entry.action;
            let selected = idx == self.palette_selected;
            let row = div()
                .id(("pal", idx))
                .flex()
                .items_center()
                .justify_between()
                .px(px(GAP))
                .py(px(GAP_SMALL))
                .rounded(px(theme::CORNER))
                .cursor_pointer()
                .when(selected, |r| r.bg(theme::selected_fill()))
                .hover(|s| s.bg(color(theme::HOVER)))
                .child(div().child(entry.title))
                .child(muted(entry.shortcut))
                .on_click(cx.listener(move |editor, _, _, cx| {
                    editor.execute_palette_action(act);
                    cx.notify();
                }));
            list = list.child(row);
        }
        deferred(
            div()
                .absolute()
                .top(px(48.0))
                .left(px(320.0))
                .w(px(560.0))
                .p(px(GAP))
                .bg(color(PANEL))
                .border_1()
                .border_color(color(BORDER))
                .rounded(px(theme::CORNER))
                .flex()
                .flex_col()
                .gap(px(GAP_SMALL))
                .child(strong("Command Palette"))
                .child(field("palette-query", &self.palette_query.text, "Type a command...", Some(&self.palette_query), None))
                .child(list),
        )
        .into_any_element()
    }

    /// A menu title, and the open menu under it.
    fn menu(&self, which: Menu, title: &'static str, cx: &mut Context<Self>, items: impl FnOnce(&mut Context<Self>) -> Vec<AnyElement>) -> Div {
        let opened = self.menu == Some(which);
        let title = div()
            .id(title)
            .flex()
            .items_center()
            .h(px(CONTROL_HEIGHT))
            .px(px(GAP + GAP_SMALL))
            .rounded(px(theme::CORNER))
            .cursor_pointer()
            .hover(|style| style.bg(color(theme::HOVER)))
            .when(opened, |title| title.bg(theme::selected_fill()))
            .child(title)
            .on_click(cx.listener(move |editor, _, _, cx| {
                editor.menu = if editor.menu == Some(which) { None } else { Some(which) };
                cx.notify();
            }));

        let mut menu = div().flex().flex_col().child(title);
        if opened {
            let panel = menu_panel("menu")
                .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                    editor.menu = None;
                    cx.notify();
                }))
                .children(items(cx));
            menu = menu.child(deferred(anchored().snap_to_window().child(panel)));
        }
        menu
    }
}

/// The menu line that closes the project, after asking about unsaved edits.
fn close_action(cx: &mut Context<Editor>) -> AnyElement {
    menu_item("close", "Close project", "", true)
        .on_click(cx.listener(|editor, _, window, cx| {
            editor.menu = None;
            editor.when_saved(window, cx, |editor, _, _| editor.close());
            cx.notify();
        }))
        .into_any_element()
}

/// A menu line that runs `run` and closes the menu.
fn action(id: &'static str, label: &str, shortcut: &str, enabled: bool, cx: &mut Context<Editor>, run: fn(&mut Editor)) -> AnyElement {
    let item = menu_item(id, label, shortcut, enabled);
    if !enabled {
        return item.into_any_element();
    }
    item.on_click(cx.listener(move |editor, _, _, cx| {
        editor.menu = None;
        run(editor);
        cx.notify();
    }))
    .into_any_element()
}
