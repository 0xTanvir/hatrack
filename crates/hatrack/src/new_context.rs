//! The "New context" form: a name, an id, a color, the paths that select the context and the
//! variables it sets, next to the file they make.
//!
//! The form has no settings for tools. A tool's settings are a `[tools.<name>]` section the
//! tool defines, and they belong to a context that exists: its page shows them.
//!
//! The form is its own view. It tells the window what happened with a [`FormEvent`] and the
//! window decides what to show next.

use gpui::{
    App, Context, Div, ElementId, Entity, EventEmitter, Focusable, FontWeight, KeyBinding,
    MouseButton, PathPromptOptions, SharedString, Stateful, Window, actions, div, prelude::*, px,
    relative,
};

use crate::model::{self, Form, PALETTE, Rack, Review};
use crate::text_input::{Changed, TextInput};
use crate::theme::{
    ACCENT, BACKDROP, CARD_BORDER, DIALOG, DIALOG_FOOT, DIVIDER, FIELD_BORDER, HOVER, LINE_NUMBER,
    LINK, MUTED, OK, RING, TEXT, TEXT_CHIP, TOML_SECTION, TOML_VALUE, WARNING, WARNING_BORDER,
    WINDOW, c,
};
use crate::view::{button, dot, mono, primary_button, square};

actions!(
    new_context,
    [Cancel, Create, CreateAndWear, FocusNext, FocusPrevious]
);

const KEY_CONTEXT: &str = "NewContext";

/// Below this window width the preview goes under the fields.
const WIDE: f32 = 900.;

pub fn bind_keys(cx: &mut App) {
    let at = Some(KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("escape", Cancel, at),
        KeyBinding::new("enter", Create, at),
        KeyBinding::new("cmd-enter", CreateAndWear, at),
        KeyBinding::new("tab", FocusNext, at),
        KeyBinding::new("shift-tab", FocusPrevious, at),
    ]);
}

/// How the form ended.
pub enum FormEvent {
    Cancelled,
    /// The context file was written.
    Created {
        id: String,
        color: u32,
        wear: bool,
    },
}

pub struct NewContextForm {
    /// The contexts that exist, to check the form against.
    rack: Rack,
    name: Entity<TextInput>,
    id: Entity<TextInput>,
    /// The id the name last gave. While the id field still holds it, the id follows the name.
    id_from_name: String,
    color: u32,
    /// One field per `[match].paths` entry. There is always at least one row.
    paths: Vec<Entity<TextInput>>,
    /// A name field and a value field per `[env]` variable.
    env: Vec<(Entity<TextInput>, Entity<TextInput>)>,
    /// The fields, checked. It is worked out when a field changes, not on every render.
    review: Review,
    /// Why the last save failed.
    error: Option<String>,
}

impl EventEmitter<FormEvent> for NewContextForm {}

impl NewContextForm {
    pub fn new(rack: Rack, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let name = cx.new(|cx| TextInput::new("Acme Corp", cx));
        let id = cx.new(|cx| TextInput::new("acme-corp", cx).mono());
        // `subscribe` calls back for every event the other entity sends. `detach` keeps the
        // subscription for as long as both entities live; without it, it would end here.
        cx.subscribe(&name, |this, _, _: &Changed, cx| this.name_changed(cx))
            .detach();
        cx.subscribe(&id, |this, _, _: &Changed, cx| this.refresh(cx))
            .detach();

        window.focus(&name.focus_handle(cx), cx);
        let mut form = Self {
            color: rack.free_color(),
            rack,
            name,
            id,
            id_from_name: String::new(),
            paths: Vec::new(),
            env: Vec::new(),
            review: Review::default(),
            error: None,
        };
        form.add_path(cx);
        form.add_variable(cx);
        form
    }

    /// Takes the contexts as they are now. The window re-reads them when it becomes active,
    /// and a file made meanwhile can take the id or a path this form holds.
    pub fn set_rack(&mut self, rack: Rack, cx: &mut Context<'_, Self>) {
        self.rack = rack;
        self.refresh(cx);
    }

