//! A one-line text field.
//!
//! gpui gives an app text shaping, focus and the operating system's text input, and leaves the
//! field itself to the app. This one follows the `input` example in the gpui repository and
//! adds scrolling, word movement and a change event.
//!
//! The field draws only its text, cursor and selection. Its border belongs to whoever places
//! it, because the border shows things the field does not know, such as a problem with its
//! value.

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId,
    InspectorElementId, KeyBinding, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PaintQuad, Pixels, Point, ShapedLine, SharedString, Style, TextAlign, TextRun,
    UTF16Selection, UnderlineStyle, Window, actions, div, fill, point, prelude::*, px, relative,
    rgba, size,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::theme::{ACCENT, PLACEHOLDER, c};
use crate::view::MONO;

actions!(
    text_input,
    [
        Backspace,
        Delete,
        DeleteWord,
        DeleteToStart,
        Left,
        Right,
        WordLeft,
        WordRight,
        Home,
        End,
        SelectLeft,
        SelectRight,
        SelectWordLeft,
        SelectWordRight,
        SelectToStart,
        SelectToEnd,
        SelectAll,
        Copy,
        Cut,
        Paste,
    ]
);

/// Key bindings name a context, and apply only while an element with that context has focus.
const KEY_CONTEXT: &str = "TextInput";

/// The keys of a macOS text field.
pub fn bind_keys(cx: &mut App) {
    let at = Some(KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, at),
        KeyBinding::new("delete", Delete, at),
        KeyBinding::new("alt-backspace", DeleteWord, at),
        KeyBinding::new("cmd-backspace", DeleteToStart, at),
        KeyBinding::new("left", Left, at),
        KeyBinding::new("right", Right, at),
        KeyBinding::new("alt-left", WordLeft, at),
        KeyBinding::new("alt-right", WordRight, at),
        KeyBinding::new("cmd-left", Home, at),
        KeyBinding::new("cmd-right", End, at),
        KeyBinding::new("home", Home, at),
        KeyBinding::new("end", End, at),
        KeyBinding::new("up", Home, at),
        KeyBinding::new("down", End, at),
        KeyBinding::new("shift-left", SelectLeft, at),
        KeyBinding::new("shift-right", SelectRight, at),
        KeyBinding::new("alt-shift-left", SelectWordLeft, at),
        KeyBinding::new("alt-shift-right", SelectWordRight, at),
        KeyBinding::new("cmd-shift-left", SelectToStart, at),
        KeyBinding::new("cmd-shift-right", SelectToEnd, at),
        KeyBinding::new("cmd-a", SelectAll, at),
        KeyBinding::new("cmd-c", Copy, at),
        KeyBinding::new("cmd-x", Cut, at),
        KeyBinding::new("cmd-v", Paste, at),
    ]);
}

/// Sent when the text changes, by typing or by [`TextInput::set_text`].
pub struct Changed;

pub struct TextInput {
    focus: FocusHandle,
    text: SharedString,
    placeholder: SharedString,
    mono: bool,
    /// The selection in bytes of `text`. An empty range is the cursor.
    selected: Range<usize>,
    /// Whether the cursor is at the start of the selection and not at its end.
    reversed: bool,
    /// Text an input method is still composing, such as a letter waiting for its accent.
    marked: Option<Range<usize>>,
    /// How far the text is moved to the left, to keep the cursor in view.
    scroll: Pixels,
    /// The mouse button is down and moving the mouse extends the selection.
    selecting: bool,
    /// The text as it was last drawn and where. Mouse positions are turned into text
    /// positions with these.
    line: Option<ShapedLine>,
    bounds: Option<Bounds<Pixels>>,
}

// An entity can send events of a type once it says so with this trait. It has no methods.
impl EventEmitter<Changed> for TextInput {}

impl TextInput {
    pub fn new(placeholder: &'static str, cx: &mut Context<'_, Self>) -> Self {
        Self {
            // A tab stop is a place the Tab key goes to.
            focus: cx.focus_handle().tab_stop(true),
            text: SharedString::default(),
            placeholder: placeholder.into(),
            mono: false,
            selected: 0..0,
            reversed: false,
            marked: None,
            scroll: px(0.),
            selecting: false,
            line: None,
            bounds: None,
        }
    }

