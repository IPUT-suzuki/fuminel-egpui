//! A text field that the platform's IME writes into: what EasyUI's components draw their `<input>` and `<textarea>`
//! with. [`TextInput`] holds the text, the selection and the IME's composition, takes the keys while it has the
//! focus, and draws only the text, the selection and the cursor: the component around it draws the box (border,
//! ground, padding, icons).
//!
//! # Making one
//!
//! A field is an entity. Make it once, where the view that shows it is made, and keep it:
//!
//! ```no_run
//! use egpui::tailwind::TailwindText;
//! use egpui::{TextInput, TextInputEvent};
//! use gpui::{Context, Entity, Window, prelude::*};
//!
//! struct Search {
//!     query: Entity<TextInput>,
//! }
//!
//! impl Search {
//!     fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
//!         let query = cx.new(|cx| TextInput::new(window, cx).placeholder("Search…"));
//!         cx.subscribe_in(&query, window, |_this, query, event, _window, cx| match event {
//!             TextInputEvent::Change => println!("{}", query.read(cx).value()),
//!             TextInputEvent::Enter => println!("search"),
//!             _ => {}
//!         })
//!         .detach();
//!         Self { query }
//!     }
//! }
//!
//! impl Render for Search {
//!     fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
//!         // The box is the component's; the field fills it.
//!         gpui::div()
//!             .h_10()
//!             .px_3()
//!             .flex()
//!             .items_center()
//!             .border_1()
//!             .tw_text_sm()
//!             .child(self.query.clone())
//!     }
//! }
//! ```
//!
//! The settings of [`TextInput::new`]'s builder (`placeholder`, `multiline`, `password`, `max_length`…) each have a
//! `set_…` method too, for changing them later through `entity.update(cx, |input, cx| …)`.
//!
//! # What it draws
//!
//! - The text inherits the size, the line height, the font and the color of the element it is a child of, as an
//!   `<input>` styled from its box does: `.tw_text_sm()` on the box sizes it, with Tailwind's line height
//!   ([`TailwindText`](crate::tailwind::TailwindText)). [`TextInput::text_size`], [`TextInput::line_height`],
//!   [`TextInput::font_family`], [`TextInput::font_weight`] and [`TextInput::text_color`] set them on the field
//!   itself.
//! - The placeholder is in [`Theme::text_muted`](crate::Theme::text_muted) unless
//!   [`TextInput::placeholder_color`] says otherwise; the cursor is in the text's color, the selection in
//!   [`Theme::accent`](crate::Theme::accent) at 25% (easyui.site's `selection:bg-accent/25` on its `<body>`), unless
//!   [`TextInput::cursor_color`] and [`TextInput::selection_color`] say otherwise. The cursor blinks while the field has the focus, and the
//!   selection shows only then, as in a browser.
//! - A single-line field is one line high and as wide as its parent, and scrolls sideways to keep the cursor in
//!   view. A [`TextInput::multiline`] one wraps to its width and grows with its text, up to its parent's height or
//!   [`TextInput::max_height`], then scrolls.
//!
//! [`TextInput::ruby`] draws the ruby and the dots of a multiline field written as [`crate::ruby`] says, and hides their
//! signs. Copying takes them with the signs, and what is typed or pasted with signs becomes ruby.
//!
//! # Keys
//!
//! It moves and edits as a browser's field does: ←→ (⌥ by words, ⌘ to the line's ends on macOS; Ctrl by words
//! elsewhere), Home and End, Shift to select, ⌘A, ⌘C, ⌘X and ⌘V (Ctrl elsewhere), Backspace and Delete (⌥ by words,
//! ⌘ to the line's start), a double click selects a word and a triple click the paragraph, which in a single-line
//! field is the whole text. ⌘Z undoes and ⇧⌘Z redoes (Ctrl elsewhere, where Ctrl+Y redoes too): typing goes back by
//! phrases, and what the IME commits by the commit ([`TextHistory`]). Setting the text from the program forgets what
//! could be undone. A password field copies and cuts nothing, and keeps nothing to undo.
//!
//! The keys a field has no use for go to its owner as [`TextInputEvent`]s, and on to the parents' key handlers and
//! key bindings: Enter, Escape, ↑ and ↓ (in a multiline field, only from its first and its last row), Tab, and
//! Backspace with the cursor at the start. While the IME is composing, these keys are the IME's.
//! [`TextInput::arrow_keys_to_owner`] sends ← and → too, instead of moving the cursor, and
//! [`TextInput::paste_to_owner`] ⌘V instead of pasting (OTP Input's boxes). Tab also moves the focus to the next
//! tab stop (Shift+Tab to the previous) with [`focus::tab`](crate::focus::tab) and stops there, unless
//! [`TextInput::tab_navigation`] is off: then it goes on to the parents, and the window's root moves the focus unless
//! a parent stops it. Enter in a one-line field also submits the [`Form`](crate::Form) the field is in, as a
//! browser's implicit submission does.
//!
//! A one-line field that Tab or Shift+Tab moves the focus to ([`focus::tab`](crate::focus::tab),
//! [`focus::focus_from_key`](crate::focus::focus_from_key)) selects all its text, as a browser's `<input>` does; a
//! click, a label or `focus()` keeps the selection it had.
//!
//! Pressing the mouse outside the field takes the focus from it, as in a browser, unless [`TextInput::keep_focus`].
//! A component whose box is larger than the field makes the whole box part of it with [`InputFrame::input_frame`], so
//! a press on its icon or padding is a press on the text.
//!
//! A finger held on the text selects the letters of one script there ([`script_run_at`]), and moved on, more than them.
//!
//! The right button on such a box opens a menu to cut, copy, paste and select all ([`TextMenu`] names them). While
//! it is open, the field counts as focused. A browser may ask the user before it lets the menu paste.

pub(crate) mod buffer;
pub(crate) mod element;
pub(crate) mod history;
mod marks;
mod menu;

use std::ops::Range;
use std::time::Duration;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, DefiniteLength, ElementId, Entity, EventEmitter, FocusHandle,
    Focusable, FontWeight, Hsla, KeyDownEvent, LongPressEvent, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, ScrollHandle, SharedString, Subscription, Task, TextAlign, TouchPhase, Window, div,
    prelude::*, px,
};