    /// A text field whose changes are checked as they are typed.
    fn field(placeholder: &'static str, cx: &mut Context<'_, Self>) -> Entity<TextInput> {
        let field = cx.new(|cx| TextInput::new(placeholder, cx).mono());
        cx.subscribe(&field, |this, _, _: &Changed, cx| this.refresh(cx))
            .detach();
        field
    }

    fn add_path(&mut self, cx: &mut Context<'_, Self>) {
        self.paths.push(Self::field("~/work/acme", cx));
        self.refresh(cx);
    }

    fn remove_path(&mut self, row: usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.paths.remove(row);
        if self.paths.is_empty() {
            self.add_path(cx);
        }
        // The row that moved up into the gap gets the focus, or the last row. The removed
        // field may have had it, and with the focus on nothing the form's keys would stop.
        let next = &self.paths[row.min(self.paths.len() - 1)];
        window.focus(&next.focus_handle(cx), cx);
        self.refresh(cx);
    }

    fn add_variable(&mut self, cx: &mut Context<'_, Self>) {
        self.env
            .push((Self::field("NAME", cx), Self::field("value", cx)));
        self.refresh(cx);
    }

    fn remove_variable(&mut self, row: usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.env.remove(row);
        if self.env.is_empty() {
            self.add_variable(cx);
        }
        let (next, _) = &self.env[row.min(self.env.len() - 1)];
        window.focus(&next.focus_handle(cx), cx);
        self.refresh(cx);
    }

    fn name_changed(&mut self, cx: &mut Context<'_, Self>) {
        let from_name = model::slug(self.name.read(cx).text());
        // An id typed by hand is kept. An empty one, or one that still is what the name gave,
        // follows the name.
        let id = self.id.read(cx).text();
        if id.is_empty() || id == self.id_from_name {
            self.id
                .update(cx, |id, cx| id.set_text(from_name.clone(), cx));
        }
        self.id_from_name = from_name;
        self.refresh(cx);
    }

    /// Checks the fields again.
    fn refresh(&mut self, cx: &mut Context<'_, Self>) {
        let text = |field: &Entity<TextInput>| field.read(cx).text().to_owned();
        let form = Form {
            name: text(&self.name),
            id: text(&self.id),
            paths: self.paths.iter().map(text).collect(),
            env: self
                .env
                .iter()
                .map(|(name, value)| (text(name), text(value)))
                .collect(),
        };
        self.review = model::review(&form, &self.rack);
        self.error = None;
        cx.notify();
    }

    /// Opens the system's folder dialog and puts the chosen folder in a path row.
    fn choose_folder(&mut self, row: usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(field) = self.paths.get(row).cloned() else {
            return;
        };
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        // The dialog answers later, so the rest runs as a task on the window. Nothing is
        // changed when the dialog is cancelled or the form is gone by then.
        cx.spawn_in(window, async move |_, cx| {
            if let Ok(Ok(Some(folders))) = chosen.await
                && let Some(folder) = folders.first()
            {
                let text = model::tilde(folder);
                field.update(cx, |field, cx| field.set_text(text, cx));
            }
        })
        .detach();
    }

    fn save(&mut self, wear: bool, cx: &mut Context<'_, Self>) {
        // The check may be from before another program wrote a context file.
        self.refresh(cx);
        if !self.review.can_save() {
            return;
        }
        match model::create(&self.review.draft) {
            Ok(()) => cx.emit(FormEvent::Created {
                id: self.review.draft.id.clone(),
                color: self.color,
                wear,
            }),
            Err(err) => {
                self.error = Some(err);
                cx.notify();
            }
        }
    }

    /// A text field with its border. The border says three things: nothing, "this has
    /// focus" and "this value has a problem".
    fn bordered(field: &Entity<TextInput>, problem: bool, window: &Window, cx: &App) -> Div {
        let color = if field.focus_handle(cx).is_focused(window) {
            ACCENT
        } else if problem {
            WARNING_BORDER
        } else {
            FIELD_BORDER
        };
        div()
            .flex_1()
            .min_w(px(0.))
            .h(px(34.))
            .border_1()
            .border_color(c(color))
            .rounded(px(6.))
            .bg(c(WINDOW))
            .overflow_hidden()
            .child(field.clone())
    }