    /// Shows the text in the monospace font, for ids, paths and variables.
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Replaces the whole text and puts the cursor at its end.
    pub fn set_text(&mut self, text: impl Into<SharedString>, cx: &mut Context<'_, Self>) {
        self.text = text.into();
        self.selected = self.text.len()..self.text.len();
        self.reversed = false;
        self.marked = None;
        cx.emit(Changed);
        cx.notify();
    }

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.selected.is_empty() {
            self.move_to(self.previous_boundary(self.cursor()), window, cx);
        } else {
            self.move_to(self.selected.start, window, cx);
        }
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.selected.is_empty() {
            self.move_to(self.next_boundary(self.cursor()), window, cx);
        } else {
            self.move_to(self.selected.end, window, cx);
        }
    }

    fn word_left(&mut self, _: &WordLeft, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.move_to(self.previous_word(self.cursor()), window, cx);
    }

    fn word_right(&mut self, _: &WordRight, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.move_to(self.next_word(self.cursor()), window, cx);
    }

    fn home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.move_to(0, window, cx);
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.move_to(self.text.len(), window, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.select_to(self.previous_boundary(self.cursor()), window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.select_to(self.next_boundary(self.cursor()), window, cx);
    }

    fn select_word_left(
        &mut self,
        _: &SelectWordLeft,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.select_to(self.previous_word(self.cursor()), window, cx);
    }

    fn select_word_right(
        &mut self,
        _: &SelectWordRight,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.select_to(self.next_word(self.cursor()), window, cx);
    }

    fn select_to_start(
        &mut self,
        _: &SelectToStart,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.select_to(0, window, cx);
    }

    fn select_to_end(&mut self, _: &SelectToEnd, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.select_to(self.text.len(), window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.move_to(0, window, cx);
        self.select_to(self.text.len(), window, cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.delete_to(self.previous_boundary(self.cursor()), window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.delete_to(self.next_boundary(self.cursor()), window, cx);
    }

    fn delete_word(&mut self, _: &DeleteWord, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.delete_to(self.previous_word(self.cursor()), window, cx);
    }

    fn delete_to_start(
        &mut self,
        _: &DeleteToStart,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.delete_to(0, window, cx);
    }

    /// Deletes the selection, or from the cursor to `offset` when nothing is selected.
    fn delete_to(&mut self, offset: usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.selected.is_empty() {
            self.select_to(offset, window, cx);
        }
        if !self.selected.is_empty() {
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.selected.is_empty() {
            let text = self.text[self.selected.clone()].to_owned();
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.selected.is_empty() {
            let text = self.text[self.selected.clone()].to_owned();
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.replace_text_in_range(None, &one_line(&text), window, cx);
        }
    }

    fn mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if event.click_count > 1 {
            self.move_to(0, window, cx);
            self.select_to(self.text.len(), window, cx);
            return;
        }
        self.selecting = true;
        let offset = self.offset_at(event.position);
        if event.modifiers.shift {
            self.select_to(offset, window, cx);
        } else {
            self.move_to(offset, window, cx);
        }
    }

    fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<'_, Self>) {
        self.selecting = false;
    }

    fn mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.selecting {
            self.select_to(self.offset_at(event.position), window, cx);
        }
    }

    /// Where the cursor is: the end of the selection that moves.
    fn cursor(&self) -> usize {
        if self.reversed {
            self.selected.start
        } else {
            self.selected.end
        }
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<'_, Self>) {
        self.selected = offset..offset;
        self.reversed = false;
        // The system's text input keeps its own idea of the selection and has to be told.
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    /// Moves the cursor and keeps the other end of the selection where it is.
    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<'_, Self>) {
        if self.reversed {
            self.selected.start = offset;
        } else {
            self.selected.end = offset;
        }
        if self.selected.end < self.selected.start {
            self.reversed = !self.reversed;
            self.selected = self.selected.end..self.selected.start;
        }
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    /// The text position under a point in the window.
    fn offset_at(&self, position: Point<Pixels>) -> usize {
        let (Some(bounds), Some(line)) = (self.bounds.as_ref(), self.line.as_ref()) else {
            return 0;
        };
        if self.text.is_empty() {
            return 0;
        }
        line.closest_index_for_x(position.x - bounds.left() + self.scroll)
    }

    // A grapheme is what a reader sees as one character. It can be several `char`s, as in an
    // emoji with a skin tone, and the cursor must not stop inside one.

    fn previous_boundary(&self, offset: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .rev()
            .find_map(|(index, _)| (index < offset).then_some(index))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .find_map(|(index, _)| (index > offset).then_some(index))
            .unwrap_or(self.text.len())
    }

    /// The start of the word before `offset`. Spaces and punctuation are passed over, so in
    /// `~/work/acme` the stops are before `acme` and before `work`.
    fn previous_word(&self, offset: usize) -> usize {
        self.text
            .split_word_bound_indices()
            .rev()
            .find(|(index, word)| *index < offset && is_word(word))
            .map_or(0, |(index, _)| index)
    }

    fn next_word(&self, offset: usize) -> usize {
        self.text
            .split_word_bound_indices()
            .find(|(index, word)| index + word.len() > offset && is_word(word))
            .map_or(self.text.len(), |(index, word)| index + word.len())
    }

    // The operating system counts text in UTF-16 units and Rust strings are UTF-8, so every
    // position that crosses the boundary is converted.

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8 = 0;
        let mut utf16 = 0;
        for ch in self.text.chars() {
            if utf16 >= offset {
                break;
            }
            utf16 += ch.len_utf16();
            utf8 += ch.len_utf8();
        }
        utf8
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf8 = 0;
        let mut utf16 = 0;
        for ch in self.text.chars() {
            if utf8 >= offset {
                break;
            }
            utf8 += ch.len_utf8();
            utf16 += ch.len_utf16();
        }
        utf16
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range.start)..self.offset_from_utf16(range.end)
    }

    /// Puts `new_text` in place of `range`. The caller sets the selection.
    fn splice(
        &mut self,
        range: &Range<usize>,
        new_text: &str,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.text = format!(
            "{}{new_text}{}",
            &self.text[..range.start],
            &self.text[range.end..]
        )
        .into();
        self.reversed = false;
        window.notify_text_input_changed(&self.focus);
        cx.emit(Changed);
        cx.notify();
    }
}

/// Whether a piece of text between two word boundaries is a word, and not the space or the
/// punctuation between words.
fn is_word(piece: &str) -> bool {
    piece.chars().any(char::is_alphanumeric)
}

/// A field has one line, so line breaks in typed or pasted text become spaces.
fn one_line(text: &str) -> String {
    text.replace("\r\n", " ").replace(['\n', '\r'], " ")
}

/// How the operating system reads and changes the text. Typing does not arrive as key events:
/// the system's text input sends the text to insert, which is what makes dead keys, the emoji
/// picker and input methods for languages such as Japanese work.
impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<'_, Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.text[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<'_, Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected),
            reversed: self.reversed,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<'_, Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.marked = None;
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range| self.range_from_utf16(range))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        let new_text = one_line(new_text);

        self.splice(&range, &new_text, window, cx);
        let end = range.start + new_text.len();
        self.selected = end..end;
        self.marked = None;
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range| self.range_from_utf16(range))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        let new_text = one_line(new_text);

        self.splice(&range, &new_text, window, cx);
        let end = range.start + new_text.len();
        self.marked = (!new_text.is_empty()).then_some(range.start..end);
        // The selection the system asks for is counted from the start of the new text.
        self.selected = match new_selected_range_utf16 {
            Some(selected) => {
                let start = self.offset_to_utf16(range.start);
                let length = new_text.encode_utf16().count();
                self.range_from_utf16(
                    &(start + selected.start.min(length)..start + selected.end.min(length)),
                )
            }
            None => end..end,
        };
    }

    /// Where a piece of the text is on screen. The system puts the input method's window there.
    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<'_, Self>,
    ) -> Option<Bounds<Pixels>> {
        let line = self.line.as_ref()?;
        let range = self.range_from_utf16(&range_utf16);
        let left = bounds.left() - self.scroll;
        Some(Bounds::from_corners(
            point(left + line.x_for_index(range.start), bounds.top()),
            point(left + line.x_for_index(range.end), bounds.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<'_, Self>,
    ) -> Option<usize> {
        let local = self.bounds?.localize(&point)?;
        let line = self.line.as_ref()?;
        let index = line.closest_index_for_x(local.x + self.scroll);
        Some(self.offset_to_utf16(index))
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TextInput {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        div()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_word))
            .on_action(cx.listener(Self::delete_to_start))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::select_to_start))
            .on_action(cx.listener(Self::select_to_end))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            // The button can be let go outside the field, after a drag past its edge.
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .size_full()
            .px(px(10.))
            .flex()
            .items_center()
            .text_size(px(13.))
            .line_height(px(20.))
            .when(self.mono, |field| field.font_family(MONO))
            .child(TextLine { input: cx.entity() })
    }
}

