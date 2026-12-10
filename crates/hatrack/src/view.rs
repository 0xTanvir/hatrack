//! The main window: a title bar, the sidebar, and the selected hat or the "No hat" page.
//! While a hat is being made, the "New hat" form takes the place of both. While a hat is
//! being removed, the "Remove hat" dialog lies on top of them.
//!
//! gpui redraws by calling `render` again. The view keeps its data and the selection; every
//! element is rebuilt from those on each call, so there is nothing to keep in sync by hand.

use gpui::{
    Context, Div, ElementId, Entity, FocusHandle, FontWeight, KeyDownEvent, MouseButton,
    SharedString, Stateful, Window, div, prelude::*, px, relative,
};

use crate::model::{self, HatCard, Rack, ToolCard};
use crate::new_hat::{FormEvent, NewHatForm};
use crate::remove_hat::{RemoveEvent, RemoveHatDialog};
use crate::theme::{
    BORDER, BUTTON, CARD, CARD_BORDER, CHROME, DANGER, DIVIDER, GLYPH, GLYPH_BORDER, HOVER, IDLE,
    MUTED, OK, ON_COLOR, PANEL, SELECTED, TEXT, TEXT_CHIP, TEXT_SOFT, WARNING, WINDOW, c,
};
use crate::{CloseWindow, NewHat, Reload, RemoveHat};

/// The font for paths, variables and commands. macOS ships it; Linux and Windows will need
/// their own.
pub const MONO: &str = "Menlo";

const SIDEBAR_WIDTH: f32 = 232.;
/// The horizontal padding of the main pane, one side.
const MAIN_PADDING: f32 = 32.;
const GRID_GAP: f32 = 12.;

pub struct RackView {
    rack: Rack,
    /// The id of the hat on show. `None` shows the "No hat" page.
    selected: Option<String>,
    /// Why the last wear or take off failed.
    error: Option<String>,
    /// The "New hat" form, while it is open.
    form: Option<Entity<NewHatForm>>,
    /// The "Remove hat" dialog, while it is open.
    removing: Option<Entity<RemoveHatDialog>>,
    focus: FocusHandle,
}