use crate::focus;
use crate::theme::ActiveTheme;
use buffer::TextBuffer;
pub use buffer::script_run_at;
use element::{Layout, PaintMetrics, TextElement};
pub use history::TextHistory;
pub use menu::{TextMenu, TextMenuAction, text_menu};

/// What a [`TextInput`] tells its owner. Subscribe to it with `cx.subscribe(&input, …)` or
/// `cx.subscribe_in(&input, window, …)`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TextInputEvent {
    /// The user changed the text: typing, the IME, pasting, cutting, deleting (an `<input>`'s `input` event, React's
    /// `onChange`). [`TextInput::set_value`] does not send it.
    Change,
    /// Enter: in a single-line field, and in a multiline one with [`TextInput::submit_on_enter`] (where Shift+Enter
    /// puts in a line break).
    Enter,
    /// The field got the focus.
    Focus,
    /// The field lost the focus.
    Blur,
    /// ↑: in a single-line field, or from the first row of a multiline one.
    Up,
    /// ↓: in a single-line field, or from the last row of a multiline one.
    Down,
    /// ←, with [`TextInput::arrow_keys_to_owner`].
    Left,
    /// →, with [`TextInput::arrow_keys_to_owner`].
    Right,
    /// Escape.
    Escape,
    /// Tab, or Shift+Tab with `shift`.
    Tab {
        /// Whether Shift was held.
        shift: bool,
    },
    /// Backspace with the cursor at the start and nothing selected, which deletes nothing: an empty field's, too.
    BackspaceAtStart,
    /// ⌘V (Ctrl+V elsewhere), or a paste from the browser's menu, with [`TextInput::paste_to_owner`]: the text pasted.
    Paste(String),
}

/// How long the cursor shows, then hides, while it blinks.
pub(crate) const BLINK: Duration = Duration::from_millis(500);

/// A text field. See the [module](self) for how to make one and what it does.
pub struct TextInput {
    focus: FocusHandle,
    buffer: TextBuffer,
    history: TextHistory,
    placeholder: SharedString,
    password: bool,
    revealed: bool,
    disabled: bool,
    read_only: bool,
    submit_on_enter: bool,
    tab_navigation: bool,
    tab_stop: bool,
    arrow_keys_to_owner: bool,
    paste_to_owner: bool,
    keep_focus: bool,
    text_align: TextAlign,
    text_size: Option<Pixels>,
    line_height: Option<DefiniteLength>,
    font_family: Option<SharedString>,
    font_weight: Option<FontWeight>,
    text_color: Option<Hsla>,
    placeholder_color: Option<Hsla>,
    cursor_color: Option<Hsla>,
    cursor_size: (Option<Pixels>, Option<Pixels>),
    snap_centered_text: bool,
    selection_color: Option<Hsla>,
    max_height: Option<Pixels>,
    /// The text as last painted, to find a place in it by the mouse or for the IME.
    layout: Option<Layout>,
    /// How the text was last painted, to shape it again when a key or the IME comes before the next paint.
    last_paint: Option<PaintMetrics>,
    /// The visual row the cursor is on, where the end of one wrapped row and the start of the next are one offset.
    visual_line: Option<usize>,
    /// Whether the mouse, pressed in the field, or a finger held on it, is selecting.
    selecting: bool,
    /// The letters a finger held on the text selected first.
    held: Range<usize>,
    /// Whether a key, not the mouse, was pressed last in the window while the field was drawn: the focus then came
    /// from the keyboard.
    pub(super) key_last: bool,
    /// Whether the field had the focus when it was last painted.
    focused_before: bool,
    /// The scrolling of a multiline field.
    scroll: ScrollHandle,
    /// How far a single-line field is scrolled sideways; less than 0 where a centered or right-aligned text that
    /// fits is moved right.
    scroll_x: Pixels,
    /// Whether the cursor moved or the text changed since the last paint: the field then scrolls to the cursor.
    follow_cursor: bool,
    cursor_visible: bool,
    blink_epoch: usize,
    blink: Option<Task<()>>,
    /// Where the menu of the right button is open.
    menu: Option<Point<Pixels>>,
    menu_items: Option<menu::MenuItems>,
    /// Whether text chosen to be pasted from the menu is on its way.
    pasting: bool,
    /// Whether the field lost the focus to its menu, which its owner was not told.
    blur_held: bool,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<TextInputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TextInput {
    /// An empty, single-line field.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle().tab_stop(true);
        let subscriptions = [
            cx.on_focus(&focus, window, |this, _, cx| {
                this.start_blink(cx);
                if !std::mem::take(&mut this.blur_held) {
                    cx.emit(TextInputEvent::Focus);
                }
            }),
            cx.on_blur(&focus, window, |this, _, cx| {
                this.blink = None;
                this.selecting = false;
                this.buffer.unmark_text();
                this.record();
                if this.menu.is_some() || this.pasting {
                    this.blur_held = true;
                } else {
                    cx.emit(TextInputEvent::Blur);
                }
                cx.notify();
            }),
            // Before the key is dispatched: Tab stops there (`focus::tab`), so a keystroke observer would not see it.
            {
                let this = cx.weak_entity();
                cx.intercept_keystrokes(move |_, _, cx| {
                    this.update(cx, |this, _| this.key_last = true).ok();
                })
            },
        ];
        Self {
            focus,
            buffer: TextBuffer::new(false),
            history: TextHistory::default(),
            placeholder: SharedString::default(),
            password: false,
            revealed: false,
            disabled: false,
            read_only: false,
            submit_on_enter: false,
            tab_navigation: true,
            tab_stop: true,
            arrow_keys_to_owner: false,
            paste_to_owner: false,
            keep_focus: false,
            text_align: TextAlign::Left,
            text_size: None,
            line_height: None,
            font_family: None,
            font_weight: None,
            text_color: None,
            placeholder_color: None,
            cursor_color: None,
            cursor_size: (None, None),
            snap_centered_text: false,
            selection_color: None,
            max_height: None,
            layout: None,
            last_paint: None,
            visual_line: None,
            selecting: false,
            held: 0..0,
            key_last: false,
            focused_before: false,
            scroll: ScrollHandle::new(),
            scroll_x: px(0.),
            follow_cursor: false,
            cursor_visible: true,
            blink_epoch: 0,
            blink: None,
            menu: None,
            menu_items: None,
            pasting: false,
            blur_held: false,
            _subscriptions: subscriptions,
        }
    }

