//! EasyUI's Code Snippet Deck (<https://easyui.site/components/code-snippet-deck>): a code window with a tab for each
//! language, line numbers and highlighted lines, a copy button, and parameters (a checkbox, a select, a text field)
//! that the code is generated from as they change.
//!
//! It is a view, as a text parameter is a [`TextInput`]:
//!
//! ```no_run
//! use egpui::code_snippet_deck::{CodeSnippetDeck, SnippetItem, SnippetParameter};
//! use gpui::{Context, Entity, Window, prelude::*};
//!
//! struct Docs {
//!     deck: Entity<CodeSnippetDeck>,
//! }
//!
//! impl Docs {
//!     fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
//!         let deck = cx.new(|cx| {
//!             CodeSnippetDeck::new(window, cx)
//!                 .snippets([
//!                     SnippetItem::new("typescript", "TypeScript", "")
//!                         .filename("client.ts")
//!                         .code_with(|p| format!("const streaming = {};", p.flag("stream"))),
//!                     SnippetItem::new("curl", "cURL", "curl https://api.example.com"),
//!                 ])
//!                 .parameters([SnippetParameter::boolean("stream", "Stream response", true)])
//!         });
//!         Self { deck }
//!     }
//! }
//! # impl Render for Docs {
//! #     fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { self.deck.clone() }
//! # }
//! ```
//!
//! # EasyUI との違い
//!
//! - `code` is a text ([`SnippetItem::new`]) or a function of the parameters ([`SnippetItem::code_with`]), which
//!   reads them through [`SnippetParams`] as JavaScript reads `p.stream ? … : …` and `p.env || …`.
//! - The tab highlight (`layoutId` under the selected tab) is not drawn: its `-z-10` puts it under the tab bar's
//!   ground, and easyui.site does not show it either (checked in Chrome). Only the tabs' text color moves.
//! - The checkbox and the select are drawn as Chrome draws `<input type="checkbox">` and `<select>` under EasyUI's
//!   `color-scheme` (the classes on them change only the select's ground and border). The select opens a list of its
//!   options below it, where a browser opens the system's; its keys are Chrome's on macOS (the arrows, Space and Enter
//!   open the list, the arrows move in it, Enter and Space pick, Escape and Tab close it).
//! - `tracking-wider` (letter spacing) is a [`TrackedText`](crate::text::TrackedText): GPUI's text has none.
//! - The `role` and `aria-*` attributes and `className` are left out.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, Bounds, ClickEvent, ClipboardItem, Context, ElementId, Entity, FocusHandle, FontWeight, Hsla,
    IntoElement, KeyDownEvent, KeyboardButton, MouseButton, ParentElement, Pixels, Render, SharedString, Styled,
    Subscription, Task, Window, deferred, div, prelude::*, px, relative, rgb,
};

use crate::focus::{accepts_click, focus_visible, is_focus_visible, outline_with_border};
use crate::icon::{Icon, IconName};
use crate::layout;
use crate::motion;
use crate::motion::Tween;
use crate::tailwind::TailwindShadow;
use crate::tailwind::{BREAKPOINT_SM, TailwindText};
use crate::text::TrackedText;
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{ActiveTheme, shadow};

type CodeBuilder = Rc<dyn Fn(&SnippetParams) -> String + 'static>;

/// The value of a [`SnippetParameter`].
#[derive(Clone, Debug, PartialEq)]
pub enum SnippetValue {
    /// A checkbox's.
    Bool(bool),
    /// A select's or a text field's.
    Text(SharedString),
}

/// What a [`SnippetParameter`] is edited with (`type`).
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnippetParameterType {
    /// A checkbox (`boolean`).
    Boolean,
    /// A select of its options (`select`).
    Select,
    /// A text field (`text`).
    Text,
}

/// A value the code is generated from (EasyUI's `SnippetParameter`).
#[derive(Clone, Debug)]
pub struct SnippetParameter {
    id: SharedString,
    label: SharedString,
    kind: SnippetParameterType,
    default_value: SnippetValue,
    options: Vec<SharedString>,
}

