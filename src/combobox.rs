//! EasyUI's Combobox (<https://easyui.site/components/combobox>): a button that opens a searchable list of options,
//! one highlight gliding to the active row and the picked option checked.
//!
//! It is a view, as its search field is a [`TextInput`]:
//!
//! ```no_run
//! use egpui::{Combobox, ComboboxOption};
//! use gpui::{Context, Entity, Window, prelude::*};
//!
//! struct Settings {
//!     framework: Entity<Combobox>,
//! }
//!
//! impl Settings {
//!     fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
//!         let framework = cx.new(|cx| {
//!             Combobox::new(window, cx)
//!                 .options([
//!                     ComboboxOption::new("next", "Next.js").description("React framework"),
//!                     ComboboxOption::new("astro", "Astro").keywords(["islands"]),
//!                 ])
//!                 .default_value("next")
//!                 .placeholder("Framework")
//!                 .on_value_change(|value, _, _| println!("{value}"))
//!         });
//!         Self { framework }
//!     }
//! }
//! # impl Render for Settings {
//! #     fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { self.framework.clone() }
//! # }
//! ```
//!
//! # EasyUI との違い
//!
//! - `value` is [`Combobox::set_value`], which changes the option picked from outside; `defaultValue` is
//!   [`Combobox::default_value`]. `onValueChange` gets the value picked, never `null` (EasyUI calls it with picked
//!   values only).
//! - The popover's `scale` (0.96 to 1 on the way in, to 0.97 on the way out) is left out, and only its opacity moves:
//!   GPUI has no `transform` to scale its content with.
//! - An option's `icon` is an [`IconName`], drawn 16px in the row's color as `[&>svg]:size-4` and `currentColor` do.
//! - The matched part of a label is underlined right below the text: GPUI has no `underline-offset`.
//! - The page's `:focus-visible` outline (2px of `indicator_active`, 2px out) shows around the search field, cut by
//!   the popover's edge as `overflow-hidden` cuts it, and around the button with its ring when Enter or Escape closed
//!   the list or Tab reached it; not after a click, as in a browser.
//! - The popover is drawn over the page (`deferred`), which puts its search field last in GPUI's tab order. While it
//!   is open, Tab from the button goes into the field, and Tab and Shift+Tab from the field go on from the button,
//!   as in the DOM's order; Shift+Tab from the element after the combobox goes to the button.
//! - `className` (its `w-64`) is left out: the combobox is 256px wide.
//! - When the options overflow `max-h-64`, the list shows the page's 6px scrollbar (`index.css`'s
//!   `::-webkit-scrollbar`), which GPUI does not draw: the crate draws it, cut by the popover's rounded corner as
//!   Chrome cuts it.

use std::rc::Rc;

use gpui::{
    AnimationExt, AnyElement, App, Bounds, ClickEvent, Context, ElementId, Entity, FocusHandle, Focusable, FontWeight,
    HighlightStyle, Hsla, IntoElement, KeyDownEvent, ParentElement, Pixels, Render, ScrollHandle, SharedString,
    StyledText, Subscription, UnderlineStyle, Window, deferred, div, point, prelude::*, px, rgb, rgba,
};

use crate::focus::{self, focus_visible, is_focus_visible, outline};
use crate::form::keep_from_submitting;
use crate::icon::{Icon, IconName};
use crate::layout;
use crate::motion::{self, Easing, Spring, Tween, WithMotion};
use crate::scrollbar::{self, Scrollbar};
use crate::tailwind::ShadowSize;
use crate::tailwind::TailwindText;
use crate::tailwind::{
    NEUTRAL_100, NEUTRAL_200, NEUTRAL_300, NEUTRAL_400, NEUTRAL_500, NEUTRAL_600, NEUTRAL_700, NEUTRAL_800,
    NEUTRAL_900, NEUTRAL_950, WHITE,
};
use crate::text_input::{InputFrame, TextInput, TextInputEvent};
use crate::theme::{ActiveTheme, Theme};
use crate::truncate::TruncatedText;

/// The popover's way in.
const POPOVER: Spring = Spring::new(520., 38., 0.7);
/// The popover's way out: `{ duration: 0.1 }`, framer-motion's `easeOut`.
const POPOVER_EXIT: Tween = Tween::new(0.1, Easing::EASE_OUT);
/// The highlight and the check.
const GLIDE: Spring = Spring::new(520., 40., 0.6);
/// Below the button, less room than this opens the popover above it, when there is more room there.
const POPOVER_HEIGHT: f32 = 330.;
/// The list's `max-h-64`.
const LIST_HEIGHT: f32 = 256.;

type ChangeHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App) + 'static>;
type Build = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement + 'static>;
type ColorsEdit = Box<dyn Fn(&mut ComboboxColors)>;

/// The colors of a [`Combobox`]'s list, as [`Combobox::colors`] gets them.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct ComboboxColors {
    /// The panel's ground (and the trigger's).
    pub panel_background: Hsla,
    /// The panel's edge and the line under the search field.
    pub panel_border: Hsla,
    /// The 🔍.
    pub search_icon: Hsla,
    /// The text of the search field.
    pub search_text: Hsla,
    /// The search field's placeholder.
    pub placeholder: Hsla,
    /// The outline of the search field while a key has the focus on it. Transparent hides it.
    pub field_outline: Hsla,
    /// The ground that glides to the active row.
    pub highlight: Hsla,
    /// A row's label.
    pub option_text: Hsla,
    /// The active row's label.
    pub option_text_active: Hsla,
    /// The part of a label that the search matched.
    pub match_text: Hsla,
    /// The line under that part.
    pub match_underline: Hsla,
    /// A row's description.
    pub description: Hsla,
    /// The list's scrollbar's track.
    pub scrollbar_track: Hsla,
    /// The scrollbar's thumb.
    pub scrollbar_thumb: Hsla,
    /// The thumb under the pointer, and while dragged.
    pub scrollbar_thumb_hover: Hsla,
    /// The text at a row's end.
    pub aside: Hsla,
    /// The text of an empty list.
    pub empty: Hsla,
}