impl RackView {
    pub fn new(window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        // Hat files are edited outside the app, so coming back to the window re-reads them.
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.reload(cx);
            }
        })
        .detach();

        // Key bindings reach the view only while something in it has focus.
        let focus = cx.focus_handle();
        focus.focus(window, cx);

        let rack = model::load();
        Self {
            selected: rack.worn.clone(),
            rack,
            error: None,
            form: None,
            removing: None,
            focus,
        }
    }

    fn reload(&mut self, cx: &mut Context<'_, Self>) {
        self.rack = model::load();
        if let Some(form) = &self.form {
            let rack = self.rack.clone();
            form.update(cx, |form, cx| form.set_rack(rack, cx));
        }
        // `notify` tells gpui this view changed and must be rendered again.
        cx.notify();
    }

    fn selected(&self) -> Option<&HatCard> {
        let id = self.selected.as_ref()?;
        self.rack.hats.iter().find(|hat| &hat.id == id)
    }

    fn worn(&self) -> Option<&HatCard> {
        let id = self.rack.worn.as_ref()?;
        self.rack.hats.iter().find(|hat| &hat.id == id)
    }

    /// Wears a hat for the whole machine, or takes the worn one off with `None`.
    fn wear(&mut self, id: Option<String>, cx: &mut Context<'_, Self>) {
        self.error = model::wear(id.as_deref()).err();
        if self.error.is_none() {
            // Taking off goes back to the "No hat" page.
            self.selected = id;
        }
        self.reload(cx);
    }

    /// Whether the form or the dialog is open. Either one has the window's keys.
    fn busy(&self) -> bool {
        self.form.is_some() || self.removing.is_some()
    }

    /// Opens the "New hat" form. It stays until it sends a [`FormEvent`].
    fn open_form(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.busy() {
            return;
        }
        let rack = self.rack.clone();
        let form = cx.new(|cx| NewHatForm::new(rack, window, cx));
        // `subscribe_in` is `subscribe` for a handler that also needs the window.
        cx.subscribe_in(&form, window, Self::form_ended).detach();
        self.form = Some(form);
        cx.notify();
    }

    fn form_ended(
        &mut self,
        _: &Entity<NewHatForm>,
        event: &FormEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Dropping the form drops its fields, and the focus one of them had goes back to the
        // window so that its keys keep working.
        self.form = None;
        self.focus.focus(window, cx);

        if let FormEvent::Created { id, color, wear } = event {
            // The file exists by now. A color or a focus that cannot be saved is shown in the
            // doctor card and the new hat is shown all the same.
            let color = model::set_color(id, *color).err();
            let worn = wear.then(|| model::wear(Some(id)).err()).flatten();
            self.error = color.or(worn);
            self.selected = Some(id.clone());
        }
        self.reload(cx);
    }

    /// Asks before removing the hat on show. Without one, on the "No hat" page, there is
    /// nothing to remove and Cmd-Delete does nothing.
    fn open_removal(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.busy() {
            return;
        }
        let Some(hat) = self.selected() else {
            return;
        };
        match model::removal(hat) {
            Ok(removal) => {
                let dialog = cx.new(|cx| RemoveHatDialog::new(removal, window, cx));
                cx.subscribe_in(&dialog, window, Self::removal_ended)
                    .detach();
                self.removing = Some(dialog);
                cx.notify();
            }
            // The file went away since the last read. The reload shows that.
            Err(err) => {
                self.error = Some(err);
                self.reload(cx);
            }
        }
    }

    fn removal_ended(
        &mut self,
        _: &Entity<RemoveHatDialog>,
        event: &RemoveEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.removing = None;
        self.focus.focus(window, cx);

        if let RemoveEvent::Confirmed { id, purge } = event {
            let position = self.rack.hats.iter().position(|hat| &hat.id == id);
            // An error after the file is gone, such as a state folder that could not be
            // deleted, shows in the doctor card with the hat already gone from the list.
            self.error = model::remove(id, *purge).err();
            self.reload(cx);
            // As in a Mac list, the hat below takes the place of the one removed, or the one
            // above when it was the last. Only when it is really gone: a failed removal keeps
            // the hat on show next to its error.
            if self.selected().is_none()
                && let Some(position) = position
            {
                let hats = &self.rack.hats;
                self.selected = hats
                    .get(position)
                    .or_else(|| hats.last())
                    .map(|hat| hat.id.clone());
            }
        }
        cx.notify();
    }

    /// Cmd-1 to Cmd-9 show the hat in that position.
    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        if self.busy() {
            return;
        }
        let keystroke = &event.keystroke;
        let position = keystroke
            .key
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=9).contains(n));
        if let (true, Some(position)) = (keystroke.modifiers.platform, position)
            && let Some(hat) = self.rack.hats.get(position - 1)
        {
            self.selected = Some(hat.id.clone());
            cx.notify();
        }
    }

    /// The title bar is drawn by the app; macOS only adds the three window buttons on top.
    fn titlebar(&self) -> impl IntoElement + use<> {
        let (color, label) = match self.worn() {
            Some(hat) => (hat.color, format!("wearing {}", hat.id)),
            None => (IDLE, "no hat".to_owned()),
        };

        div()
            .id("titlebar")
            .h(px(44.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_2()
            // Room for the window buttons.
            .pl(px(84.))
            .pr(px(14.))
            .border_b_1()
            .border_color(c(DIVIDER))
            .bg(c(CHROME))
            // A title bar the app draws has to move and zoom the window itself.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
            .on_click(|event, window, _| {
                if event.click_count() == 2 {
                    window.titlebar_double_click();
                }
            })
            .child(square(8., 2., color))
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Hatrack"))
            .child(div().flex_1())
            .child(mono(label, 12.).text_color(c(MUTED)))
    }

    /// One hat in the sidebar: its color, name, the ON badge when worn, and its key.
    fn hat_row(&self, index: usize, hat: &HatCard, cx: &mut Context<'_, Self>) -> Stateful<Div> {
        let id = hat.id.clone();
        let is_selected = self.selected.as_ref() == Some(&hat.id);
        let is_worn = self.rack.worn.as_ref() == Some(&hat.id);

        div()
            .id(("hat", index))
            .h(px(36.))
            .px(px(10.))
            .rounded(px(6.))
            .flex()
            .items_center()
            .gap(px(10.))
            .cursor_pointer()
            .when(is_selected, |row| row.bg(c(SELECTED)))
            .when(!is_selected, |row| row.hover(|style| style.bg(c(HOVER))))
            // `listener` wraps a closure so it gets the view as its first argument.
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selected = Some(id.clone());
                cx.notify();
            }))
            .child(square(10., 3., hat.color))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(hat.name.clone()),
            )
            .when(is_worn, |row| {
                row.child(
                    div()
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .bg(c(hat.color))
                        .text_color(c(ON_COLOR))
                        .text_size(px(10.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("ON"),
                )
            })
            // Only the first nine have a key.
            .when(index < 9, |row| {
                row.child(mono(format!("⌘{}", index + 1), 11.).text_color(c(MUTED)))
            })
    }

    fn sidebar(&self, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let hats = self
            .rack
            .hats
            .iter()
            .enumerate()
            .map(|(index, hat)| self.hat_row(index, hat, cx))
            .collect::<Vec<_>>();

        let installed = self.rack.installed.iter().map(|tool| {
            div()
                .px(px(10.))
                .py(px(2.))
                .flex()
                .items_center()
                .gap_2()
                .child(dot(6., OK))
                .child(
                    mono(tool.executable.clone(), 12.)
                        .flex_1()
                        .min_w(px(0.))
                        .truncate(),
                )
                .children(
                    tool.version
                        .clone()
                        .map(|version| mono(version, 12.).text_color(c(MUTED))),
                )
        });

        div()
            .w(px(SIDEBAR_WIDTH))
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .gap_4()
            .px(px(10.))
            .py_4()
            .border_r_1()
            .border_color(c(DIVIDER))
            .bg(c(CHROME))
            .child(
                div()
                    .id("sidebar-lists")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_5()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(sidebar_label("Hats"))
                            .children(hats)
                            .child(
                                div()
                                    .id("new-hat")
                                    .h(px(36.))
                                    .px(px(10.))
                                    .rounded(px(6.))
                                    .flex()
                                    .items_center()
                                    .gap(px(10.))
                                    .text_color(c(MUTED))
                                    .cursor_pointer()
                                    .hover(|style| style.bg(c(HOVER)))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_form(window, cx);
                                    }))
                                    // As wide as a hat's color square, so the labels line up.
                                    .child(div().w(px(10.)).flex().justify_center().child("+"))
                                    .child("New hat")
                                    .child(div().flex_1())
                                    .child(mono("⌘N", 11.)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(sidebar_label("Tools on PATH"))
                            .when(self.rack.installed.is_empty(), |list| {
                                list.child(
                                    div()
                                        .px(px(10.))
                                        .text_size(px(12.))
                                        .text_color(c(MUTED))
                                        .child("None found."),
                                )
                            })
                            .children(installed),
                    ),
            )
            .child(self.doctor())
    }

    /// The card at the foot of the sidebar: what `hat doctor` can know without a shell.
    fn doctor(&self) -> Div {
        let warnings: Vec<&String> = self.error.iter().chain(&self.rack.warnings).collect();
        let (color, title, body) = if warnings.is_empty() {
            let count = self.rack.hats.len();
            let noun = if count == 1 { "hat" } else { "hats" };
            (
                OK,
                "hat doctor · all good".to_owned(),
                format!("{count} {noun} read."),
            )
        } else {
            let noun = if warnings.len() == 1 {
                "warning"
            } else {
                "warnings"
            };
            let mut lines: Vec<&str> = warnings.iter().take(3).map(|line| line.as_str()).collect();
            let more = format!("and {} more", warnings.len().saturating_sub(3));
            if warnings.len() > 3 {
                lines.push(&more);
            }
            (
                WARNING,
                format!("hat doctor · {} {noun}", warnings.len()),
                lines.join("\n"),
            )
        };

        div()
            .mx(px(4.))
            .p_3()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(6.))
            .border_1()
            .border_color(c(BORDER))
            .rounded(px(8.))
            .text_size(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(dot(8., color))
                    .child(title),
            )
            .child(
                div()
                    .text_color(c(MUTED))
                    .line_height(relative(1.45))
                    .child(body),
            )
    }

    fn main(&self, window: &Window, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        // The grids have no "as many columns as fit", so the view works the number out.
        let width = f32::from(window.viewport_size().width) - SIDEBAR_WIDTH - 2. * MAIN_PADDING;
        let columns = |minimum: f32| columns_that_fit(width, minimum);

        let pane = div()
            .id("main")
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .overflow_y_scroll()
            .px(px(MAIN_PADDING))
            .pt(px(28.))
            .pb(px(MAIN_PADDING))
            .flex()
            .flex_col()
            .gap_6();

        match self.selected() {
            Some(hat) => {
                let is_worn = self.rack.worn.as_ref() == Some(&hat.id);
                pane.child(hat_header(hat, is_worn, cx))
                    .map(|pane| {
                        if hat.tools.is_empty() {
                            // A hat made with the form starts here: tools are set up in
                            // its file, not in the form.
                            return pane.child(
                                panel().p_4().gap_2().child(heading("No tools")).child(
                                    div()
                                        .text_color(c(TEXT_SOFT))
                                        .line_height(relative(1.45))
                                        .child(
                                            "This hat only sets its variables. To have a tool \
                                             act on it, add a [tools.<name>] section with Edit \
                                             TOML; hat then runs hat-<name> with that section \
                                             when a shell puts the hat on.",
                                        ),
                                ),
                            );
                        }
                        pane.child(
                            div()
                                .grid()
                                .grid_cols(columns(300.))
                                .gap(px(GRID_GAP))
                                .children(hat.tools.iter().map(tool_card)),
                        )
                    })
                    .child(environment(hat, is_worn))
            }
            None => pane
                .child(no_hat_header())
                .child(self.wear_cards(columns(240.), cx))
                .child(
                    panel()
                        .p_4()
                        .gap_3()
                        .child(heading("hat has changed nothing"))
                        .child(div().text_color(c(TEXT_SOFT)).line_height(relative(1.45)).child(
                            "No hat is worn for this machine. A shell still picks one from a \
                             pin, a .hat.toml or its directory; every other shell uses your own \
                             settings.",
                        )),
                ),
        }
    }

    /// The "Wear a hat" grid of the "No hat" page.
    fn wear_cards(&self, columns: u16, cx: &mut Context<'_, Self>) -> Div {
        let section = div().flex().flex_col().gap_3().child(heading("Wear a hat"));
        if self.rack.hats.is_empty() {
            return section
                .child(div().text_color(c(MUTED)).child(format!(
                    "No hats yet. A hat is a file named <id>.toml in {}.",
                    self.rack.hats_dir
                )))
                .child(
                    div().flex().child(
                        button("first-hat", "New hat").on_click(
                            cx.listener(|this, _, window, cx| this.open_form(window, cx)),
                        ),
                    ),
                );
        }

        let cards = self.rack.hats.iter().enumerate().map(|(index, hat)| {
            let id = hat.id.clone();
            let tools: Vec<&str> = hat.tools.iter().map(|tool| tool.name.as_str()).collect();

            div()
                .id(("wear", index))
                .p_4()
                .flex()
                .flex_col()
                .gap(px(14.))
                .border_1()
                .border_color(c(CARD_BORDER))
                .rounded(px(10.))
                .bg(c(CARD))
                .cursor_pointer()
                .hover(|style| style.border_color(c(IDLE)))
                .on_click(cx.listener(move |this, _, _, cx| this.wear(Some(id.clone()), cx)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(square(12., 3., hat.color))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_size(px(15.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(hat.name.clone()),
                        )
                        .when(index < 9, |row| {
                            row.child(mono(format!("⌘{}", index + 1), 11.).text_color(c(MUTED)))
                        }),
                )
                .child(mono(match_summary(hat), 11.5).text_color(c(MUTED)))
                .child(
                    mono(
                        if tools.is_empty() {
                            "no tools".to_owned()
                        } else {
                            tools.join(" · ")
                        },
                        11.5,
                    )
                    .text_color(c(TEXT_SOFT)),
                )
        });

        section.child(
            div()
                .grid()
                .grid_cols(columns)
                .gap(px(GRID_GAP))
                .children(cards),
        )
    }
}

impl Render for RackView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        div()
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Reload, _, cx| this.reload(cx)))
            .on_action(cx.listener(|this, _: &NewHat, window, cx| {
                this.open_form(window, cx);
            }))
            .on_action(cx.listener(|this, _: &RemoveHat, window, cx| {
                this.open_removal(window, cx);
            }))
            .on_action(|_: &CloseWindow, window, _| window.remove_window())
            .on_key_down(cx.listener(Self::key_down))
            .size_full()
            .flex()
            .flex_col()
            .bg(c(WINDOW))
            .text_color(c(TEXT))
            .text_size(px(13.))
            .child(self.titlebar())
            .child(
                div()
                    .flex()
                    .flex_1()
                    // Without a minimum of zero a flex child cannot be smaller than its content,
                    // and the panes would grow past the window and never scroll.
                    .min_h(px(0.))
                    .map(|body| match &self.form {
                        // An entity that implements `Render` can be a child like any element.
                        Some(form) => body.child(form.clone()),
                        None => body.child(self.sidebar(cx)).child(self.main(window, cx)),
                    })
                    // The dialog places itself over the sidebar and the page. It is the last
                    // child, so it is drawn on top.
                    .children(self.removing.clone()),
            )
    }
}