impl SnippetParameter {
    /// A checkbox labelled `label`, checked at first when `default_value`.
    pub fn boolean(id: impl Into<SharedString>, label: impl Into<SharedString>, default_value: bool) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            kind: SnippetParameterType::Boolean,
            default_value: SnippetValue::Bool(default_value),
            options: Vec::new(),
        }
    }

    /// A select of `options`, `default_value` picked at first.
    pub fn select(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        default_value: impl Into<SharedString>,
        options: impl IntoIterator<Item = impl Into<SharedString>>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            kind: SnippetParameterType::Select,
            default_value: SnippetValue::Text(default_value.into()),
            options: options.into_iter().map(Into::into).collect(),
        }
    }

    /// A text field holding `default_value` at first.
    pub fn text(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        default_value: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            kind: SnippetParameterType::Text,
            default_value: SnippetValue::Text(default_value.into()),
            options: Vec::new(),
        }
    }

    /// What it is edited with.
    pub fn kind(&self) -> SnippetParameterType {
        self.kind
    }
}

/// The parameters' values, as a snippet's code reads them.
pub struct SnippetParams<'a>(&'a HashMap<SharedString, SnippetValue>);

impl SnippetParams<'_> {
    /// The value of `id`, if it is a parameter.
    pub fn get(&self, id: &str) -> Option<&SnippetValue> {
        self.0.get(id)
    }

    /// Whether `id` is truthy, as JavaScript's `p.stream ? … : …` tests it: a checked box, or a text that is not
    /// empty.
    pub fn flag(&self, id: &str) -> bool {
        match self.get(id) {
            Some(SnippetValue::Bool(value)) => *value,
            Some(SnippetValue::Text(text)) => !text.is_empty(),
            None => false,
        }
    }

    /// The text of `id` when it is not empty, for JavaScript's `p.env || 'production'`:
    /// `p.text("env").unwrap_or("production")`.
    pub fn text(&self, id: &str) -> Option<&str> {
        match self.get(id) {
            Some(SnippetValue::Text(text)) if !text.is_empty() => Some(text.as_ref()),
            _ => None,
        }
    }
}

#[derive(Clone)]
enum Code {
    Text(SharedString),
    Built(CodeBuilder),
}

/// A language's code (EasyUI's `SnippetItem`).
#[derive(Clone)]
pub struct SnippetItem {
    language: SharedString,
    label: SharedString,
    filename: Option<SharedString>,
    code: Code,
    highlight_lines: Vec<usize>,
}

impl SnippetItem {
    /// `code` in `language` (the tab's key), its tab reading `label`.
    pub fn new(
        language: impl Into<SharedString>,
        label: impl Into<SharedString>,
        code: impl Into<SharedString>,
    ) -> Self {
        Self {
            language: language.into(),
            label: label.into(),
            filename: None,
            code: Code::Text(code.into()),
            highlight_lines: Vec::new(),
        }
    }

    /// Generates the code from the parameters each time they change, in place of the text.
    pub fn code_with(mut self, build: impl Fn(&SnippetParams) -> String + 'static) -> Self {
        self.code = Code::Built(Rc::new(build));
        self
    }

    /// The file name shown in the window bar.
    pub fn filename(mut self, filename: impl Into<SharedString>) -> Self {
        self.filename = Some(filename.into());
        self
    }

    /// The lines (counted from 1) drawn highlighted.
    pub fn highlight_lines(mut self, lines: impl IntoIterator<Item = usize>) -> Self {
        self.highlight_lines = lines.into_iter().collect();
        self
    }

    fn resolve(&self, values: &HashMap<SharedString, SnippetValue>) -> String {
        match &self.code {
            Code::Text(text) => text.to_string(),
            Code::Built(build) => build(&SnippetParams(values)),
        }
    }
}

/// Which button of the bar the pointer is over, for their `transition-colors`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hover {
    Tab(usize),
    Params,
    Copy,
}