impl ComboboxColors {
    fn of(theme: &Theme) -> Self {
        let dark = theme.is_dark();
        let pick = |light: u32, night: u32| hex(if dark { night } else { light });
        let quiet = pick(NEUTRAL_400, NEUTRAL_500);
        Self {
            panel_background: pick(WHITE, NEUTRAL_950),
            panel_border: pick(NEUTRAL_200, NEUTRAL_800),
            search_icon: hex(NEUTRAL_400),
            search_text: pick(NEUTRAL_900, NEUTRAL_100),
            placeholder: quiet,
            field_outline: theme.indicator_active,
            highlight: if dark {
                hex(NEUTRAL_800).opacity(0.8)
            } else {
                hex(NEUTRAL_100)
            },
            option_text: pick(NEUTRAL_600, NEUTRAL_400),
            option_text_active: pick(NEUTRAL_900, WHITE),
            match_text: pick(NEUTRAL_950, WHITE),
            match_underline: pick(NEUTRAL_300, NEUTRAL_600),
            description: quiet,
            scrollbar_track: theme.bg,
            scrollbar_thumb: theme.border,
            scrollbar_thumb_hover: theme.border_hover,
            aside: quiet,
            empty: quiet,
        }
    }
}

type ElementBuild = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// What draws an option's description, as [`ComboboxOption::description_element`] takes it.
#[derive(Clone)]
struct DescriptionBuild(ElementBuild);

impl std::fmt::Debug for DescriptionBuild {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DescriptionBuild")
    }
}

/// An option of a [`Combobox`].
#[derive(Clone, Debug)]
pub struct ComboboxOption {
    value: SharedString,
    label: SharedString,
    description: Option<SharedString>,
    description_element: Option<DescriptionBuild>,
    icon: Option<IconName>,
    keywords: Vec<SharedString>,
    disabled: bool,
    aside: Option<SharedString>,
}

impl ComboboxOption {
    /// An option worth `value`, reading `label`.
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            description: None,
            description_element: None,
            icon: None,
            keywords: Vec::new(),
            disabled: false,
            aside: None,
        }
    }

    /// A line below the label; the search looks in it too.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Draws the line below the label as `build` returns it, in place of [`ComboboxOption::description`]'s text, for
    /// text of more than one font. It takes the line's size, color and font. The search still looks in the text given to
    /// [`ComboboxOption::description`].
    pub fn description_element<E: IntoElement>(mut self, build: impl Fn(&mut Window, &mut App) -> E + 'static) -> Self {
        self.description_element = Some(DescriptionBuild(Rc::new(move |window, cx| {
            build(window, cx).into_any_element()
        })));
        self
    }

    /// An icon before the label, and in the button while the option is picked.
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// More words the search finds the option by.
    pub fn keywords(mut self, keywords: impl IntoIterator<Item = impl Into<SharedString>>) -> Self {
        self.keywords = keywords.into_iter().map(Into::into).collect();
        self
    }

    /// Shows the option dimmed, and makes it impossible to pick.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Short text at the end of the option's row.
    pub fn aside(mut self, aside: impl Into<SharedString>) -> Self {
        self.aside = Some(aside.into());
        self
    }

    /// Whether the search `query` (trimmed and in lower case) finds the option.
    fn matches(&self, query: &str) -> bool {
        query.is_empty()
            || std::iter::once(&self.label)
                .chain(self.description.as_ref())
                .chain(&self.keywords)
                .any(|text| text.to_lowercase().contains(query))
    }

    /// `py-2` around the label's line and the description's.
    fn row_height(&self) -> f32 {
        16. + 20. + if self.has_description() { 16. } else { 0. }
    }

    fn has_description(&self) -> bool {
        self.description.is_some() || self.description_element.is_some()
    }
}

/// Which edge of the button the popover lines up with.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ComboboxAlign {
    /// Its left edge (`align="start"`).
    #[default]
    Start,
    /// Its right edge (`align="end"`).
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Bottom,
    Top,
}

/// A button that opens a searchable list of options to pick one.
pub struct Combobox {
    options: Vec<ComboboxOption>,
    selected: Option<SharedString>,
    placeholder: SharedString,
    search_placeholder: SharedString,
    empty_text: SharedString,
    align: ComboboxAlign,
    disabled: bool,
    aria_label: Option<SharedString>,
    on_value_change: Option<ChangeHandler>,
    trigger: FocusHandle,
    search: Entity<TextInput>,
    open: bool,
    side: Side,
    /// The active row, among the options the search finds.
    active: Option<usize>,
    scroll: ScrollHandle,
    trigger_bounds: Bounds<Pixels>,
    trigger_hovered: bool,
    /// Whether Enter or Space went down on the button: GPUI clicks the focused element on their key up, and a key
    /// pressed in the search field (Enter picking an option) comes up on the button.
    trigger_key_down: bool,
    inline: bool,
    inline_ready: bool,
    keep_active_index: bool,
    scrollbar_min_thumb: f32,
    scrollbar_page_motion: Option<Rc<dyn Fn(f32) -> Tween>>,
    check: bool,
    animated: bool,
    label_weight: Option<FontWeight>,
    description_font: Option<SharedString>,
    busy: bool,
    busy_value: Option<SharedString>,
    busy_indicator: Option<Build>,
    colors: Option<ColorsEdit>,
    _subscriptions: Vec<Subscription>,
}