    /// A `<textarea>`: keeps line breaks (Enter puts one in), wraps to its width and grows with its text.
    pub fn multiline(mut self, multiline: bool) -> Self {
        self.buffer.set_multiline(multiline);
        self.forget();
        self
    }

    /// Draws ruby and emphasis dots, and hides the signs they are written with ([`crate::ruby`]). For a multiline field,
    /// whose lines leave room for them.
    pub fn ruby(mut self, ruby: bool) -> Self {
        self.buffer.set_ruby(ruby);
        self
    }

    /// The text it starts with (React's `defaultValue`).
    pub fn default_value(mut self, value: impl AsRef<str>) -> Self {
        self.buffer.set_text(value.as_ref());
        self.forget();
        self
    }

    /// The text shown while the field is empty.
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// `type="password"`: each character shows as a dot, and copying and cutting do nothing.
    pub fn password(mut self, password: bool) -> Self {
        self.password = password;
        self.forget();
        self
    }

    /// HTML's `maxlength`: typing, pasting and the IME make the text at most this many UTF-16 units long.
    pub fn max_length(mut self, max_length: usize) -> Self {
        self.buffer.set_max_length(Some(max_length));
        self
    }

    /// Stops the field from taking the focus, keys or the mouse. It draws as it is; its box dims it.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.set_disabled_inner(disabled);
        self
    }

    /// In a multiline field, makes Enter send [`TextInputEvent::Enter`] and Shift+Enter put in a line break.
    pub fn submit_on_enter(mut self, submit_on_enter: bool) -> Self {
        self.submit_on_enter = submit_on_enter;
        self
    }

    /// Whether Tab moves the focus to the next tab stop and Shift+Tab to the previous (on by default). The field sends
    /// [`TextInputEvent::Tab`] either way; with this off, the key goes on to the parents' key handlers.
    pub fn tab_navigation(mut self, tab_navigation: bool) -> Self {
        self.tab_navigation = tab_navigation;
        self
    }

    /// Sends ← and → to the owner as [`TextInputEvent::Left`] and [`TextInputEvent::Right`] instead of moving the
    /// cursor.
    pub fn arrow_keys_to_owner(mut self, to_owner: bool) -> Self {
        self.arrow_keys_to_owner = to_owner;
        self
    }

    /// Sends what is pasted to the owner as [`TextInputEvent::Paste`] instead of putting it in the field.
    pub fn paste_to_owner(mut self, to_owner: bool) -> Self {
        self.paste_to_owner = to_owner;
        self
    }

    /// Where a single-line field puts a text narrower than itself (CSS's `text-align`). A multiline field's lines
    /// are on the left.
    pub fn text_align(mut self, align: TextAlign) -> Self {
        self.text_align = align;
        self
    }

    /// Keeps the focus when the mouse is pressed outside the field (a browser's field loses it).
    pub fn keep_focus(mut self, keep_focus: bool) -> Self {
        self.keep_focus = keep_focus;
        self
    }

    /// The size of the text, in place of the parent's.
    pub fn text_size(mut self, size: Pixels) -> Self {
        self.text_size = Some(size);
        self
    }

    /// The height of a line, in place of the parent's.
    pub fn line_height(mut self, height: impl Into<DefiniteLength>) -> Self {
        self.line_height = Some(height.into());
        self
    }

    /// The font, in place of the parent's.
    pub fn font_family(mut self, family: impl Into<SharedString>) -> Self {
        self.font_family = Some(family.into());
        self
    }

    /// The weight of the text, in place of the parent's.
    pub fn font_weight(mut self, weight: FontWeight) -> Self {
        self.font_weight = Some(weight);
        self
    }

    /// The color of the text, in place of the parent's.
    pub fn text_color(mut self, color: impl Into<Hsla>) -> Self {
        self.text_color = Some(color.into());
        self
    }

    /// The color of the placeholder (Tailwind's `placeholder:` and `placeholder-…`).
    pub fn placeholder_color(mut self, color: impl Into<Hsla>) -> Self {
        self.placeholder_color = Some(color.into());
        self
    }

    /// The color of the cursor (CSS's `caret-color`).
    pub fn cursor_color(mut self, color: impl Into<Hsla>) -> Self {
        self.cursor_color = Some(color.into());
        self
    }

    /// The size of the cursor: `width` (1px by default) and `height` (by default about as tall as the font, 1.2 times
    /// its size, and no taller than the line), centered on the line.
    pub fn cursor_size(mut self, width: Option<Pixels>, height: Option<Pixels>) -> Self {
        self.cursor_size = (width, height);
        self
    }

    /// Puts a centered text that fits at a whole pixel, as the layout puts a box of its own: a browser puts the text where
    /// the centering says, between pixels.
    pub fn snap_centered_text(mut self, snap: bool) -> Self {
        self.snap_centered_text = snap;
        self
    }

    /// The ground of the selected text (CSS's `::selection`).
    pub fn selection_color(mut self, color: impl Into<Hsla>) -> Self {
        self.selection_color = Some(color.into());
        self
    }

    /// How tall a multiline field grows before it scrolls.
    pub fn max_height(mut self, height: Pixels) -> Self {
        self.max_height = Some(height);
        self
    }

    /// The text.
    pub fn value(&self) -> &str {
        self.buffer.text()
    }

    /// Replaces the text, the cursor at its end. Sends no [`TextInputEvent::Change`], as setting an `<input>`'s value
    /// sends no `input` event.
    pub fn set_value(&mut self, value: impl AsRef<str>, cx: &mut Context<Self>) {
        self.buffer.set_text(value.as_ref());
        self.forget();
        self.invalidate(cx);
    }

    /// Replaces a part of the text (UTF-8 bytes, on character boundaries) with an edit that is not the user's own, such
    /// as one that came from another device. The cursor stays with the text around it, and Undo leaves the edit alone.
    /// Sends no [`TextInputEvent::Change`]. A composition going on is committed first: to leave it alone, wait until
    /// [`TextInput::is_composing`] is false.
    pub fn replace_range(&mut self, range: Range<usize>, new: &str, cx: &mut Context<Self>) {
        self.buffer.unmark_text();
        self.record();
        self.buffer.replace_around_cursor(range.clone(), new);
        if self.password {
            self.forget();
        } else {
            self.history.record_foreign(range, new);
        }
        // The view does not follow the cursor: the user did not move it.
        let follow = self.follow_cursor;
        self.invalidate(cx);
        self.follow_cursor = follow;
    }

    /// The text's history, to hand it to another field that goes on with the same text.
    pub fn history(&self) -> &TextHistory {
        &self.history
    }

    /// Goes on with the history of a field that had the same text. Another text's is dropped.
    pub fn set_history(&mut self, history: TextHistory) {
        if history.text() == self.buffer.text() {
            self.history = history;
        }
    }

    /// Takes the user's last edit back, as ⌘Z does, and sends [`TextInputEvent::Change`]. Does nothing while the IME
    /// composes or in a field that cannot be edited.
    pub fn undo(&mut self, cx: &mut Context<Self>) {
        self.travel(TextHistory::undo, cx);
    }

    /// Makes the edit last taken back again, as ⇧⌘Z does.
    pub fn redo(&mut self, cx: &mut Context<Self>) {
        self.travel(TextHistory::redo, cx);
    }

    fn travel(&mut self, step: fn(&mut TextHistory) -> Option<Range<usize>>, cx: &mut Context<Self>) {
        if self.disabled || self.read_only || self.buffer.is_composing() {
            return;
        }
        if let Some(selection) = step(&mut self.history) {
            self.buffer.set_text(self.history.text());
            self.buffer.move_to(selection.start, false);
            self.buffer.move_to(selection.end, true);
            cx.emit(TextInputEvent::Change);
            self.invalidate(cx);
        }
    }

    /// Takes in what the user has made of the text, once nothing is being composed.
    fn record(&mut self) {
        if !self.password && !self.buffer.is_composing() {
            self.history.record(self.buffer.text());
        }
    }

    fn forget(&mut self) {
        self.history = if self.password {
            TextHistory::default()
        } else {
            TextHistory::new(self.buffer.text())
        };
    }

    /// Where the cursor is, in UTF-8 bytes.
    pub fn cursor(&self) -> usize {
        self.buffer.cursor()
    }

    /// The selected text (UTF-8 bytes). Empty, at the cursor, when nothing is selected.
    pub fn selected_range(&self) -> Range<usize> {
        self.buffer.selected_range()
    }

    /// Puts the cursor at an offset in UTF-8 bytes, or at the character boundary before it.
    pub fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let offset = self.buffer.text().floor_char_boundary(offset);
        self.move_cursor_to(offset, cx);
    }

    /// Replaces a part of the text (UTF-8 bytes, on character boundaries) as an edit of the user's own, which Undo takes
    /// back: what a button over the selection does. What was put in is selected with `select`; otherwise the cursor goes
    /// after it. Sends [`TextInputEvent::Change`].
    pub fn edit(&mut self, range: Range<usize>, new: &str, select: bool, cx: &mut Context<Self>) {
        if self.disabled || self.read_only {
            return;
        }
        self.history.end_step();
        self.apply_edit(cx, |buffer| buffer.replace(range, new, select));
    }

    /// Whether the user is done selecting some text, and nothing else is going on in the field: when buttons for what
    /// is selected can be shown.
    pub fn has_settled_selection(&self) -> bool {
        !self.buffer.selected_range().is_empty() && !self.selecting && self.menu.is_none() && !self.is_composing()
    }

    /// The window's bounds of a part of the text (UTF-8 bytes): of its first row, if it has more. `None` before the field
    /// is first painted.
    pub fn bounds_of(&mut self, range: Range<usize>, window: &mut Window) -> Option<Bounds<Pixels>> {
        self.ensure_layout(window);
        let preferred = (range.is_empty() && range.start == self.buffer.cursor())
            .then_some(self.visual_line)
            .flatten();
        let range = self.display_offset(range.start)..self.display_offset(range.end);
        Some(self.layout.as_ref()?.bounds_for_range(range, preferred))
    }

    /// Empties the field, sending no [`TextInputEvent::Change`].
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.set_value("", cx);
    }

    /// Changes the placeholder's color from the next paint on, without drawing again: for a component that draws
    /// the field's box, from its own `render` (`input.update(cx, |input, _| input.set_placeholder_color(color))`).
    pub fn set_placeholder_color(&mut self, color: impl Into<Hsla>) {
        self.placeholder_color = Some(color.into());
    }

    /// The placeholder.
    pub fn placeholder_text(&self) -> &SharedString {
        &self.placeholder
    }

    /// Changes the placeholder.
    pub fn set_placeholder(&mut self, placeholder: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.placeholder = placeholder.into();
        self.invalidate(cx);
    }

    /// Changes the size of the text, the height of a line and the font (`None` is the parent's), keeping the text and
    /// the cursor.
    pub fn set_text_style(
        &mut self,
        size: Pixels,
        line_height: impl Into<DefiniteLength>,
        font_family: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.text_size = Some(size);
        self.line_height = Some(line_height.into());
        self.font_family = font_family;
        self.invalidate(cx);
    }

    /// Whether the field is disabled.
    pub fn is_disabled(&self) -> bool {
        self.disabled
    }

    /// Disables or enables the field.
    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        self.set_disabled_inner(disabled);
        cx.notify();
    }

    /// Whether the text can only be read.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Stops the text from being edited in the field, or lets it be again (an `<input>`'s `readOnly`). It still takes the
    /// focus, and its text can be selected and copied; [`TextInput::set_value`] and [`TextInput::insert`] still change
    /// it.
    pub fn set_read_only(&mut self, read_only: bool, cx: &mut Context<Self>) {
        if self.read_only != read_only {
            self.read_only = read_only;
            self.buffer.unmark_text();
            self.record();
            cx.notify();
        }
    }

    /// Whether Tab stops at the field (it does by default; a disabled field is not one either way). A field that is not
    /// one still takes the focus from a click and from [`TextInput::focus`].
    pub fn set_tab_stop(&mut self, tab_stop: bool, cx: &mut Context<Self>) {
        if self.tab_stop != tab_stop {
            self.tab_stop = tab_stop;
            self.focus = self.focus.clone().tab_stop(!self.disabled && tab_stop);
            cx.notify();
        }
    }

    fn set_disabled_inner(&mut self, disabled: bool) {
        self.disabled = disabled;
        self.focus = self.focus.clone().tab_stop(!disabled && self.tab_stop);
        if disabled {
            self.selecting = false;
        }
    }

    /// Whether this is a password field.
    pub fn is_password(&self) -> bool {
        self.password
    }

    /// Makes this a password field or not.
    pub fn set_password(&mut self, password: bool, cx: &mut Context<Self>) {
        self.password = password;
        self.forget();
        self.invalidate(cx);
    }

    /// Whether a password field shows its text (a "show password" toggle).
    pub fn is_revealed(&self) -> bool {
        self.revealed
    }

    /// Shows or hides the text of a password field.
    pub fn set_revealed(&mut self, revealed: bool, cx: &mut Context<Self>) {
        self.revealed = revealed;
        self.invalidate(cx);
    }

    /// Changes the maximum length; the text already longer stays.
    pub fn set_max_length(&mut self, max_length: Option<usize>, cx: &mut Context<Self>) {
        self.buffer.set_max_length(max_length);
        cx.notify();
    }

    /// Whether the IME is composing text not committed yet.
    pub fn is_composing(&self) -> bool {
        self.buffer.is_composing()
    }

    /// Whether the field, or the menu the right button opened on it, has the focus.
    pub fn is_focused(&self, window: &Window) -> bool {
        self.menu.is_some() || self.focus.is_focused(window)
    }

    /// Gives the field the focus (React's `ref.focus()`).
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        if !self.disabled {
            window.focus(&self.focus, cx);
        }
    }

    /// The text selected, as copying would take it: `None` with only a cursor.
    pub fn selected_text(&self) -> Option<&str> {
        self.buffer.selected_text()
    }

    /// Selects the whole text (an `<input>`'s `select()`).
    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.buffer.select_all();
        self.changed(cx);
    }

    /// Puts the cursor at the end of the text.
    pub fn move_to_end(&mut self, cx: &mut Context<Self>) {
        let end = self.buffer.text().len();
        self.move_cursor_to(end, cx);
    }

    /// Puts the cursor at the start of the text (an `<input>`'s `setSelectionRange(0, 0)`).
    pub fn move_to_start(&mut self, cx: &mut Context<Self>) {
        self.move_cursor_to(0, cx);
    }

    /// Whether the cursor is at the start of the text with nothing selected (`selectionStart === 0 &&
    /// selectionEnd === 0`): where ↑ in a prompt goes back through its history.
    pub fn is_cursor_at_start(&self) -> bool {
        self.buffer.selected_range() == (0..0)
    }

    /// Whether the selection starts at the end of the text, so the cursor is there with nothing selected
    /// (`selectionStart === value.length`): where ↓ in a prompt goes forward through its history.
    pub fn is_cursor_at_end(&self) -> bool {
        self.buffer.selected_range().start == self.buffer.text().len()
    }

    /// Puts `text` in place of the selection, the cursor after it, as typing it does, as much of it as
    /// [`TextInput::max_length`] leaves room for. Like [`TextInput::set_value`], it sends no
    /// [`TextInputEvent::Change`].
    pub fn insert(&mut self, text: impl AsRef<str>, cx: &mut Context<Self>) {
        self.buffer.insert(text.as_ref());
        self.record();
        self.invalidate(cx);
    }

    fn move_cursor_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.buffer.move_to(offset, false);
        self.visual_line = None;
        self.changed(cx);
    }

    /// Whether the characters are drawn as dots now.
    fn masked(&self) -> bool {
        self.password && !self.revealed
    }

    /// The offset in the text as drawn of an offset in the text: a password field draws each character as a dot.
    fn display_offset(&self, offset: usize) -> usize {
        if self.masked() {
            self.buffer.text()[..offset].chars().count() * MASK.len_utf8()
        } else {
            self.buffer.shown().map_or(offset, |shown| shown.to_shown(offset))
        }
    }

    /// The offset in the text of an offset in the text as drawn.
    fn text_offset(&self, offset: usize) -> usize {
        if self.masked() {
            let index = offset / MASK.len_utf8();
            self.buffer
                .text()
                .char_indices()
                .nth(index)
                .map_or(self.buffer.text().len(), |(at, _)| at)
        } else {
            self.buffer.shown().map_or(offset, |shown| shown.to_text(offset))
        }
    }

    /// The text as drawn: the dots of a password field.
    fn display_text(&self) -> String {
        if self.masked() {
            MASK.to_string().repeat(self.buffer.text().chars().count())
        } else {
            let shown = self.buffer.shown().map(|shown| shown.text());
            shown.unwrap_or(self.buffer.text()).to_owned()
        }
    }

    fn invalidate(&mut self, cx: &mut Context<Self>) {
        self.layout = None;
        self.visual_line = None;
        self.changed(cx);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.follow_cursor = true;
        // A browser shows the cursor again whenever it moves.
        self.cursor_visible = true;
        if self.blink.is_some() {
            self.start_blink(cx);
        }
        cx.notify();
    }

    /// Selects all the text when the focus came to a one-line field from the keyboard since the last paint, as a
    /// browser selects all of an `<input>` that Tab moves the focus to; a click or `focus()` keeps the selection. This
    /// is checked as the field is painted, not in `on_focus`: GPUI tells focus changes only while the window is active.
    pub(super) fn select_on_tab_focus(&mut self, window: &Window, cx: &App) {
        let focused = self.is_focused(window);
        if focused
            && !self.focused_before
            && self.key_last
            && !self.buffer.is_multiline()
            && focus::is_focus_visible(&self.focus, window, cx)
        {
            self.buffer.select_all();
        }
        self.focused_before = focused;
    }

    fn start_blink(&mut self, cx: &mut Context<Self>) {
        self.cursor_visible = true;
        self.blink_epoch += 1;
        let epoch = self.blink_epoch;
        self.blink = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(BLINK).await;
                let blinking = this.update(cx, |this, cx| {
                    if this.blink_epoch != epoch {
                        return false;
                    }
                    this.cursor_visible = !this.cursor_visible;
                    cx.notify();
                    true
                });
                if !matches!(blinking, Ok(true)) {
                    break;
                }
            }
        }));
    }

    fn ensure_layout(&mut self, window: &mut Window) {
        if self.layout.is_some() {
            return;
        }
        let Some(metrics) = self.last_paint.clone() else {
            return;
        };
        let text = self.display_text();
        let placeholder = text.is_empty();
        let lines = element::shape(
            window,
            if placeholder {
                self.placeholder.to_string()
            } else {
                text
            },
            &metrics,
            self.buffer.is_multiline(),
        );
        let mut origin = metrics.origin;
        if !self.buffer.is_multiline() {
            origin.x -= self.scroll_x;
        }
        self.layout = Some(Layout {
            lines,
            origin,
            line_height: metrics.line_height,
            placeholder,
        });
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        self.ensure_layout(window);
        let keystroke = &event.keystroke;
        let key = keystroke.key.as_str();
        let modifiers = keystroke.modifiers;
        let shift = modifiers.shift;
        let secondary = modifiers.secondary(cx);
        let plain = !modifiers.modified();
        let plain_or_shift = !(Modifiers {
            shift: false,
            ..modifiers
        })
        .modified();
        let mac = cx.platform_info().is_mac();
        let by_word = if mac {
            modifiers.alt && !modifiers.control && !modifiers.platform
        } else {
            modifiers.control && !modifiers.alt
        };
        let by_line = mac && modifiers.platform && !modifiers.alt && !modifiers.control;
        let multiline = self.buffer.is_multiline();

        // While the IME composes, these keys are its own: Enter commits, the arrows pick a candidate.
        if self.buffer.is_composing()
            && matches!(
                key,
                "enter" | "escape" | "tab" | "up" | "down" | "left" | "right" | "home" | "end" | "backspace" | "delete"
            )
        {
            return;
        }

        let edits = match key {
            "enter" => multiline && (shift || !self.submit_on_enter) && !secondary,
            "backspace" | "delete" => true,
            "x" | "v" => secondary,
            _ => false,
        };
        if self.read_only && edits {
            return;
        }

        if secondary && !modifiers.alt && (key == "z" || key == "y" && !mac && !shift) {
            if self.buffer.is_composing() {
                return;
            }
            if shift || key == "y" {
                self.redo(cx);
            } else {
                self.undo(cx);
            }
            cx.stop_propagation();
            return;
        }

        let text_before = self.buffer.text().to_owned();
        let cursor_before = self.buffer.cursor();
        let selection_before = self.buffer.selected_range();
        let mut keep_visual_line = false;
        match key {
            "enter" if multiline && (shift || !self.submit_on_enter) && !secondary => self.buffer.insert("\n"),
            "enter" => {
                cx.emit(TextInputEvent::Enter);
                if !multiline {
                    crate::form::submit(window, cx);
                }
                return;
            }
            "escape" => {
                cx.emit(TextInputEvent::Escape);
                return;
            }
            "tab" => {
                if plain_or_shift {
                    cx.emit(TextInputEvent::Tab { shift });
                    if self.tab_navigation {
                        crate::focus::tab(event, window, cx);
                    }
                }
                return;
            }
            "up" | "down" => {
                let up = key == "up";
                if by_line || (!multiline && shift) {
                    if up {
                        self.buffer.move_to(0, shift);
                    } else {
                        let end = self.buffer.text().len();
                        self.buffer.move_to(end, shift);
                    }
                } else if !plain_or_shift {
                    return;
                } else {
                    let (first, last) = self.layout.as_ref().map_or_else(
                        || (self.buffer.is_on_first_line(), self.buffer.is_on_last_line()),
                        |layout| {
                            let at = self.display_offset(self.buffer.cursor());
                            (
                                layout.is_on_first_visual_line(at, self.visual_line),
                                layout.is_on_last_visual_line(at, self.visual_line),
                            )
                        },
                    );
                    let at_edge = if up { first } else { last };
                    if !multiline || (plain && at_edge && self.buffer.selected_range().is_empty()) {
                        cx.emit(if up { TextInputEvent::Up } else { TextInputEvent::Down });
                        return;
                    }
                    self.move_vertically(up, shift);
                    keep_visual_line = true;
                }
            }
            "left" | "right" if self.arrow_keys_to_owner && plain => {
                cx.emit(if key == "left" {
                    TextInputEvent::Left
                } else {
                    TextInputEvent::Right
                });
                return;
            }
            "left" => {
                if by_line {
                    self.buffer.move_home(shift);
                } else if by_word {
                    self.buffer.move_word_left(shift);
                } else {
                    self.buffer.move_left(shift);
                }
            }
            "right" => {
                if by_line {
                    self.buffer.move_end(shift);
                } else if by_word {
                    self.buffer.move_word_right(shift);
                } else {
                    self.buffer.move_right(shift);
                }
            }
            "home" => self.buffer.move_home(shift),
            "end" => self.buffer.move_end(shift),
            "backspace" => {
                if self.buffer.selected_range().is_empty() && self.buffer.cursor() == 0 {
                    cx.emit(TextInputEvent::BackspaceAtStart);
                    cx.stop_propagation();
                    return;
                }
                if by_line {
                    self.buffer.backspace_line();
                } else if by_word {
                    self.buffer.backspace_word();
                } else {
                    self.buffer.backspace();
                }
            }
            "delete" => {
                if by_word {
                    self.buffer.delete_word();
                } else {
                    self.buffer.delete();
                }
            }
            "a" if secondary => self.buffer.select_all(),
            "c" if secondary => {
                if !self.masked()
                    && let Some(text) = self.buffer.copied_text()
                {
                    cx.write_clipboard(gpui::ClipboardKind::Standard, ClipboardItem::new_string(text));
                }
            }
            "x" if secondary => {
                if !self.masked()
                    && let Some(text) = self.buffer.cut()
                {
                    cx.write_clipboard(gpui::ClipboardKind::Standard, ClipboardItem::new_string(text));
                }
            }
            "v" if secondary => {
                // A browser gives no clipboard here. Left alone, the key makes it paste through the platform's input
                // handler instead.
                let Some(text) = cx
                    .read_clipboard(gpui::ClipboardKind::Standard)
                    .and_then(|item| item.text())
                else {
                    return;
                };
                if self.paste_to_owner {
                    cx.emit(TextInputEvent::Paste(text));
                    cx.stop_propagation();
                    return;
                }
                self.buffer.insert(&text);
            }
            // A character typed: the platform gives it to the IME, or to `replace_text_in_range`.
            _ => return,
        }
        let edited = self.buffer.text() != text_before;
        if !keep_visual_line
            && (edited || self.buffer.cursor() != cursor_before || self.buffer.selected_range() != selection_before)
        {
            self.visual_line = None;
        }
        if edited {
            self.layout = None;
            self.record();
            cx.emit(TextInputEvent::Change);
        } else if self.buffer.cursor() != cursor_before {
            self.history.end_step();
        }
        cx.stop_propagation();
        self.changed(cx);
    }

    /// One visual row up or down a wrapped text, keeping the cursor's x.
    fn move_vertically(&mut self, up: bool, extend: bool) {
        if let Some(layout) = &self.layout {
            let (at, row) = layout.position_with_row(self.display_offset(self.buffer.cursor()), self.visual_line);
            let total = layout.total_visual_lines();
            let target = if up {
                row.saturating_sub(1)
            } else {
                (row + 1).min(total.saturating_sub(1))
            };
            let (offset, landed) = layout.offset_on_visual_row(at.x, target);
            let offset = self.text_offset(offset);
            self.buffer.move_to(offset, extend);
            self.visual_line = Some(landed);
        } else if up {
            let before = &self.buffer.text()[..self.buffer.cursor()];
            if let Some(newline) = before.rfind('\n') {
                self.buffer.move_to(newline, extend);
            }
        } else {
            let cursor = self.buffer.cursor();
            if let Some(newline) = self.buffer.text()[cursor..].find('\n') {
                self.buffer.move_to(cursor + newline + 1, extend);
            }
        }
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        window.focus(&self.focus, cx);
        self.history.end_step();
        self.ensure_layout(window);
        match event.click_count {
            2 => {
                if let Some((offset, _)) = self.offset_at(event.position) {
                    if self.masked() {
                        self.buffer.select_all();
                    } else {
                        self.buffer.select_word_at(offset);
                    }
                    self.changed(cx);
                }
            }
            count if count >= 3 => {
                if let Some((offset, _)) = self.offset_at(event.position) {
                    self.buffer.select_paragraph_at(offset);
                    self.changed(cx);
                }
            }
            _ => {
                self.selecting = true;
                self.mouse_to(event.position, event.modifiers.shift, cx);
            }
        }
    }

    fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.selecting {
            self.ensure_layout(window);
            self.mouse_to(event.position, true, cx);
        }
    }

    /// A finger held on the text: selects the letters of one script there, and then from them to where the finger goes.
    fn hold(&mut self, event: &LongPressEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.ensure_layout(window);
        let Some((offset, row)) = self.offset_at(event.position) else {
            return;
        };
        match event.phase {
            TouchPhase::Started => {
                window.focus(&self.focus, cx);
                self.history.end_step();
                self.selecting = true;
                if self.masked() {
                    self.buffer.select_all();
                } else {
                    self.buffer.select_run_at(offset);
                }
                self.held = self.buffer.selected_range();
            }
            TouchPhase::Moved => {
                let word = self.held.clone();
                let (from, to) = if offset < word.start {
                    (word.end, offset)
                } else {
                    (word.start, offset.max(word.end))
                };
                self.buffer.move_to(from, false);
                self.buffer.move_to(to, true);
                self.visual_line = (to == offset).then_some(row);
            }
            _ => self.selecting = false,
        }
        self.changed(cx);
    }

    fn mouse_down_out(&mut self, _: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Runs in the capture phase, before what was pressed takes the focus for itself.
        // A press whose default is prevented by then leaves the focus where it is, as in a browser.
        if !self.keep_focus && !window.default_prevented() && self.focus.is_focused(window) {
            window.blur(cx);
        }
    }

    /// The offset in the text, and the visual row, at a point of the window.
    fn offset_at(&self, position: Point<Pixels>) -> Option<(usize, usize)> {
        let layout = self.layout.as_ref()?;
        let (offset, row) = layout.offset_and_row(position - layout.origin);
        Some((self.text_offset(offset), row))
    }

    fn mouse_to(&mut self, position: Point<Pixels>, extend: bool, cx: &mut Context<Self>) {
        if let Some((offset, row)) = self.offset_at(position) {
            self.buffer.move_to(offset, extend);
            self.visual_line = Some(row);
            self.changed(cx);
        }
    }

    fn apply_edit(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut TextBuffer)) {
        let before = self.buffer.text().to_owned();
        edit(&mut self.buffer);
        self.record();
        self.visual_line = None;
        if self.buffer.text() != before {
            self.layout = None;
            cx.emit(TextInputEvent::Change);
        }
        self.changed(cx);
    }
}