/// The code window. See the [module](self).
pub struct CodeSnippetDeck {
    snippets: Vec<SnippetItem>,
    parameters: Vec<SnippetParameter>,
    active: Option<SharedString>,
    show_line_numbers: bool,
    show_window_bar: bool,
    values: HashMap<SharedString, SnippetValue>,
    fields: HashMap<SharedString, Entity<TextInput>>,
    copied: bool,
    copied_reset: Option<Task<()>>,
    show_config: bool,
    /// The select whose list is open, the option its keys move to, and where its box is.
    open_select: Option<SharedString>,
    select_highlight: usize,
    select_bounds: HashMap<SharedString, Bounds<Pixels>>,
    /// The focus handles of the tabs, the buttons, the checkboxes and the selects: Tab stops at each.
    focus: HashMap<String, FocusHandle>,
    hover: Option<Hover>,
    _subscriptions: Vec<Subscription>,
}

impl CodeSnippetDeck {
    /// A deck with no snippets: line numbers and the window bar on.
    pub fn new(_: &mut Window, _: &mut Context<Self>) -> Self {
        Self {
            snippets: Vec::new(),
            parameters: Vec::new(),
            active: None,
            show_line_numbers: true,
            show_window_bar: true,
            values: HashMap::new(),
            fields: HashMap::new(),
            copied: false,
            copied_reset: None,
            show_config: false,
            open_select: None,
            select_highlight: 0,
            select_bounds: HashMap::new(),
            focus: HashMap::new(),
            hover: None,
            _subscriptions: Vec::new(),
        }
    }

    /// The languages' code, a tab each.
    pub fn snippets(mut self, snippets: impl IntoIterator<Item = SnippetItem>) -> Self {
        self.snippets = snippets.into_iter().collect();
        self
    }

    /// The values the code is generated from, each at its default.
    pub fn parameters(mut self, parameters: impl IntoIterator<Item = SnippetParameter>) -> Self {
        self.parameters = parameters.into_iter().collect();
        self.values = self
            .parameters
            .iter()
            .map(|parameter| (parameter.id.clone(), parameter.default_value.clone()))
            .collect();
        self
    }

    /// The language shown at first (the first snippet's otherwise).
    pub fn default_language(mut self, language: impl Into<SharedString>) -> Self {
        self.active = Some(language.into());
        self
    }

    /// Whether the lines are numbered (`true`).
    pub fn show_line_numbers(mut self, show: bool) -> Self {
        self.show_line_numbers = show;
        self
    }

    /// Whether the window bar's three dots show (`true`).
    pub fn show_window_bar(mut self, show: bool) -> Self {
        self.show_window_bar = show;
        self
    }

    /// The parameters' values now.
    pub fn values(&self) -> &HashMap<SharedString, SnippetValue> {
        &self.values
    }

    /// The snippet shown: the active language's, or the first.
    fn active_snippet(&self) -> Option<&SnippetItem> {
        let active = self
            .active
            .clone()
            .or_else(|| self.snippets.first().map(|snippet| snippet.language.clone()))
            .unwrap_or_else(|| "typescript".into());
        self.snippets
            .iter()
            .find(|snippet| snippet.language == active)
            .or(self.snippets.first())
    }