/// How many columns of at least `minimum` pixels fit in `width`, between one and four.
fn columns_that_fit(width: f32, minimum: f32) -> u16 {
    let fit = ((width + GRID_GAP) / (minimum + GRID_GAP)).floor();
    // The clamp makes the conversion exact.
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let columns = fit.clamp(1., 4.) as u16;
    columns
}

/// How a shell comes to pick this hat by itself.
fn match_summary(hat: &HatCard) -> String {
    if hat.paths.is_empty() {
        "no paths · worn or pinned by name".to_owned()
    } else {
        format!("paths {}", hat.paths.join(", "))
    }
}

/// The name, file and state of a hat, with its buttons.
fn hat_header(hat: &HatCard, is_worn: bool, cx: &mut Context<'_, RackView>) -> Div {
    let badge = if is_worn {
        chip("Worn · whole machine")
            .bg(c(hat.color))
            .text_color(c(ON_COLOR))
    } else {
        chip("Not worn").bg(c(SELECTED)).text_color(c(TEXT_CHIP))
    };
    let file = hat.file.clone();
    let wear = (!is_worn).then(|| hat.id.clone());
    let wear_label: SharedString = if is_worn {
        "Take off".into()
    } else {
        format!("Wear {}", hat.id).into()
    };

    div()
        .flex()
        .items_start()
        .gap_4()
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_3()
                        .child(square(14., 4., hat.color))
                        .child(title(hat.name.clone()))
                        .child(
                            mono(hat.file_name.clone(), 12.)
                                .px_2()
                                .py(px(3.))
                                .border_1()
                                .border_color(c(BORDER))
                                .rounded(px(5.))
                                .text_color(c(TEXT_CHIP)),
                        )
                        .child(badge),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .text_color(c(MUTED))
                        .child(mono("why", 12.).text_color(c(TEXT_CHIP)))
                        .child(mono(match_summary(hat), 12.))
                        .child(mono("·", 12.))
                        .child(mono(format!("fingerprint {}", hat.fingerprint), 12.)),
                ),
        )
        .child(
            div()
                .flex()
                .flex_shrink_0()
                .gap_2()
                .child(
                    button("remove", "Remove…")
                        .text_color(c(DANGER))
                        .on_click(cx.listener(|this, _, window, cx| this.open_removal(window, cx))),
                )
                .child(
                    button("edit", "Edit TOML")
                        .on_click(cx.listener(move |_, _, _, cx| cx.open_with_system(&file))),
                )
                .child(
                    primary_button("wear", wear_label, hat.color)
                        .on_click(cx.listener(move |this, _, _, cx| this.wear(wear.clone(), cx))),
                ),
        )
}