/// The character a password field draws in place of each of its own: a browser's.
const MASK: char = '•';

impl gpui::EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: std::ops::Range<usize>,
        adjusted_range: &mut Option<std::ops::Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let (text, actual) = self.buffer.text_for_range(&range_utf16);
        *adjusted_range = Some(actual);
        Some(text)
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<gpui::UTF16Selection> {
        Some(gpui::UTF16Selection {
            range: self.buffer.range_to_utf16(&self.buffer.selected_range()),
            reversed: self.buffer.selection_reversed(),
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<std::ops::Range<usize>> {
        self.buffer
            .marked_range()
            .map(|range| self.buffer.range_to_utf16(&range))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.apply_edit(cx, |buffer| buffer.unmark_text());
    }

    fn paste(&mut self, item: ClipboardItem, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = item.text() else {
            return;
        };
        if !self.paste_to_owner {
            self.replace_text_in_range(None, &text, window, cx);
        } else if !self.disabled && !self.read_only {
            cx.emit(TextInputEvent::Paste(text));
        }
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<std::ops::Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled || self.read_only {
            return;
        }
        self.apply_edit(cx, |buffer| buffer.replace_text_in_range(range_utf16, text));
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<std::ops::Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<std::ops::Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled || self.read_only {
            return;
        }
        self.apply_edit(cx, |buffer| {
            buffer.replace_and_mark_text_in_range(range_utf16, new_text, new_selected_range_utf16)
        });
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: std::ops::Range<usize>,
        _element_bounds: gpui::Bounds<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<gpui::Bounds<Pixels>> {
        let range = self.buffer.range_from_utf16(&range_utf16);
        self.bounds_of(range, window)
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        self.ensure_layout(window);
        let (offset, _) = self.offset_at(point)?;
        Some(self.buffer.offset_to_utf16(offset))
    }
}

/// For the box a component draws around a [`TextInput`].
pub trait InputFrame: InteractiveElement + Styled {
    /// Makes a press anywhere in this box a press on `input`, as on the padding of a browser's `<input>`: it takes the
    /// focus, and the cursor goes to the closest character. What takes the press for itself in the box, such as a
    /// button, keeps it. The right button opens the field's menu.
    fn input_frame(self, input: &Entity<TextInput>, cx: &App) -> Self {
        if input.read(cx).disabled {
            return self;
        }
        let input = input.clone();
        let right = input.clone();
        self.cursor_text()
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                // A press on the text gave the field the focus. Otherwise something else in the box took it.
                if !window.default_prevented() || right.read(cx).focus.is_focused(window) {
                    right.update(cx, |input, cx| input.open_menu(event, window, cx));
                }
            })
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                // The field itself, or a button in the box, took it.
                if window.default_prevented() {
                    return;
                }
                input.update(cx, |input, cx| input.mouse_down(event, window, cx));
                // A focusable parent would take the focus next.
                window.prevent_default();
            })
    }
}