    fn copy(&mut self, code: String, window: &mut Window, cx: &mut Context<Self>) {
        cx.write_clipboard(gpui::ClipboardKind::Standard, ClipboardItem::new_string(code));
        self.copied = true;
        self.copied_reset = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            this.update(cx, |this, cx| {
                this.copied = false;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// The text field of the text parameter `id`, made the first time it is drawn.
    fn field(&mut self, id: &SharedString, window: &mut Window, cx: &mut Context<Self>) -> Entity<TextInput> {
        if let Some(field) = self.fields.get(id) {
            return field.clone();
        }
        let value = match self.values.get(id) {
            Some(SnippetValue::Text(text)) => text.clone(),
            _ => SharedString::default(),
        };
        let field = cx.new(|cx| TextInput::new(window, cx).default_value(value));
        let key = id.clone();
        self._subscriptions
            .push(cx.subscribe_in(&field, window, move |this, field, event, _, cx| {
                if *event == TextInputEvent::Change {
                    let value = field.read(cx).value().to_owned();
                    this.values.insert(key.clone(), SnippetValue::Text(value.into()));
                    cx.notify();
                }
            }));
        self.fields.insert(id.clone(), field.clone());
        field
    }

    fn focus_handle(&mut self, name: String, cx: &mut Context<Self>) -> FocusHandle {
        self.focus
            .entry(name)
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }

    /// Opens the select `id`'s list at its value, or closes it.
    fn toggle_select(&mut self, id: &SharedString, options: &[SharedString], cx: &mut Context<Self>) {
        if self.open_select.as_ref() == Some(id) {
            self.open_select = None;
        } else {
            let value = match self.values.get(id) {
                Some(SnippetValue::Text(text)) => Some(text),
                _ => None,
            };
            self.select_highlight = options.iter().position(|option| Some(option) == value).unwrap_or(0);
            self.open_select = Some(id.clone());
        }
        cx.notify();
    }

    /// A focused `<select>`'s keys, as Chrome on macOS has them: the arrows, Space and Enter open its list; in the
    /// list, the arrows move, Enter and Space pick, and Escape and Tab close it.
    fn on_select_key(
        &mut self,
        id: &SharedString,
        options: &[SharedString],
        event: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) {
        let open = self.open_select.as_ref() == Some(id);
        let key = event.keystroke.key.as_str();
        if key == "tab" {
            // The window's root moves the focus.
            if open {
                self.open_select = None;
                cx.notify();
            }
            return;
        }
        if event.keystroke.modifiers.modified() || options.is_empty() {
            return;
        }
        let last = options.len() - 1;
        match (open, key) {
            (false, "up" | "down" | "space" | "enter") => self.toggle_select(id, options, cx),
            (true, "up") => self.select_highlight = self.select_highlight.saturating_sub(1),
            (true, "down") => self.select_highlight = (self.select_highlight + 1).min(last),
            (true, "home") => self.select_highlight = 0,
            (true, "end") => self.select_highlight = last,
            (true, "enter" | "space") => {
                let pick = options[self.select_highlight.min(last)].clone();
                self.values.insert(id.clone(), SnippetValue::Text(pick));
                self.open_select = None;
            }
            (true, "escape") => self.open_select = None,
            _ => return,
        }
        cx.notify();
        cx.stop_propagation();
    }

    fn set_hover(&mut self, hover: Hover, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            self.hover = Some(hover);
        } else if self.hover == Some(hover) {
            self.hover = None;
        }
        cx.notify();
    }

    /// A parameter's control in the config bar.
    fn control(&mut self, parameter: &SnippetParameter, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let id = parameter.id.clone();
        match parameter.kind {
            SnippetParameterType::Boolean => {
                let checked = matches!(self.values.get(&id), Some(SnippetValue::Bool(true)));
                // The `<input>` takes the focus; the `<label>` around it takes the clicks.
                let handle = self.focus_handle(format!("checkbox-{id}"), cx);
                let ring = is_focus_visible(&handle, window, cx).then_some(theme.indicator_active);
                div()
                    .id(ElementId::Name(format!("snippet-param-{id}").into()))
                    .track_focus(&handle)
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .text_color(theme.text_secondary)
                    .hover(|label| label.text_color(gpui::white()))
                    .on_click(cx.listener({
                        let handle = handle.clone();
                        move |this, event: &ClickEvent, _, cx| {
                            if !accepts_click(&handle, event, cx) {
                                return;
                            }
                            // A checkbox toggles on Space, not on Enter.
                            if !crate::focus::clicked_by(event, KeyboardButton::Space) {
                                return;
                            }
                            let checked = matches!(this.values.get(&id), Some(SnippetValue::Bool(true)));
                            this.values.insert(id.clone(), SnippetValue::Bool(!checked));
                            cx.notify();
                        }
                    }))
                    .child(checkbox(checked, theme.is_dark(), ring))
                    .child(parameter.label.clone())
                    .into_any_element()
            }
            SnippetParameterType::Select => {
                let value = match self.values.get(&id) {
                    Some(SnippetValue::Text(text)) => text.clone(),
                    _ => SharedString::default(),
                };
                let open = self.open_select.as_ref() == Some(&id);
                let options = parameter.options.clone();
                let toggle_id = id.clone();
                let toggle_options = options.clone();
                let key_id = id.clone();
                let key_options = options.clone();
                let measure_id = id.clone();
                let this = cx.entity().downgrade();
                // A `<select>` matches `:focus-visible` whenever it has the focus, a click's included.
                let handle = self.focus_handle(format!("select-{id}"), cx);
                let focused = handle.is_focused(window);
                let select = div()
                    .id(ElementId::Name(format!("snippet-select-{id}").into()))
                    .track_focus(&handle)
                    .relative()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_0p5()
                    .rounded(theme.rounded_md())
                    .border_1()
                    // `focus:border-border-hover`.
                    .border_color(if open || focused {
                        theme.border_hover
                    } else {
                        theme.border
                    })
                    .bg(theme.surface_raised)
                    .line_height(px(17.5))
                    .text_color(theme.text_primary)
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        // Its keys are in `on_select_key`, on the key's press.
                        if !event.is_keyboard() {
                            this.toggle_select(&toggle_id, &toggle_options, cx);
                        }
                    }))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                        this.on_select_key(&key_id, &key_options, event, cx)
                    }))
                    // As wide as its widest option, as a `<select>` is.
                    .child(
                        div()
                            .relative()
                            .child(
                                div().flex().flex_col().children(
                                    options
                                        .iter()
                                        .map(|option| div().h_0().overflow_hidden().child(option.clone())),
                                ),
                            )
                            .child(div().child(value.clone())),
                    )
                    .child(Icon::new(IconName::ChevronDown).size(px(12.)).color(theme.text_primary))
                    .child(layout::on_bounds(move |bounds, _, cx| {
                        this.update(cx, |this, _| {
                            this.select_bounds.insert(measure_id.clone(), bounds);
                        })
                        .ok();
                    }))
                    // `focus-visible:ring-2 focus-visible:ring-[var(--indicator-active)]`, with the outline off.
                    .when(focused, |select| {
                        select.child(outline_with_border(
                            theme.rounded_md(),
                            1.,
                            2.,
                            0.,
                            theme.indicator_active,
                        ))
                    });
                let list = open.then(|| {
                    let bounds = self.select_bounds.get(&id).copied().unwrap_or_default();
                    let highlight = self.select_highlight;
                    let rows = options.into_iter().enumerate().map(|(index, option)| {
                        let pick_id = id.clone();
                        let pick = option.clone();
                        div()
                            .id(("snippet-option", index))
                            .px_2()
                            .py_1()
                            .rounded(theme.rounded())
                            // The option the keys or the pointer are on, as a browser's list marks one.
                            .when(index == highlight, |row| row.bg(theme.surface_hover))
                            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                if *hovered {
                                    this.select_highlight = index;
                                    cx.notify();
                                }
                            }))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.values.insert(pick_id.clone(), SnippetValue::Text(pick.clone()));
                                this.open_select = None;
                                cx.notify();
                            }))
                            .child(option)
                    });
                    deferred(
                        div()
                            .id(ElementId::Name(format!("snippet-select-list-{id}").into()))
                            .absolute()
                            .top(bounds.size.height + px(4.))
                            .left_0()
                            .min_w(bounds.size.width)
                            .p_1()
                            .rounded(theme.rounded_md())
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.surface)
                            .shadow(vec![shadow(0., 10., 25., -8., gpui::black().opacity(0.4))])
                            .tw_text_xs()
                            .text_color(theme.text_primary)
                            .occlude()
                            .on_mouse_down_out(cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                                if !bounds.contains(&event.position) {
                                    this.open_select = None;
                                    cx.notify();
                                }
                            }))
                            .children(rows),
                    )
                    .with_priority(1)
                });
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(
                        div()
                            .text_color(theme.text_subtle)
                            .child(format!("{}:", parameter.label)),
                    )
                    .child(div().relative().child(select).children(list))
                    .into_any_element()
            }
            SnippetParameterType::Text => {
                let field = self.field(&id, window, cx);
                let focus = field.clone();
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_color(theme.text_subtle)
                            .child(format!("{}:", parameter.label)),
                    )
                    .child(
                        div()
                            .w_32()
                            .px_2()
                            .py_1()
                            .rounded(theme.rounded())
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.surface_raised)
                            .text_color(gpui::white())
                            .cursor_text()
                            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                focus.update(cx, |input, cx| input.focus(window, cx))
                            })
                            .child(field),
                    )
                    .into_any_element()
            }
        }
    }
}