impl Combobox {
    /// A combobox with no options.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextInput::new(window, cx));
        let trigger = cx.focus_handle().tab_stop(true);
        let window_handle = window.window_handle();
        let subscriptions = vec![
            cx.subscribe_in(&search, window, Self::on_search),
            // `usePopover` listens to `keydown` on the document: Escape anywhere closes the open popover.
            cx.observe_keystrokes(move |this, event, window, cx| {
                if this.open
                    && window.window_handle() == window_handle
                    && event.keystroke.key == "escape"
                    && !event.keystroke.modifiers.modified()
                {
                    this.close_to_trigger(true, window, cx);
                }
            }),
        ];
        Self {
            options: Vec::new(),
            selected: None,
            placeholder: "Select…".into(),
            search_placeholder: "Search…".into(),
            empty_text: "No results.".into(),
            align: ComboboxAlign::Start,
            disabled: false,
            aria_label: None,
            on_value_change: None,
            trigger,
            search,
            open: false,
            side: Side::Bottom,
            active: None,
            scroll: ScrollHandle::new(),
            trigger_bounds: Bounds::default(),
            trigger_hovered: false,
            trigger_key_down: false,
            inline: false,
            inline_ready: false,
            keep_active_index: false,
            scrollbar_min_thumb: scrollbar::WIDTH,
            scrollbar_page_motion: None,
            check: true,
            animated: true,
            label_weight: None,
            description_font: None,
            busy: false,
            busy_value: None,
            busy_indicator: None,
            colors: None,
            _subscriptions: subscriptions,
        }
    }

    /// The options, in order.
    pub fn options(mut self, options: impl IntoIterator<Item = ComboboxOption>) -> Self {
        self.options = options.into_iter().collect();
        self
    }

    /// The value picked at first.
    pub fn default_value(mut self, value: impl Into<SharedString>) -> Self {
        self.selected = Some(value.into());
        self
    }

    /// The button's text while no option is picked.
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// The search field's placeholder.
    pub fn search_placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.search_placeholder = placeholder.into();
        self
    }

    /// The text in place of the list when the search finds nothing.
    pub fn empty_text(mut self, text: impl Into<SharedString>) -> Self {
        self.empty_text = text.into();
        self
    }

    /// Which edge of the button the popover lines up with.
    pub fn align(mut self, align: ComboboxAlign) -> Self {
        self.align = align;
        self
    }

    /// Dims the button (to 50%) and stops it from opening.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The button's name for assistive technology (the placeholder otherwise).
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.aria_label = Some(label.into());
        self
    }

    /// Runs `handler` with the value of each option picked.
    pub fn on_value_change(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_value_change = Some(Rc::new(handler));
        self
    }

    /// Draws the list alone, in place and as wide as its parent, without the trigger and the popover: the search field
    /// over the rows, always shown. Picking a row runs [`Combobox::on_value_change`] and leaves the list as it is, and
    /// Escape is left to what holds the list.
    pub fn inline(mut self, inline: bool) -> Self {
        self.inline = inline;
        self
    }

    /// Whether the picked option's row has a ✓ (it does by default).
    pub fn check(mut self, check: bool) -> Self {
        self.check = check;
        self
    }

    /// Whether the highlight glides and the popover springs open (they do by default). Without it, at once.
    pub fn animated(mut self, animated: bool) -> Self {
        self.animated = animated;
        self
    }

    /// The weight of the rows' labels, in place of the one they inherit.
    pub fn label_weight(mut self, weight: FontWeight) -> Self {
        self.label_weight = Some(weight);
        self
    }

    /// The font of the rows' descriptions.
    pub fn description_font(mut self, family: impl Into<SharedString>) -> Self {
        self.description_font = Some(family.into());
        self
    }

    /// What the row named by [`Combobox::set_busy`] shows at its end: a spinner, for one. `build` runs each time the
    /// list is drawn.
    pub fn busy_indicator<E: IntoElement>(mut self, build: impl Fn(&mut Window, &mut App) -> E + 'static) -> Self {
        self.busy_indicator = Some(Rc::new(move |window, cx| build(window, cx).into_any_element()));
        self
    }

    /// Changes the theme's colors of the list.
    pub fn colors(mut self, edit: impl Fn(&mut ComboboxColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// Whether replaced options leave the active row at its place in the list ([`Combobox::set_options`]): the row
    /// of the same number, or the last. By default it follows the value it was on.
    pub fn keep_active_index(mut self, keep: bool) -> Self {
        self.keep_active_index = keep;
        self
    }

    /// The shortest the thumb of the list's scrollbar gets ([`scrollbar::WIDTH`] by default).
    pub fn scrollbar_min_thumb(mut self, length: f32) -> Self {
        self.scrollbar_min_thumb = length;
        self
    }

    /// Moves the list over a page pressed on its scrollbar's track, as [`Scrollbar::page_motion`]. Without it, the
    /// list is there at once.
    pub fn scrollbar_page_motion(mut self, motion: impl Fn(f32) -> Tween + 'static) -> Self {
        self.scrollbar_page_motion = Some(Rc::new(motion));
        self
    }

    /// The search field, to focus it, read it or empty it.
    pub fn search_input(&self) -> &Entity<TextInput> {
        &self.search
    }

    /// While `busy`, no row can be picked and every row but `value`'s is dimmed; that one shows
    /// [`Combobox::busy_indicator`].
    pub fn set_busy(&mut self, busy: bool, value: Option<SharedString>, cx: &mut Context<Self>) {
        self.busy = busy;
        self.busy_value = value;
        cx.notify();
    }

    /// Replaces the options. The active row stays on the same value when it is still listed, or, with
    /// [`Combobox::keep_active_index`], at the same place.
    pub fn set_options(&mut self, options: impl IntoIterator<Item = ComboboxOption>, cx: &mut Context<Self>) {
        let active = self
            .active
            .and_then(|index| self.items(cx).get(index).map(|option| option.value.clone()));
        self.options = options.into_iter().collect();
        let next = if self.keep_active_index {
            kept_index(self.active, self.items(cx).len())
        } else {
            same_or_first(&self.items(cx), active.as_ref())
        };
        self.active = next;
        cx.notify();
    }

    /// The value picked, if any.
    pub fn value(&self) -> Option<&SharedString> {
        self.selected.as_ref()
    }

    /// Picks the option worth `value` (none with `None`), running no handler.
    pub fn set_value(&mut self, value: Option<SharedString>, cx: &mut Context<Self>) {
        self.selected = value;
        cx.notify();
    }

    /// Disables or enables the button.
    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        self.disabled = disabled;
        if disabled {
            self.open = false;
        }
        cx.notify();
    }

    /// The query the search field holds, trimmed and in lower case.
    fn query(&self, cx: &App) -> String {
        self.search.read(cx).value().trim().to_lowercase()
    }

    /// The options the search finds.
    fn items(&self, cx: &App) -> Vec<&ComboboxOption> {
        let query = self.query(cx);
        self.options.iter().filter(|option| option.matches(&query)).collect()
    }

    fn set_open(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if open == self.open || (open && self.disabled) {
            return;
        }
        self.open = open;
        if open {
            let below = window.viewport_size().height - self.trigger_bounds.bottom();
            self.side = if below < px(POPOVER_HEIGHT) && self.trigger_bounds.top() > below {
                Side::Top
            } else {
                Side::Bottom
            };
            // The panel mounts afresh each time: an empty search, the picked option active, at the top.
            self.search.update(cx, |search, cx| {
                search.set_value("", cx);
                search.set_placeholder(self.search_placeholder.clone(), cx);
            });
            self.active = self
                .options
                .iter()
                .position(|option| Some(&option.value) == self.selected.as_ref())
                .or_else(|| self.options.iter().position(|option| !option.disabled));
            self.scroll.set_offset(point(px(0.), px(0.)));
            self.search.update(cx, |input, cx| input.focus(window, cx));
        }
        cx.notify();
    }

    /// Closes the popover and gives the button the focus, with its ring after a key.
    fn close_to_trigger(&mut self, by_key: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.set_open(false, window, cx);
        if by_key {
            focus::focus_from_key(&self.trigger, window, cx);
        } else {
            window.focus(&self.trigger, cx);
        }
    }

    fn pick(&mut self, index: usize, by_key: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(option) = self
            .items(cx)
            .get(index)
            .filter(|option| !option.disabled)
            .map(|option| option.value.clone())
        else {
            return;
        };
        self.selected = Some(option.clone());
        if self.inline {
            // Deferred, so that the handler can update this combobox.
            if let Some(on_value_change) = self.on_value_change.clone() {
                window.defer(cx, move |window, cx| on_value_change(&option, window, cx));
            }
            cx.notify();
            return;
        }
        if let Some(on_value_change) = self.on_value_change.clone() {
            on_value_change(&option, window, cx);
        }
        self.close_to_trigger(by_key, window, cx);
    }

    /// Moves the active row `step` rows, round the ends and past disabled options, and scrolls it into view.
    fn step(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(next) = step_enabled(&self.items(cx), self.active, step) else {
            return;
        };
        self.active = Some(next);
        self.scroll_into_view(next, cx);
        cx.notify();
    }

    /// Makes the first or the last row that can be picked the active one (Home and End).
    fn activate_end(&mut self, last: bool, cx: &mut Context<Self>) {
        let found = {
            let items = self.items(cx);
            if last {
                items.iter().rposition(|option| !option.disabled)
            } else {
                items.iter().position(|option| !option.disabled)
            }
        };
        if let Some(index) = found {
            self.active = Some(index);
            self.scroll_into_view(index, cx);
            cx.notify();
        }
    }

    /// Scrolls the list so that the row `index` shows, 4px inside its edge.
    fn scroll_into_view(&self, index: usize, cx: &App) {
        let items = self.items(cx);
        let (top, height) = row_box(&items, index);
        let viewport = f32::from(self.scroll.bounds().size.height);
        let scrolled = -f32::from(self.scroll.offset().y);
        let next = if top < scrolled {
            top - 4.
        } else if top + height > scrolled + viewport {
            top + height - viewport + 4.
        } else {
            return;
        };
        self.scroll.set_offset(point(px(0.), px(-next.max(0.))));
    }

    fn on_search(
        &mut self,
        _: &Entity<TextInput>,
        event: &TextInputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TextInputEvent::Change => {
                self.active = self.items(cx).iter().position(|option| !option.disabled);
                cx.notify();
            }
            TextInputEvent::Down => self.step(1, cx),
            TextInputEvent::Up => self.step(-1, cx),
            TextInputEvent::Enter => {
                if let Some(active) = self.active {
                    self.pick(active, true, window, cx);
                }
            }
            TextInputEvent::Escape if !self.inline => self.close_to_trigger(true, window, cx),
            _ => {}
        }
    }

    fn on_trigger_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        let keystroke = &event.keystroke;
        if !keystroke.modifiers.modified() {
            match keystroke.key.as_str() {
                "enter" | "space" => self.trigger_key_down = true,
                "up" | "down" => {
                    self.set_open(true, window, cx);
                    cx.stop_propagation();
                }
                // In the DOM, the open popover's search field comes right after the button.
                "tab" if self.open => {
                    let search = self.search.focus_handle(cx);
                    focus::focus_from_key(&search, window, cx);
                    cx.stop_propagation();
                }
                _ => {}
            }
        }
    }

    /// Tab and Shift+Tab in the search field: on from the button, as in the DOM's order.
    fn on_search_tab(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let others = gpui::Modifiers {
            shift: false,
            ..keystroke.modifiers
        };
        if self.inline || keystroke.key != "tab" || others.modified() || self.search.read(cx).is_composing() {
            return;
        }
        if keystroke.modifiers.shift {
            focus::focus_from_key(&self.trigger, window, cx);
            cx.stop_propagation();
            return;
        }
        window.focus(&self.trigger, cx);
        focus::tab(event, window, cx);
        // Drawn last, the field is the next tab stop when nothing focusable follows the combobox.
        if self.search.read(cx).is_focused(window) {
            focus::tab(event, window, cx);
        }
    }
}