fn no_hat_header() -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .size(px(14.))
                        .rounded(px(4.))
                        .border_1()
                        .border_dashed()
                        .border_color(c(MUTED)),
                )
                .child(title("No hat"))
                .child(
                    chip("Nothing worn")
                        .bg(c(SELECTED))
                        .text_color(c(TEXT_CHIP)),
                ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .text_color(c(MUTED))
                .child(mono("why", 12.).text_color(c(TEXT_CHIP)))
                .child(mono(
                    "no hat worn · shells still pick one from their directory or .hat.toml",
                    12.,
                )),
        )
}

/// One `[tools.<name>]` section: whether its executable is installed, then its settings.
fn tool_card(tool: &ToolCard) -> Div {
    let (status, color) = if tool.location.is_some() {
        ("installed", OK)
    } else {
        ("missing", WARNING)
    };
    let glyph: String = tool.name.chars().take(4).collect();
    let foot = tool
        .location
        .clone()
        .unwrap_or_else(|| format!("{} is not on PATH", tool.executable));

    let rows = tool.settings.iter().map(|(key, value)| {
        div()
            .flex()
            .gap(px(10.))
            .child(
                mono(key.clone(), 11.5)
                    .w(px(128.))
                    .flex_shrink_0()
                    .truncate()
                    .text_color(c(MUTED)),
            )
            .child(mono(value.clone(), 11.5).flex_1().min_w(px(0.)).truncate())
    });

    div()
        .p_4()
        .flex()
        .flex_col()
        .gap_3()
        .border_1()
        .border_color(c(CARD_BORDER))
        .rounded(px(10.))
        .bg(c(CARD))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    mono(glyph, 11.)
                        .w(px(38.))
                        .h(px(30.))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(7.))
                        .border_1()
                        .border_color(c(GLYPH_BORDER))
                        .bg(c(GLYPH)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(tool.name.clone()),
                        )
                        .child(mono(tool.executable.clone(), 11.).text_color(c(MUTED))),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(color))
                        .child(dot(6., color))
                        .child(status),
                ),
        )
        .when(tool.settings.is_empty(), |card| {
            card.child(
                div()
                    .text_size(px(12.))
                    .text_color(c(MUTED))
                    .child("No settings."),
            )
        })
        .child(div().flex().flex_col().gap_1().children(rows))
        .child(div().flex_1())
        .child(
            mono(foot, 11.)
                .pt(px(10.))
                .border_t_1()
                .border_color(c(DIVIDER))
                .truncate()
                .text_color(c(MUTED)),
        )
}