/// Chrome's `<input type="checkbox">`, 13px, in the dark or the light `color-scheme`, with the page's `:focus-visible`
/// outline in `ring` (its `focus:ring-0` draws no ring).
fn checkbox(checked: bool, dark: bool, ring: Option<Hsla>) -> impl IntoElement {
    let (ground, border, mark) = match (checked, dark) {
        (true, true) => (hex(0x99c8ff), hex(0x99c8ff), hex(0x3b3b3b)),
        (true, false) => (hex(0x0075ff), hex(0x0075ff), hex(0xffffff)),
        (false, true) => (hex(0x3b3b3b), hex(0x858585), hex(0x3b3b3b)),
        (false, false) => (hex(0xffffff), hex(0x767676), hex(0xffffff)),
    };
    div()
        .relative()
        .size(px(13.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(2.))
        .border_1()
        .border_color(border)
        .bg(ground)
        .when(checked, |box_| {
            box_.child(Icon::new(IconName::Check).size(px(11.)).stroke_width(3.).color(mark))
        })
        .children(ring.map(|color| outline_with_border(px(0.), 1., 2., 2., color)))
}

fn hex(color: u32) -> Hsla {
    rgb(color).into()
}

impl Render for CodeSnippetDeck {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let entity = cx.entity_id().as_u64() as usize;
        let wide = window.viewport_size().width >= BREAKPOINT_SM;
        let snippet = self.active_snippet().cloned();
        let code = snippet
            .as_ref()
            .map(|snippet| snippet.resolve(&self.values))
            .unwrap_or_default();
        let lines: Vec<String> = code.split('\n').map(str::to_owned).collect();
        let active_language = snippet.as_ref().map(|snippet| snippet.language.clone());
        // `transition-colors` (150ms) of each button, keyed by what it moves.
        let lit = |name: String, window: &mut Window, cx: &mut Context<Self>, on: bool| {
            let key = ElementId::NamedChild(Arc::new(ElementId::from(("snippet-deck", entity))), name.into());
            motion::animate(window, cx, key, if on { 1. } else { 0. }, Tween::TAILWIND)
        };

        // The window bar: the dots and the file name.
        let left = div()
            .flex()
            .items_center()
            .gap_3()
            .when(self.show_window_bar, |left| {
                left.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .children((0..3).map(|_| div().size(px(10.)).rounded_full().bg(theme.surface_hover))),
                )
            })
            .children(
                snippet
                    .as_ref()
                    .and_then(|snippet| snippet.filename.clone())
                    .map(|filename| {
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .tw_text_xs()
                            .font_family(theme.font_mono.clone())
                            .text_color(theme.text_secondary)
                            .child(Icon::new(IconName::Terminal).size(px(14.)).color(theme.text_subtle))
                            .child(filename)
                    }),
            );

        let tabs: Vec<AnyElement> = self
            .snippets
            .clone()
            .into_iter()
            .enumerate()
            .map(|(index, item)| {
                let selected = active_language.as_ref() == Some(&item.language);
                let hovered = self.hover == Some(Hover::Tab(index));
                let to_selected = lit(format!("tab-{index}"), window, cx, selected);
                let to_hover = lit(format!("tab-hover-{index}"), window, cx, hovered);
                let rest = motion::mix_css(theme.text_subtle, theme.text_secondary, to_hover);
                let language = item.language.clone();
                let handle = self.focus_handle(format!("tab-{index}"), cx);
                let ring = is_focus_visible(&handle, window, cx);
                div()
                    .id(("snippet-tab-button", index))
                    .track_focus(&handle)
                    .relative()
                    .flex_none()
                    .py_1()
                    .px_3()
                    .rounded(theme.rounded_lg())
                    .tw_text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .whitespace_nowrap()
                    .text_color(motion::mix_css(rest, gpui::white(), to_selected))
                    .cursor_pointer()
                    .on_hover(
                        cx.listener(move |this, hovered: &bool, _, cx| this.set_hover(Hover::Tab(index), *hovered, cx)),
                    )
                    .on_click(cx.listener({
                        let handle = handle.clone();
                        move |this, event: &ClickEvent, _, cx| {
                            if !accepts_click(&handle, event, cx) {
                                return;
                            }
                            this.active = Some(language.clone());
                            cx.notify();
                        }
                    }))
                    .child(item.label.clone())
                    // The page's `:focus-visible` outline: the buttons have no focus classes.
                    .when(ring, |tab| {
                        tab.child(focus_visible(theme.rounded_lg(), theme.indicator_active))
                    })
                    .into_any_element()
            })
            .collect();
        let tab_bar = div()
            .id(("snippet-tabs", entity))
            .flex()
            .items_center()
            .p_1()
            .bg(theme.surface)
            .rounded(theme.rounded_xl())
            .border_1()
            .border_color(theme.border)
            .overflow_x_scroll()
            .children(tabs);

        let params_hover = lit("params-hover".into(), window, cx, self.hover == Some(Hover::Params));
        let params_on = lit("params".into(), window, cx, self.show_config);
        let params_focus = self.focus_handle("params".into(), cx);
        let params_ring = is_focus_visible(&params_focus, window, cx);
        let params = (!self.parameters.is_empty()).then(|| {
            let off_text = motion::mix_css(theme.text_secondary, gpui::white(), params_hover);
            div()
                .id(("snippet-params-button", entity))
                .track_focus(&params_focus)
                .relative()
                .flex()
                .items_center()
                .gap_1p5()
                .px_2p5()
                .py_1()
                .rounded(theme.rounded_lg())
                .border_1()
                .border_color(motion::mix_css(theme.border, gpui::white(), params_on))
                .bg(motion::mix_css(theme.surface, gpui::white(), params_on))
                .tw_text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(motion::mix_css(off_text, gpui::black(), params_on))
                .cursor_pointer()
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| this.set_hover(Hover::Params, *hovered, cx)))
                .on_click(cx.listener({
                    let handle = params_focus.clone();
                    move |this, event: &ClickEvent, _, cx| {
                        if !accepts_click(&handle, event, cx) {
                            return;
                        }
                        this.show_config = !this.show_config;
                        cx.notify();
                    }
                }))
                .child(
                    Icon::new(IconName::SlidersHorizontal)
                        .size(px(14.))
                        .color(motion::mix_css(off_text, gpui::black(), params_on)),
                )
                .when(wide, |button| button.child("Params"))
                .when(params_ring, |button| {
                    button.child(outline_with_border(
                        theme.rounded_lg(),
                        1.,
                        2.,
                        2.,
                        theme.indicator_active,
                    ))
                })
        });
        let copy_hover = lit("copy-hover".into(), window, cx, self.hover == Some(Hover::Copy));
        let copy_text = motion::mix_css(theme.text_secondary, gpui::white(), copy_hover);
        let copy_code = code.clone();
        let copy_focus = self.focus_handle("copy".into(), cx);
        let copy_ring = is_focus_visible(&copy_focus, window, cx);
        let copy = div()
            .id(("snippet-copy-button", entity))
            .track_focus(&copy_focus)
            .relative()
            .flex()
            .items_center()
            .gap_1p5()
            .px_3()
            .py_1()
            .rounded(theme.rounded_lg())
            .border_1()
            .border_color(theme.border)
            .bg(motion::mix_css(theme.surface, hex(0x282828), copy_hover))
            .tw_text_xs()
            .font_family(theme.font_mono.clone())
            .text_color(copy_text)
            .cursor_pointer()
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| this.set_hover(Hover::Copy, *hovered, cx)))
            .on_click(cx.listener({
                let handle = copy_focus.clone();
                move |this, event: &ClickEvent, window, cx| {
                    if !accepts_click(&handle, event, cx) {
                        return;
                    }
                    this.copy(copy_code.clone(), window, cx);
                }
            }))
            .map(|button| {
                if self.copied {
                    button
                        .child(Icon::new(IconName::Check).size(px(14.)).color(gpui::white()))
                        .child("Copied")
                } else {
                    button
                        .child(Icon::new(IconName::Copy).size(px(14.)).color(copy_text))
                        .child("Copy")
                }
            })
            .when(copy_ring, |button| {
                button.child(outline_with_border(
                    theme.rounded_lg(),
                    1.,
                    2.,
                    2.,
                    theme.indicator_active,
                ))
            });

        let header = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_3()
            .px_4()
            .py_3()
            // GPUI's `overflow_hidden` cuts square: the header keeps the card's corners itself.
            .rounded_t(theme.rounded_xl() - px(1.))
            .bg(theme.surface_raised)
            .border_b_1()
            .border_color(theme.border)
            .child(left)
            .child(tab_bar)
            .child(div().flex().items_center().gap_2().children(params).child(copy));

        let config = (self.show_config && !self.parameters.is_empty()).then(|| {
            let parameters = self.parameters.clone();
            let controls: Vec<AnyElement> = parameters
                .iter()
                .map(|parameter| self.control(parameter, window, cx))
                .collect();
            div()
                .p_3p5()
                .bg(theme.surface)
                .border_b_1()
                .border_color(theme.border)
                .flex()
                .flex_wrap()
                .items_center()
                .gap_4()
                .tw_text_xs()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .font_family(theme.font_mono.clone())
                        .text_size(px(11.))
                        .text_color(theme.text_subtle)
                        .child(Icon::new(IconName::Sparkles).size(px(12.)).color(gpui::white()))
                        .child(TrackedText::new("INTERACTIVE VARIABLES:", 0.05)),
                )
                .children(controls)
        });

        let highlight = snippet
            .as_ref()
            .map(|snippet| snippet.highlight_lines.clone())
            .unwrap_or_default();
        let rows = lines.iter().enumerate().map(|(index, line)| {
            let number = index + 1;
            let highlighted = highlight.contains(&number);
            div()
                .flex()
                .items_start()
                .px_4()
                .when(highlighted, |row| {
                    row.bg(gpui::white().opacity(0.1))
                        .border_l_2()
                        .border_color(gpui::white())
                })
                .when(self.show_line_numbers, |row| {
                    row.child(
                        div()
                            .w_8()
                            .flex_none()
                            .pr_4()
                            .flex()
                            .justify_end()
                            .text_color(rgb(0x505050))
                            .child(number.to_string()),
                    )
                })
                .child(div().flex_1().whitespace_nowrap().child(if line.is_empty() {
                    " ".to_owned()
                } else {
                    line.clone()
                }))
        });
        let code_view = div()
            .id(("snippet-code", entity))
            .relative()
            .max_h(px(500.))
            .overflow_scroll()
            .bg(theme.bg)
            .child(
                div()
                    .py_4()
                    .font_family(theme.font_mono.clone())
                    .tw_text_xs()
                    .line_height(relative(1.625))
                    .text_color(theme.text_primary)
                    .children(rows),
            );

        let footer = div()
            .px_4()
            .py_2p5()
            .rounded_b(theme.rounded_xl() - px(1.))
            .bg(theme.surface_raised)
            .border_t_1()
            .border_color(theme.border)
            .flex()
            .items_center()
            .justify_between()
            .text_size(px(11.))
            .font_family(theme.font_mono.clone())
            .text_color(theme.text_subtle)
            .child(format!(
                "Runtime: {}",
                snippet
                    .as_ref()
                    .map(|snippet| snippet.label.clone())
                    .unwrap_or_default()
            ))
            .child(format!("{} lines", lines.len()));

        div()
            .w_full()
            .rounded(theme.rounded_xl())
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface)
            .overflow_hidden()
            .text_color(theme.text_primary)
            .line_height(relative(1.5))
            .tw_shadow_2xl()
            .child(header)
            .children(config)
            .child(code_view)
            .child(footer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // JavaScript's truthiness, which the demo's code reads its parameters by, is easy to get wrong in one case.
    #[test]
    fn parameters_read_as_javascript_reads_them() {
        let values: HashMap<SharedString, SnippetValue> = [
            ("stream".into(), SnippetValue::Bool(true)),
            ("off".into(), SnippetValue::Bool(false)),
            ("env".into(), SnippetValue::Text("staging".into())),
            ("empty".into(), SnippetValue::Text("".into())),
        ]
        .into_iter()
        .collect();
        let params = SnippetParams(&values);
        assert!(params.flag("stream"));
        assert!(!params.flag("off"));
        assert!(params.flag("env"));
        assert!(!params.flag("empty"));
        assert!(!params.flag("missing"));
        assert_eq!(params.text("env"), Some("staging"));
        assert_eq!(params.text("empty"), None);
        assert_eq!(params.text("stream"), None);
    }
}