    fn header(&self, cx: &mut Context<'_, Self>) -> Div {
        let file = if self.review.file.is_empty() {
            format!("writes {}/<id>.toml", self.rack.contexts_dir)
        } else {
            format!("writes {}", self.review.file)
        };

        div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(14.))
            .px(px(22.))
            .py(px(18.))
            .border_b_1()
            .border_color(c(CARD_BORDER))
            .child(square(14., 4., self.color))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("New context"),
                    )
                    .child(mono(file, 12.).truncate().text_color(c(MUTED))),
            )
            .child(
                icon_button("close", "×")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(FormEvent::Cancelled))),
            )
    }

    fn basics(&self, wide: bool, window: &Window, cx: &mut Context<'_, Self>) -> Div {
        let swatches = PALETTE.into_iter().enumerate().map(|(index, color)| {
            // The ring is always there and takes the swatch's own color when it is not
            // picked, so picking a color does not change any size.
            let ring = if color == self.color { RING } else { color };
            div()
                .id(("swatch", index))
                .size(px(26.))
                .rounded(px(7.))
                .border_2()
                .border_color(c(ring))
                .bg(c(color))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.color = color;
                    cx.notify();
                }))
        });

        section("Basics")
            .child(
                div()
                    .grid()
                    .grid_cols(if wide { 2 } else { 1 })
                    .gap_3()
                    .child(labeled(
                        label("Name"),
                        Self::bordered(&self.name, false, window, cx),
                    ))
                    .child(labeled(
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(label("ID"))
                            .child(note("· a-z, 0-9, dashes")),
                        Self::bordered(&self.id, self.review.id.is_some(), window, cx),
                    )),
            )
            .children(self.review.id.clone().map(problem))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(10.))
                    .child(label("Color").w(px(44.)))
                    .children(swatches)
                    .child(note("Kept by the app, not in the TOML")),
            )
    }

    fn matching(&self, window: &Window, cx: &mut Context<'_, Self>) -> Div {
        let rows = self.paths.iter().enumerate().map(|(row, field)| {
            let has_problem = self.review.paths.get(row).is_some_and(Option::is_some);
            div()
                .flex()
                .gap_2()
                .child(Self::bordered(field, has_problem, window, cx))
                .child(
                    button(("choose", row), "Choose folder…")
                        .flex_shrink_0()
                        .text_size(px(12.))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.choose_folder(row, window, cx);
                        })),
                )
                .child(icon_button(("remove-path", row), "×").on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.remove_path(row, window, cx);
                    },
                )))
        });

        let problems: Vec<String> = self.review.paths.iter().flatten().cloned().collect();
        let status = if !problems.is_empty() {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .children(problems.into_iter().map(problem))
        } else if self.review.draft.paths.is_empty() {
            div().child(note(
                "With no path, the context applies when it is worn, pinned with hat wear, or \
                 named by a .hat.toml.",
            ))
        } else if !self.review.nested.is_empty() {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .children(self.review.nested.iter().cloned().map(note))
        } else {
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(dot(6., OK))
                .child(note(
                    "No overlap with other contexts. Repos can also opt in with a .hat.toml.",
                ))
        };

        section("Match")
            .children(rows)
            .child(
                link("add-path", "+ Add path")
                    // The new row is the one to type in next.
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.add_path(cx);
                        if let Some(field) = this.paths.last() {
                            window.focus(&field.focus_handle(cx), cx);
                        }
                    })),
            )
            .child(status)
    }

    fn environment(&self, window: &Window, cx: &mut Context<'_, Self>) -> Div {
        let rows = self.env.iter().enumerate().map(|(row, (name, value))| {
            let has_problem = self.review.env.get(row).is_some_and(Option::is_some);
            div()
                .flex()
                .gap_2()
                .child(
                    // Five columns: two for the name and three for the value.
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .grid()
                        .grid_cols(5)
                        .gap_2()
                        .child(Self::bordered(name, has_problem, window, cx).col_span(2))
                        .child(Self::bordered(value, false, window, cx).col_span(3)),
                )
                .child(
                    icon_button(("remove-variable", row), "×").on_click(cx.listener(
                        move |this, _, window, cx| {
                            this.remove_variable(row, window, cx);
                        },
                    )),
                )
        });
        let problems = self.review.env.iter().flatten().cloned().map(problem);

        section("Environment")
            .children(rows)
            .children(problems)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(link("add-variable", "+ Add variable").on_click(cx.listener(
                        |this, _, window, cx| {
                            this.add_variable(cx);
                            if let Some((name, _)) = this.env.last() {
                                window.focus(&name.focus_handle(cx), cx);
                            }
                        },
                    )))
                    .child(note(
                        "Values may start with ~ and use {state_dir}, this context's own folder.",
                    )),
            )
    }

    /// The file the fields make, as it will be written.
    fn preview(&self, wide: bool) -> Div {
        let lines = self.review.toml.lines().enumerate().map(|(index, line)| {
            let color = if line.starts_with('[') {
                TOML_SECTION
            } else if line.starts_with("schema") {
                MUTED
            } else {
                TOML_VALUE
            };
            div()
                .h(px(20.))
                .flex()
                .items_center()
                .gap(px(14.))
                .child(
                    mono((index + 1).to_string(), 12.)
                        .w(px(18.))
                        .flex_shrink_0()
                        .flex()
                        .justify_end()
                        .text_color(c(LINE_NUMBER)),
                )
                .child(
                    mono(line.to_owned(), 12.)
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .text_color(c(color)),
                )
        });
        let file = if self.review.draft.id.is_empty() {
            "<id>.toml".to_owned()
        } else {
            format!("{}.toml", self.review.draft.id)
        };

        div()
            .flex()
            .flex_col()
            .bg(c(WINDOW))
            .border_color(c(CARD_BORDER))
            // Beside the fields the preview has a fixed width; under them it has theirs.
            .map(|preview| {
                if wide {
                    preview.w(px(340.)).flex_shrink_0().border_l_1()
                } else {
                    preview.border_t_1()
                }
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px(px(18.))
                    .py(px(14.))
                    .border_b_1()
                    .border_color(c(DIVIDER))
                    .child(section_label("Preview").flex_shrink_0())
                    .child(div().flex_1())
                    .child(
                        mono(file, 11.)
                            .min_w(px(0.))
                            .truncate()
                            .text_color(c(MUTED)),
                    ),
            )
            .child(div().px(px(18.)).py_4().flex().flex_col().children(lines))
            .child(div().flex_1())
            .child(
                div()
                    .mx(px(18.))
                    .mb(px(18.))
                    .px_3()
                    .py(px(10.))
                    .border_1()
                    .border_color(c(CARD_BORDER))
                    .rounded(px(8.))
                    .text_size(px(12.))
                    .line_height(relative(1.5))
                    .text_color(c(MUTED))
                    .child(
                        "Tools are not set up here. Once the context exists, add a \
                         [tools.<name>] section to its file with Edit TOML on its page.",
                    ),
            )
    }

    fn footer(&self, cx: &mut Context<'_, Self>) -> Div {
        let problems = self.review.problems();
        let (status, color) = if let Some(error) = &self.error {
            (error.clone(), WARNING)
        } else if let Some(other) = &self.review.other {
            (other.clone(), WARNING)
        } else if problems == 1 {
            ("1 problem to fix before saving".to_owned(), WARNING)
        } else if problems > 1 {
            (format!("{problems} problems to fix before saving"), WARNING)
        } else if !self.review.complete {
            ("A context needs a name and an id.".to_owned(), MUTED)
        } else {
            (String::new(), MUTED)
        };

        let can_save = self.review.can_save();
        // A button that cannot be used is dimmed and gets no click handler.
        let save = |id: &'static str, wear: bool, cx: &mut Context<'_, Self>| {
            let base = if wear {
                primary_button(id, "Create and wear", self.color)
            } else {
                button(id, "Create")
            };
            if can_save {
                base.on_click(cx.listener(move |this, _, _, cx| this.save(wear, cx)))
            } else {
                base.opacity(0.4).cursor_default()
            }
        };

        div()
            .flex_shrink_0()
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
                    .min_w(px(0.))
                    .truncate()
                    .text_size(px(12.))
                    .text_color(c(color))
                    .child(status),
            )
            .child(
                button("cancel", "Cancel")
                    .bg(c(DIALOG_FOOT))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(FormEvent::Cancelled))),
            )
            .child(save("create", false, cx))
            .child(save("create-and-wear", true, cx))
    }
}

