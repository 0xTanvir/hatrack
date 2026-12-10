//! The dialog that asks before a hat is removed. It lists each path and whether it is
//! deleted or kept, and offers to delete the hat's state folder too.
//!
//! The dialog removes nothing. It tells the window what was decided with a [`RemoveEvent`],
//! and the window removes the hat, as it wears one: an error then shows in the doctor card.

use gpui::{
    App, Context, Div, EventEmitter, FocusHandle, FontWeight, KeyBinding, SharedString, Window,
    actions, div, prelude::*, px, relative, rgba,
};

use crate::model::Removal;
use crate::theme::{
    CARD_BORDER, DANGER, DIALOG, DIALOG_FOOT, DIVIDER, FIELD_BORDER, HOVER, MUTED, ON_COLOR,
    SCRIM_RGBA, TEXT_SOFT, WARNING, WINDOW, c,
};
use crate::view::{button, dot, mono, primary_button, square};

actions!(remove_hat, [Cancel, Confirm]);

const KEY_CONTEXT: &str = "RemoveHat";

pub fn bind_keys(cx: &mut App) {
    let at = Some(KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("escape", Cancel, at),
        KeyBinding::new("enter", Confirm, at),
    ]);
}

/// How the dialog ended.
pub enum RemoveEvent {
    Cancelled,
    /// Remove the hat, and with `purge` its state folder.
    Confirmed {
        id: String,
        purge: bool,
    },
}

pub struct RemoveHatDialog {
    removal: Removal,
    /// Whether the state folder goes too. It starts off: tools keep logins there.
    purge: bool,
    focus: FocusHandle,
}

impl EventEmitter<RemoveEvent> for RemoveHatDialog {}

impl RemoveHatDialog {
    pub fn new(removal: Removal, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        // The dialog takes the focus so that its keys work, and so that the window's own keys,
        // such as Cmd-1, do not reach the page behind it.
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            removal,
            purge: false,
            focus,
        }
    }

    fn confirm(&mut self, cx: &mut Context<'_, Self>) {
        cx.emit(RemoveEvent::Confirmed {
            id: self.removal.id.clone(),
            purge: self.purge,
        });
    }

    fn header(&self) -> Div {
        div()
            .flex()
            .items_center()
            .gap(px(14.))
            .px(px(22.))
            .py(px(18.))
            .border_b_1()
            .border_color(c(CARD_BORDER))
            .child(square(14., 4., self.removal.color))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("Remove {}?", self.removal.name)),
                    )
                    .child(
                        mono(format!("{}.toml", self.removal.id), 12.)
                            .truncate()
                            .text_color(c(MUTED)),
                    ),
            )
    }

    fn body(&self, cx: &mut Context<'_, Self>) -> Div {
        let id = &self.removal.id;
        let mut paths = div()
            .flex()
            .flex_col()
            .border_1()
            .border_color(c(CARD_BORDER))
            .rounded(px(8.))
            .bg(c(WINDOW))
            .overflow_hidden()
            .child(path_row(true, self.removal.file.clone()));
        if let Some(state_dir) = &self.removal.state_dir {
            paths = paths.child(
                path_row(self.purge, state_dir.clone())
                    .border_t_1()
                    .border_color(c(DIVIDER)),
            );
        }

        div()
            .p(px(22.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .text_color(c(TEXT_SOFT))
                    .line_height(relative(1.5))
                    .child(format!(
                        "Shells that wear {id} take it off at their next prompt. A pin or a \
                         .hat.toml that names {id} fails until it is changed."
                    )),
            )
            .child(paths)
            .when(self.removal.state_dir.is_some(), |body| {
                body.child(self.checkbox(cx))
            })
            .when(self.removal.worn, |body| {
                body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_size(px(12.))
                        .text_color(c(WARNING))
                        .child(dot(6., WARNING))
                        .child(format!(
                            "{} is worn for the whole machine. Removing it takes it off.",
                            self.removal.name
                        )),
                )
            })
    }

    /// "Also delete the state folder". Clicking the box or its text toggles it.
    fn checkbox(&self, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let checked = self.purge;
        let box_ = div()
            .size(px(16.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .border_1()
            .map(|box_| {
                if checked {
                    box_.border_color(c(DANGER))
                        .bg(c(DANGER))
                        .text_color(c(ON_COLOR))
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .child("✓")
                } else {
                    box_.border_color(c(FIELD_BORDER)).bg(c(WINDOW))
                }
            });

        div()
            .id("purge")
            .flex()
            .items_start()
            .gap(px(10.))
            .mx(px(-6.))
            .px(px(6.))
            .py(px(6.))
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|style| style.bg(c(HOVER)))
            .on_click(cx.listener(|this, _, _, cx| {
                this.purge = !this.purge;
                cx.notify();
            }))
            .child(div().pt(px(1.)).child(box_))
            .child(
                // Without a minimum width of zero the text would not wrap, and would run out
                // of the dialog.
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child("Also delete the state folder")
                    .child(
                        div()
                            .text_size(px(12.))
                            .line_height(relative(1.45))
                            .text_color(c(MUTED))
                            .child(format!(
                                "Its tools keep files there, such as a login. Kept, it is \
                                 used again by a new hat with the id {}.",
                                self.removal.id
                            )),
                    ),
            )
    }

    fn footer(cx: &mut Context<'_, Self>) -> Div {
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(22.))
            .py(px(14.))
            .border_t_1()
            .border_color(c(CARD_BORDER))
            .bg(c(DIALOG_FOOT))
            .child(
                div()
                    .flex_1()
                    .text_size(px(12.))
                    .text_color(c(MUTED))
                    .child("This cannot be undone."),
            )
            .child(
                button("cancel", "Cancel")
                    .bg(c(DIALOG_FOOT))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(RemoveEvent::Cancelled))),
            )
            .child(
                primary_button("remove", "Remove", DANGER)
                    .on_click(cx.listener(|this, _, _, cx| this.confirm(cx))),
            )
    }
}

impl Render for RemoveHatDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        div()
            .track_focus(&self.focus)
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(|_, _: &Cancel, _, cx| cx.emit(RemoveEvent::Cancelled)))
            .on_action(cx.listener(|this, _: &Confirm, _, cx| this.confirm(cx)))
            // The dialog lies on top of the page. `occlude` keeps the pointer from reaching
            // the page through it, so a click beside the dialog does nothing.
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .p_6()
            .bg(rgba(SCRIM_RGBA))
            .child(
                div()
                    .w_full()
                    .max_w(px(500.))
                    .flex()
                    .flex_col()
                    .border_1()
                    .border_color(c(FIELD_BORDER))
                    .rounded(px(14.))
                    .bg(c(DIALOG))
                    .overflow_hidden()
                    .child(self.header())
                    .child(self.body(cx))
                    .child(Self::footer(cx)),
            )
    }
}

/// One path and what happens to it: `delete` in red, or `keep`.
fn path_row(deleted: bool, path: impl Into<SharedString>) -> Div {
    let (verb, color) = if deleted {
        ("delete", DANGER)
    } else {
        ("keep", MUTED)
    };
    div()
        .flex()
        .items_center()
        .gap_3()
        .px_3()
        .py(px(9.))
        .child(
            mono(verb, 11.5)
                .w(px(48.))
                .flex_shrink_0()
                .text_color(c(color)),
        )
        .child(
            mono(path.into(), 12.)
                .flex_1()
                .min_w(px(0.))
                .truncate()
                .when(!deleted, |path| path.text_color(c(MUTED))),
        )
}