/// The variables the hat's `[env]` section sets. What its tools add is only known to a
/// shell, after it has run them.
fn environment(hat: &HatCard, is_worn: bool) -> Div {
    let count = hat.env.len();
    let noun = if count == 1 { "variable" } else { "variables" };
    let heading_text = if is_worn {
        format!("Environment · {count} {noun} set")
    } else {
        format!("Environment · would set {count} {noun}")
    };

    let cell =
        |text: String, share: f32| mono(text, 12.).w(relative(share)).min_w(px(0.)).truncate();
    let header = table_row()
        .text_color(c(MUTED))
        .child(cell("Variable".to_owned(), 0.3))
        .child(cell("Value".to_owned(), 0.5))
        .child(cell("Set by".to_owned(), 0.2));
    let rows = hat.env.iter().map(|(name, value)| {
        table_row()
            .border_t_1()
            .border_color(c(CARD_BORDER))
            .child(cell(name.clone(), 0.3).font_weight(FontWeight::MEDIUM))
            .child(cell(value.clone(), 0.5).text_color(c(TEXT_SOFT)))
            .child(cell("env".to_owned(), 0.2).text_color(c(hat.color)))
    });

    panel()
        .child(
            div()
                .px(px(14.))
                .py_3()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_3()
                .border_b_1()
                .border_color(c(CARD_BORDER))
                .child(heading(heading_text))
                .child(div().text_size(px(12.)).text_color(c(MUTED)).child(
                    "Leaving restores the previous value only where the variable still equals what hat set.",
                )),
        )
        .child(header)
        .children(rows)
        .when(hat.env.is_empty(), |panel| {
            panel.child(
                table_row()
                    .border_t_1()
                    .border_color(c(CARD_BORDER))
                    .text_size(px(12.))
                    .text_color(c(MUTED))
                    .child("This hat's [env] section sets no variables."),
            )
        })
}