/// The element that draws the text. A `div` cannot: the cursor and the selection are placed
/// from the measured text, and gpui measures text only while it lays out and paints.
struct TextLine {
    input: Entity<TextInput>,
}

/// What `prepaint` works out for `paint`.
struct Prepaint {
    line: ShapedLine,
    scroll: Pixels,
    cursor: Option<PaintQuad>,
    selection: Option<PaintQuad>,
}

// gpui draws an element in three steps: ask for a size, work out positions, paint.
impl Element for TextLine {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let focused = input.focus.is_focused(window);
        let style = window.text_style();

        let (text, color) = if input.text.is_empty() {
            (input.placeholder.clone(), c(PLACEHOLDER).into())
        } else {
            (input.text.clone(), style.color)
        };
        let run = TextRun {
            len: text.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        // Text that is still being composed is underlined, as macOS does.
        let runs = match input.marked.as_ref().filter(|_| !input.text.is_empty()) {
            Some(marked) => [
                TextRun {
                    len: marked.start,
                    ..run.clone()
                },
                TextRun {
                    len: marked.end - marked.start,
                    underline: Some(UnderlineStyle {
                        color: Some(color),
                        thickness: px(1.),
                        wavy: false,
                    }),
                    ..run.clone()
                },
                TextRun {
                    len: text.len() - marked.end,
                    ..run
                },
            ]
            .into_iter()
            .filter(|run| run.len > 0)
            .collect(),
            None => vec![run],
        };
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(text, font_size, &runs, None);

        // With the placeholder on show there is no text, so the cursor is at the start.
        let x_for = |offset: usize| {
            if input.text.is_empty() {
                px(0.)
            } else {
                line.x_for_index(offset)
            }
        };
        let cursor_x = x_for(input.cursor());

        // A field without focus shows its start. With focus, the text moves just far enough
        // to keep the cursor inside the field.
        let cursor_width = px(1.5);
        let scroll = if focused {
            let furthest = cursor_x + cursor_width - bounds.size.width;
            input.scroll.max(furthest).min(cursor_x).max(px(0.))
        } else {
            px(0.)
        };
        let left = bounds.left() - scroll;

        let (cursor, selection) = if !focused {
            (None, None)
        } else if input.selected.is_empty() {
            let cursor = fill(
                Bounds::new(
                    point(left + cursor_x, bounds.top()),
                    size(cursor_width, bounds.size.height),
                ),
                c(ACCENT),
            );
            (Some(cursor), None)
        } else {
            let selection = fill(
                Bounds::from_corners(
                    point(left + x_for(input.selected.start), bounds.top()),
                    point(left + x_for(input.selected.end), bounds.bottom()),
                ),
                // The accent color, mostly transparent, so the text stays readable.
                rgba((ACCENT << 8) | 0x55),
            );
            (None, Some(selection))
        };

        Prepaint {
            line,
            scroll,
            cursor,
            selection,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        // This is what connects the field to the system's text input while it has focus.
        let focus = self.input.read(cx).focus.clone();
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );

        let origin = point(bounds.left() - prepaint.scroll, bounds.top());
        let line_height = window.line_height();
        // The mask cuts off the text that is scrolled out of the field.
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if let Some(selection) = prepaint.selection.take() {
                window.paint_quad(selection);
            }
            // Painting fails only when a glyph cannot be drawn, and then there is nothing
            // better to show.
            let _ = prepaint
                .line
                .paint(origin, line_height, TextAlign::Left, None, window, cx);
            if let Some(cursor) = prepaint.cursor.take() {
                window.paint_quad(cursor);
            }
        });

        let line = prepaint.line.clone();
        let scroll = prepaint.scroll;
        self.input.update(cx, |input, _| {
            input.line = Some(line);
            input.bounds = Some(bounds);
            input.scroll = scroll;
        });
    }
}