impl<E: InteractiveElement + Styled> InputFrame for E {}

impl Render for TextInput {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let multiline = self.buffer.is_multiline();
        let id = ElementId::from(("egpui-text-input", cx.entity_id().as_u64() as usize));
        div()
            .id(id)
            .key_context("TextInput")
            .track_focus(&self.focus)
            .when(!self.disabled, |field| field.cursor(CursorStyle::IBeam))
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_mouse_down_out(cx.listener(Self::mouse_down_out))
            .w_full()
            .min_w_0()
            .when_some(self.text_size, |field, size| field.text_size(size))
            .when_some(self.line_height, |field, height| field.line_height(height))
            .when_some(self.font_family.clone(), |field, family| field.font_family(family))
            .when_some(self.font_weight, |field, weight| field.font_weight(weight))
            .when_some(self.text_color, |field, color| field.text_color(color))
            .map(|field| {
                if multiline {
                    field
                        .h_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .when_some(self.max_height, |field, height| field.max_h(height))
                        // The marks stick out of the first row, and of both ends of any: what scrolls is larger than
                        // the text, not to cut them.
                        .when(self.buffer.has_ruby(), |field| {
                            let out = self.text_size.unwrap_or(px(16.)) * marks::RUBY;
                            field.w_auto().mx(-out).px(out).mt(-out).pt(out)
                        })
                } else {
                    field.overflow_hidden()
                }
            })
            .child(TextElement::new(cx.entity()))
            .children(self.render_menu(cx))
    }
}