impl Render for NewContextForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let wide = f32::from(window.viewport_size().width) >= WIDE;

        let fields = div()
            .flex_1()
            .min_w(px(0.))
            .p(px(22.))
            .flex()
            .flex_col()
            .gap(px(26.))
            .child(self.basics(wide, window, cx))
            .child(self.matching(window, cx))
            .child(self.environment(window, cx));

        div()
            .key_context(KEY_CONTEXT)
            // The form's keys apply while the focus is inside this element, which means in
            // one of its fields. A click moves the focus to the nearest element around it that
            // takes focus, and for a button or the dialog's background that is the window's
            // own view, outside the form. `prevent_default` stops the click there. A field is
            // further in, hears the click first and still takes the focus.
            .on_mouse_down(MouseButton::Left, |_, window, _| {
                window.prevent_default();
            })
            .on_action(cx.listener(|_, _: &Cancel, _, cx| cx.emit(FormEvent::Cancelled)))
            .on_action(cx.listener(|this, _: &Create, _, cx| this.save(false, cx)))
            .on_action(cx.listener(|this, _: &CreateAndWear, _, cx| this.save(true, cx)))
            .on_action(|_: &FocusNext, window, cx| window.focus_next(cx))
            .on_action(|_: &FocusPrevious, window, cx| window.focus_prev(cx))
            .size_full()
            .flex()
            .justify_center()
            .items_start()
            .px_6()
            .py_8()
            .bg(c(BACKDROP))
            .child(
                div()
                    .w_full()
                    .max_w(px(1080.))
                    // The dialog is never taller than the window: its middle scrolls, and the
                    // header and the buttons stay in view.
                    .max_h_full()
                    .flex()
                    .flex_col()
                    .border_1()
                    .border_color(c(FIELD_BORDER))
                    .rounded(px(14.))
                    .bg(c(DIALOG))
                    .overflow_hidden()
                    .child(self.header(cx))
                    .child(
                        div()
                            .id("new-context-body")
                            .flex_1()
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .flex()
                            .when(!wide, Styled::flex_col)
                            .child(fields)
                            .child(self.preview(wide)),
                    )
                    .child(self.footer(cx)),
            )
    }
}