fn table_row() -> Div {
    div().px(px(14.)).py(px(9.)).flex().gap_3()
}

/// A bordered block the width of the pane.
fn panel() -> Div {
    div()
        .flex()
        .flex_col()
        .border_1()
        .border_color(c(CARD_BORDER))
        .rounded(px(10.))
        .bg(c(PANEL))
        .overflow_hidden()
}

fn title(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(28.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

fn heading(text: impl Into<SharedString>) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).child(text.into())
}

fn sidebar_label(text: &str) -> Div {
    div()
        .px(px(10.))
        .pb_2()
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(MUTED))
        .child(text.to_uppercase())
}

/// A small rounded label, such as "Not worn".
fn chip(text: &'static str) -> Div {
    div()
        .px_2()
        .py(px(3.))
        .rounded(px(5.))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .child(text)
}

/// Text in the monospace font.
pub fn mono(text: impl Into<SharedString>, size: f32) -> Div {
    div()
        .font_family(MONO)
        .text_size(px(size))
        .child(text.into())
}

/// The colored square that stands for a hat.
pub fn square(size: f32, radius: f32, color: u32) -> Div {
    div()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(radius))
        .bg(c(color))
}

pub fn dot(size: f32, color: u32) -> Div {
    square(size, size / 2., color)
}

/// A button is a `div` that looks like one. It needs an id to receive clicks.
pub fn button(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Stateful<Div> {
    button_shape(id, text)
        .border_color(c(BORDER))
        .bg(c(BUTTON))
        .hover(|style| style.bg(c(HOVER)))
}

/// The button that wears a hat, in the hat's color.
pub fn primary_button(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    color: u32,
) -> Stateful<Div> {
    button_shape(id, text)
        .px_4()
        .border_color(c(color))
        .bg(c(color))
        .text_color(c(ON_COLOR))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|style| style.opacity(0.9))
}

/// What every button shares. The colors and the hover style are left to the caller, because
/// gpui accepts only one hover style per element and panics on a second.
fn button_shape(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(34.))
        .px(px(14.))
        .flex()
        .items_center()
        .rounded(px(6.))
        .border_1()
        .cursor_pointer()
        .child(text.into())
}