/// The default colors of a field, from the theme.
fn default_colors(cx: &App) -> (Hsla, Hsla) {
    let theme = cx.theme();
    (theme.text_muted, theme.accent.opacity(0.25))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Framed {
        focus: FocusHandle,
        button: FocusHandle,
        input: Entity<TextInput>,
    }

    impl Render for Framed {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().track_focus(&self.focus).child(
                div()
                    .debug_selector(|| "frame".into())
                    .w(px(200.))
                    .p(px(20.))
                    .flex()
                    .input_frame(&self.input, cx)
                    .child(div().flex_1().min_w_0().child(self.input.clone()))
                    .child(
                        div()
                            .debug_selector(|| "button".into())
                            .size(px(10.))
                            .track_focus(&self.button),
                    ),
            )
        }
    }

    // The parent is focusable, as an app's root is: it took the focus back from a field whose frame was pressed.
    #[gpui::test]
    fn a_press_on_the_frame_writes_in_the_field(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| cx.set_global(crate::theme::Theme::light()));
        let (view, mut cx) = cx.add_window_view(|window, cx| Framed {
            focus: cx.focus_handle(),
            button: cx.focus_handle(),
            input: cx.new(|cx| TextInput::new(window, cx).default_value("abc")),
        });
        let cx = &mut cx;
        let frame = cx.debug_bounds("frame").unwrap();
        let button = cx.debug_bounds("button").unwrap().center();
        let near = px(3.);
        let left = gpui::point(frame.left() + near, frame.center().y);
        let below = gpui::point(frame.right() - near, frame.bottom() - near);
        // The second time, the field has the focus already.
        for (at, cursor) in [(left, 0), (below, 3), (left, 0)] {
            cx.simulate_click(at, Modifiers::default());
            view.update_in(cx, |view, window, cx| {
                let input = view.input.read(cx);
                assert!(input.is_focused(window));
                assert_eq!(input.cursor(), cursor);
            });
        }
        cx.simulate_click(button, Modifiers::default());
        view.update_in(cx, |view, window, _| assert!(view.button.is_focused(window)));
    }

    // An owner that closes the field when it loses the focus, as a name being changed does, would close the menu too.
    #[gpui::test]
    fn the_menu_of_the_right_button_keeps_the_field_focused(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| cx.set_global(crate::theme::Theme::light()));
        let (view, mut cx) = cx.add_window_view(|window, cx| Framed {
            focus: cx.focus_handle(),
            button: cx.focus_handle(),
            input: cx.new(|cx| TextInput::new(window, cx).default_value("abc")),
        });
        let cx = &mut cx;
        let input = view.read_with(cx, |view, _| view.input.clone());
        let blurs = std::rc::Rc::new(std::cell::Cell::new(0));
        let _events = cx.update(|_, cx| {
            let blurs = blurs.clone();
            cx.subscribe(&input, move |_, event, _| {
                if *event == TextInputEvent::Blur {
                    blurs.set(blurs.get() + 1);
                }
            })
        });
        let frame = cx.debug_bounds("frame").unwrap();
        // On the padding, and on the text itself.
        let left = gpui::point(frame.left() + px(3.), frame.center().y);
        let text = gpui::point(frame.left() + px(21.), frame.center().y);
        let press = |at, cx: &mut gpui::VisualTestContext| {
            cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
            cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
            cx.run_until_parked();
        };
        // "Cut" and "Copy" have nothing to act on, so ↓ comes to "Paste" first.
        cx.update(|_, cx| {
            cx.write_clipboard(gpui::ClipboardKind::Standard, ClipboardItem::new_string("de".into()));
        });
        press(left, cx);
        assert!(cx.update(|window, cx| input.read(cx).is_focused(window)));
        cx.simulate_keystrokes("down enter");
        input.read_with(cx, |input, _| assert_eq!(input.value(), "deabc"));
        // On the selection, which stays: "Cut" is first.
        input.update(cx, |input, cx| input.select_all(cx));
        press(text, cx);
        cx.simulate_keystrokes("down enter");
        input.read_with(cx, |input, _| assert_eq!(input.value(), ""));
        assert_eq!(blurs.get(), 0);
        assert!(cx.update(|window, cx| input.read(cx).focus.is_focused(window)));
    }
}