/// A titled group of fields.
fn section(title: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(section_label(title))
}

fn section_label(title: &'static str) -> Div {
    div()
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(MUTED))
        .child(title.to_uppercase())
}

/// A field under its label.
fn labeled(label: Div, field: Div) -> Div {
    div()
        .min_w(px(0.))
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(label)
        .child(div().flex().child(field))
}

fn label(text: &'static str) -> Div {
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(TEXT_CHIP))
        .child(text)
}

/// A line of explanation.
fn note(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .line_height(relative(1.45))
        .text_color(c(MUTED))
        .child(text.into())
}

/// A line that says what is wrong with a field.
fn problem(text: String) -> Div {
    note(text).text_color(c(WARNING))
}

/// A button that is only text.
fn link(id: &'static str, text: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(28.))
        .px_2()
        .flex()
        .flex_shrink_0()
        .items_center()
        .rounded(px(5.))
        .text_size(px(12.))
        .text_color(c(LINK))
        .cursor_pointer()
        .hover(|style| style.bg(c(HOVER)))
        .child(text)
}

/// A square button with one character in it, for closing the form and removing a row.
fn icon_button(id: impl Into<ElementId>, glyph: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(34.))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .text_size(px(16.))
        .text_color(c(MUTED))
        .cursor_pointer()
        .hover(|style| style.bg(c(HOVER)).text_color(c(TEXT)))
        .child(glyph)
}