/// Where the row `index` of `items` is in the list: its top (below the list's `p-1`) and its height.
fn row_box(items: &[&ComboboxOption], index: usize) -> (f32, f32) {
    let top = 4. + items.iter().take(index).map(|option| option.row_height()).sum::<f32>();
    (
        top,
        items.get(index).map(|option| option.row_height()).unwrap_or_default(),
    )
}

/// The row of `value` among `items`, or else the first that can be picked.
fn same_or_first(items: &[&ComboboxOption], value: Option<&SharedString>) -> Option<usize> {
    value
        .and_then(|value| items.iter().position(|option| &option.value == value))
        .or_else(|| items.iter().position(|option| !option.disabled))
}

/// The place of the active row among `len` rows, when it keeps the one it had; with none to show, it waits.
fn kept_index(active: Option<usize>, len: usize) -> Option<usize> {
    if len == 0 {
        active
    } else {
        Some(active.unwrap_or(0).min(len - 1))
    }
}

/// How opaque a row is: a disabled one is faded, and so is every row but the busy one while the list is busy.
fn row_opacity(disabled: bool, waiting: bool) -> f32 {
    let base = if disabled { 0.4 } else { 1. };
    if waiting { base * 0.5 } else { base }
}

/// The row `step` (1 or -1) rows from `from` that can be picked, round the ends; `None` with no such row.
fn step_enabled(items: &[&ComboboxOption], from: Option<usize>, step: isize) -> Option<usize> {
    let len = items.len() as isize;
    if len == 0 {
        return None;
    }
    // From no row, the first step lands on the first row (or the last, going up).
    let mut index = from.map_or(if step > 0 { -1 } else { len }, |from| from as isize);
    for _ in 0..len {
        index = (index + step).rem_euclid(len);
        if !items[index as usize].disabled {
            return Some(index as usize);
        }
    }
    None
}

/// Where `query` (in lower case) first falls in `label`, ignoring case.
fn highlight_range(label: &str, query: &str) -> Option<std::ops::Range<usize>> {
    if query.is_empty() {
        return None;
    }
    let lower = label.to_lowercase();
    // Lower-casing keeps the byte offsets of a label in ASCII only.
    if lower.len() != label.len() {
        return None;
    }
    lower.find(query).map(|start| start..start + query.len())
}

impl Focusable for Combobox {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.inline {
            self.search.focus_handle(cx)
        } else {
            self.trigger.clone()
        }
    }
}

fn hex(color: u32) -> Hsla {
    rgb(color).into()
}

impl Render for Combobox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let id = cx.entity_id().as_u64() as usize;
        let pick = |light: u32, dark_color: u32| if dark { hex(dark_color) } else { hex(light) };
        let f = |on: bool| if on { 1. } else { 0. };
        let open = self.open;
        let inline = self.inline;
        let animated = self.animated;
        let mut colors = ComboboxColors::of(&theme);
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        if inline {
            if !self.inline_ready {
                self.inline_ready = true;
                self.search.update(cx, |search, cx| {
                    search.set_placeholder(self.search_placeholder.clone(), cx);
                });
            }
            if self.active.is_none() {
                self.active = same_or_first(&self.items(cx), None);
            }
        }

        // The button: `transition-colors` between the resting, hovered and open borders.
        let hover = motion::animate(
            window,
            cx,
            ("combobox-hover", id),
            f(self.trigger_hovered && !self.disabled),
            Tween::TAILWIND,
        );
        let opened = motion::animate(window, cx, ("combobox-open", id), f(open), Tween::TAILWIND);
        let border = motion::mix_css(
            motion::mix_css(pick(NEUTRAL_200, NEUTRAL_800), pick(NEUTRAL_300, NEUTRAL_700), hover),
            pick(NEUTRAL_400, NEUTRAL_600),
            opened,
        );
        let surface = pick(WHITE, NEUTRAL_950);
        let current = self
            .options
            .iter()
            .find(|option| Some(&option.value) == self.selected.as_ref());
        let radius = theme.rounded_lg();
        let ring = !self.disabled && is_focus_visible(&self.trigger, window, cx);
        // A `<button>`: a tab stop unless disabled, clicked by Enter and Space too (GPUI clicks the focused element on
        // their key up), and focused by a click without the ring.
        let trigger = div()
            .id(("combobox-trigger", id))
            .track_focus(&self.trigger)
            .on_key_down(cx.listener(Self::on_trigger_key))
            .h_10()
            .w_full()
            .flex()
            .items_center()
            .gap_2p5()
            .rounded(radius)
            .border_1()
            .border_color(border)
            .bg(surface)
            .px_3()
            .tw_text_sm()
            .when(self.disabled, |button| button.opacity(0.5))
            .when(!self.disabled, |button| {
                button
                    .cursor_pointer()
                    .on_hover(cx.listener(|this, hovered, _, cx| {
                        this.trigger_hovered = *hovered;
                        cx.notify();
                    }))
                    .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                        let key_down = std::mem::take(&mut this.trigger_key_down);
                        if event.is_keyboard() && !key_down {
                            return;
                        }
                        let open = !this.open;
                        if open {
                            this.set_open(true, window, cx);
                        } else {
                            this.close_to_trigger(false, window, cx);
                        }
                    }))
            })
            .children(
                current
                    .and_then(|option| option.icon)
                    .map(|icon| Icon::new(icon).size(px(16.)).color(hex(NEUTRAL_500))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(match current {
                        Some(_) => pick(NEUTRAL_900, NEUTRAL_100),
                        None => pick(NEUTRAL_400, NEUTRAL_500),
                    })
                    .child(TruncatedText::new(
                        current.map_or(self.placeholder.clone(), |option| option.label.clone()),
                    )),
            )
            .child(
                Icon::new(IconName::ChevronsUpDown)
                    .size(px(16.))
                    .color(hex(NEUTRAL_400)),
            )
            .child(layout::on_bounds({
                let this = cx.entity().downgrade();
                move |bounds, _, cx| {
                    this.update(cx, |this, _| this.trigger_bounds = bounds).ok();
                }
            }));

        let shown = if inline {
            Some(1.)
        } else if !animated {
            open.then_some(1.)
        } else {
            motion::presence(
                window,
                cx,
                ("combobox-popover", id),
                open,
                if open {
                    motion::Transition::from(POPOVER)
                } else {
                    POPOVER_EXIT.into()
                },
            )
        };
        let popover = shown.map(|shown| {
            let shadow_color = if dark {
                rgba(0x00000066).into()
            } else {
                hex(NEUTRAL_900).opacity(0.05)
            };
            let query = self.query(cx);
            let items = self.items(cx);
            let search_focused = self.search.read(cx).is_focused(window);
            let content = 8. + items.iter().map(|option| option.row_height()).sum::<f32>();
            // The list is the popover's last box: its `overflow-hidden` cuts the bar by the corner inside its border.
            let scrollbar = (!items.is_empty() && content > LIST_HEIGHT).then(|| {
                Scrollbar::new(ElementId::from(("combobox-scrollbar", id)), &self.scroll, true)
                    .colors(
                        colors.scrollbar_track,
                        colors.scrollbar_thumb,
                        colors.scrollbar_thumb_hover,
                    )
                    .min_thumb(self.scrollbar_min_thumb)
                    .when_some(self.scrollbar_page_motion.clone(), |bar, motion| {
                        bar.page_motion(move |distance| motion(distance))
                    })
                    // A list drawn in place has no corner to cut the bar by.
                    .when(!inline, |bar| bar.end_corner(theme.rounded_xl() - px(1.)))
            });
            self.search.update(cx, |search, _| {
                search.set_placeholder_color(colors.placeholder);
            });
            let highlight = self.active.filter(|&active| active < items.len()).map(|active| {
                let (top, height) = row_box(&items, active);
                let (top, height) = if animated {
                    (
                        motion::animate(window, cx, ("combobox-highlight-top", id), top, GLIDE),
                        motion::animate(window, cx, ("combobox-highlight-height", id), height, GLIDE),
                    )
                } else {
                    (top, height)
                };
                div()
                    .absolute()
                    .left_1()
                    .right_1()
                    .top(px(top))
                    .h(px(height.max(0.)))
                    .rounded(radius)
                    .bg(colors.highlight)
            });
            let rows: Vec<_> = items
                .iter()
                .enumerate()
                .map(|(index, option)| {
                    let is_active = self.active == Some(index);
                    let lit = if animated {
                        motion::animate(
                            window,
                            cx,
                            (ElementId::from(("combobox-row", id)), option.value.clone()),
                            f(is_active),
                            Tween::TAILWIND,
                        )
                    } else {
                        f(is_active)
                    };
                    let color = motion::mix_css(colors.option_text, colors.option_text_active, lit);
                    let label = StyledText::new(option.label.clone()).with_highlights(
                        highlight_range(&option.label, &query).map(|range| {
                            (
                                range,
                                HighlightStyle {
                                    color: Some(colors.match_text),
                                    underline: Some(UnderlineStyle {
                                        thickness: px(1.),
                                        color: Some(colors.match_underline),
                                        wavy: false,
                                    }),
                                    ..Default::default()
                                },
                            )
                        }),
                    );
                    let disabled = option.disabled;
                    let selected = self.check && Some(&option.value) == self.selected.as_ref();
                    let busy = self.busy;
                    let busy_here = busy && self.busy_value.as_ref() == Some(&option.value);
                    let opacity = row_opacity(disabled, busy && !busy_here);
                    let indicator = busy_here
                        .then(|| self.busy_indicator.as_ref().map(|build| build(window, cx)))
                        .flatten();
                    let description_font = self.description_font.clone();
                    let description = match &option.description_element {
                        Some(build) => Some((build.0)(window, cx)),
                        None => option
                            .description
                            .clone()
                            .map(|text| TruncatedText::new(text).into_any_element()),
                    };
                    div()
                        .id(("combobox-option", index))
                        .relative()
                        .flex()
                        .items_center()
                        .gap_2p5()
                        .rounded(radius)
                        .px_2p5()
                        .py_2()
                        .tw_text_sm()
                        .text_color(color)
                        .map(|row| {
                            if disabled {
                                row.cursor_not_allowed()
                            } else {
                                row.when(!busy, |row| row.cursor_pointer())
                            }
                        })
                        .when(opacity < 1., |row| row.opacity(opacity))
                        .on_mouse_move(cx.listener(move |this, _, _, cx| {
                            if !disabled && this.active != Some(index) {
                                this.active = Some(index);
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |this, _, window, cx| this.pick(index, false, window, cx)))
                        .children(option.icon.map(|icon| Icon::new(icon).size(px(16.)).color(color)))
                        .child(
                            div()
                                .relative()
                                .min_w_0()
                                .flex_1()
                                .child(
                                    div()
                                        .truncate()
                                        .when_some(self.label_weight, |label, weight| label.font_weight(weight))
                                        .child(label),
                                )
                                .children(description.map(|description| {
                                    div()
                                        .truncate()
                                        .when_some(description_font, |line, family| line.font_family(family))
                                        .tw_text_xs()
                                        .text_color(colors.description)
                                        .child(description)
                                })),
                        )
                        .children(
                            option
                                .aside
                                .clone()
                                .filter(|_| indicator.is_none())
                                .map(|aside| div().flex_none().tw_text_xs().text_color(colors.aside).child(aside)),
                        )
                        .children(indicator)
                        .when(selected, |row| {
                            row.child(div().size_4().flex().items_center().justify_center().with_motion(
                                ("combobox-check", id),
                                GLIDE,
                                move |mark, delta| {
                                    mark.opacity(delta.clamp(0., 1.)).child(
                                        Icon::new(IconName::Check)
                                            .size(px(16.) * motion::lerp(0.4, 1., delta).max(0.))
                                            .color(color),
                                    )
                                },
                            ))
                        })
                })
                .collect();
            let empty = items.is_empty().then(|| {
                let text = div()
                    .px_3()
                    .py_6()
                    .text_center()
                    .tw_text_sm()
                    .text_color(colors.empty)
                    .child(self.empty_text.clone());
                // A list drawn in place has no popover to fade in with.
                if inline || !animated {
                    return text.into_any_element();
                }
                text.with_animation(
                    ("combobox-empty", id),
                    Tween::FRAMER_DEFAULT.animation(),
                    |text, delta| text.opacity(delta),
                )
                .into_any_element()
            });
            let trigger_bounds = self.trigger_bounds;
            let panel = div()
                .id(("combobox-popover", id))
                .overflow_hidden()
                .rounded(theme.rounded_xl())
                .border_1()
                .border_color(colors.panel_border)
                .bg(colors.panel_background)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .border_b_1()
                        .border_color(colors.panel_border)
                        .px_3()
                        .input_frame(&self.search, cx)
                        .child(Icon::new(IconName::Search).size(px(16.)).color(colors.search_icon))
                        .child(
                            div()
                                .relative()
                                .flex_1()
                                .min_w_0()
                                .h_10()
                                .flex()
                                .items_center()
                                .tw_text_sm()
                                .text_color(colors.search_text)
                                // Home and End move the active row instead of the cursor.
                                .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                                    let key = event.keystroke.key.as_str();
                                    if matches!(key, "home" | "end")
                                        && !event.keystroke.modifiers.modified()
                                        && !this.search.read(cx).is_composing()
                                    {
                                        this.activate_end(key == "end", cx);
                                        cx.stop_propagation();
                                    } else {
                                        this.on_search_tab(event, window, cx);
                                    }
                                }))
                                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                                    // A list drawn in place keeps Enter from what holds it.
                                    if inline && event.keystroke.key == "enter" && !this.search.read(cx).is_composing()
                                    {
                                        cx.stop_propagation();
                                    }
                                }))
                                .child(div().w_full().child(self.search.clone()))
                                // The page's `:focus-visible` outline, which `outline-none` does not take away.
                                .when(search_focused, |field| {
                                    field.child(focus_visible(px(0.), colors.field_outline))
                                }),
                        ),
                )
                .child(
                    div()
                        .relative()
                        .child(
                            div()
                                .id(("combobox-list", id))
                                .max_h(px(LIST_HEIGHT))
                                .overflow_y_scroll()
                                .track_scroll(&self.scroll)
                                .child(
                                    div()
                                        .relative()
                                        .p_1()
                                        // The scrollbar takes its width from the rows, as in Chrome.
                                        .when(scrollbar.is_some(), |list| list.mr(px(scrollbar::WIDTH)))
                                        .children(highlight.filter(|_| !items.is_empty()))
                                        .children(rows)
                                        .children(empty),
                                ),
                        )
                        .children(scrollbar),
                );
            if inline {
                return panel.w_full().into_any_element();
            }
            deferred(
                panel
                    .absolute()
                    .map(|popover| match self.side {
                        Side::Bottom => popover.top(px(48.)),
                        Side::Top => popover.bottom(px(48.)),
                    })
                    .map(|popover| match self.align {
                        ComboboxAlign::End => popover.right_0(),
                        _ => popover.left_0(),
                    })
                    .w_full()
                    .min_w(px(224.))
                    .shadow(ShadowSize::Lg.colored(shadow_color))
                    .opacity(shown.clamp(0., 1.))
                    .occlude()
                    .on_mouse_down_out(cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                        // A press on the button toggles it from its own handler.
                        if !trigger_bounds.contains(&event.position) {
                            this.set_open(false, window, cx);
                        }
                    })),
            )
            .with_priority(1)
            .into_any_element()
        });

        // `focus-visible:ring-2 ring-neutral-400/40 dark:ring-neutral-600/50` and the page's outline.
        let ring_color = if dark {
            hex(NEUTRAL_600).opacity(0.5)
        } else {
            hex(NEUTRAL_400).opacity(0.4)
        };
        // Enter in the search field picks an option: its `preventDefault()` keeps a form around from submitting.
        keep_from_submitting(div())
            .relative()
            .map(|root| {
                if inline {
                    root.w_full()
                } else {
                    root.w(px(256.)).child(trigger)
                }
            })
            .when(ring && !inline, |root| {
                root.child(outline(radius, 2., 0., ring_color))
                    .child(focus_visible(radius, theme.indicator_active))
            })
            .children(popover)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> Vec<ComboboxOption> {
        vec![
            ComboboxOption::new("next", "Next.js").description("React framework"),
            ComboboxOption::new("astro", "Astro").keywords(["islands"]),
            ComboboxOption::new("vite", "Vite")
                .description("Dev server")
                .disabled(true),
        ]
    }

    #[test]
    fn the_search_looks_in_labels_descriptions_and_keywords() {
        let options = options();
        let found = |query: &str| {
            options
                .iter()
                .filter(|option| option.matches(query))
                .map(|option| option.value.as_ref())
                .collect::<Vec<_>>()
        };
        assert_eq!(found(""), ["next", "astro", "vite"]);
        assert_eq!(found("react"), ["next"]);
        assert_eq!(found("island"), ["astro"]);
        assert_eq!(found("zzz"), Vec::<&str>::new());
    }

    #[test]
    fn rows_stack_below_the_list_padding() {
        let options = options();
        let items: Vec<_> = options.iter().collect();
        assert_eq!(row_box(&items, 0), (4., 52.));
        assert_eq!(row_box(&items, 1), (56., 36.));
        assert_eq!(row_box(&items, 2), (92., 52.));
    }

    #[test]
    fn the_arrow_keys_go_round_past_disabled_rows() {
        let options = options();
        let items: Vec<_> = options.iter().collect();
        assert_eq!(step_enabled(&items, Some(1), 1), Some(0));
        assert_eq!(step_enabled(&items, Some(0), -1), Some(1));
        assert_eq!(step_enabled(&items, None, 1), Some(0));
        assert_eq!(step_enabled(&[], None, 1), None);
    }

    #[test]
    fn the_match_is_found_ignoring_case() {
        assert_eq!(highlight_range("Next.js", "next"), Some(0..4));
        assert_eq!(highlight_range("SvelteKit", "kit"), Some(6..9));
        assert_eq!(highlight_range("Remix", ""), None);
    }

    #[test]
    fn replaced_options_keep_the_active_row_on_its_value() {
        let options = [
            ComboboxOption::new("a", "A").disabled(true),
            ComboboxOption::new("b", "B"),
            ComboboxOption::new("c", "C").aside("3"),
        ];
        let items: Vec<&ComboboxOption> = options.iter().collect();
        assert_eq!(super::same_or_first(&items, Some(&"c".into())), Some(2));
        assert_eq!(super::same_or_first(&items, Some(&"gone".into())), Some(1));
        assert_eq!(options[2].aside.as_deref(), Some("3"));
    }

    #[test]
    fn a_busy_list_dims_the_other_rows() {
        assert_eq!(super::row_opacity(false, false), 1.);
        assert_eq!(super::row_opacity(false, true), 0.5);
        assert_eq!(super::row_opacity(true, false), 0.4);
    }

    #[test]
    fn a_drawn_description_takes_a_line_and_leaves_the_search_to_the_text() {
        let plain = ComboboxOption::new("v", "Label");
        let drawn = plain.clone().description_element(|_, _| gpui::div());
        assert_eq!(drawn.row_height(), plain.row_height() + 16.);
        assert!(!drawn.matches("project"));
        assert!(drawn.description("project").matches("project"));
    }

    #[test]
    fn a_kept_row_stays_at_its_place() {
        assert_eq!(super::kept_index(Some(2), 5), Some(2));
        assert_eq!(super::kept_index(Some(4), 2), Some(1));
        assert_eq!(super::kept_index(Some(4), 0), Some(4));
        assert_eq!(super::kept_index(None, 3), Some(0));
    }
}
