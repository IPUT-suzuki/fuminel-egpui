//! EasyUI's Expandable Search (<https://easyui.site/components/expandable-search>): a compact search pill that widens
//! with a spring when it is clicked or focused, with a ⌘K hint and a clear button.
//!
//! It is a view, as it holds its text and its focus:
//!
//! ```no_run
//! use egpui::ExpandableSearch;
//! use gpui::{Context, Entity, Window, prelude::*};
//!
//! struct Toolbar {
//!     search: Entity<ExpandableSearch>,
//! }
//!
//! impl Toolbar {
//!     fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
//!         let search = cx.new(|cx| {
//!             ExpandableSearch::new(window, cx)
//!                 .placeholder("Search components...")
//!                 .on_search(|query, _, _| println!("{query}"))
//!         });
//!         Self { search }
//!     }
//! }
//! # impl Render for Toolbar {
//! #     fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { self.search.clone() }
//! # }
//! ```
//!
//! # EasyUI との違い
//!
//! - Pressing the pill focuses the field at once, not after `setTimeout(…, 100)`. Tailwind's `sm:` (the ⌘K hint and
//!   `sm:text-sm`) is a window at least 640px wide.

use std::rc::Rc;

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, Hsla, IntoElement, ParentElement, Render, SharedString, Styled,
    Window, div, prelude::*, px, rgb,
};

use crate::focus::{focus_visible, is_focus_visible, outline};
use crate::icon::{Icon, IconName};
use crate::motion::{self, Spring, Tween};
use crate::tailwind::TailwindShadow;
use crate::tailwind::{BREAKPOINT_SM, TailwindText};
use crate::text_input::{InputFrame, TextInput, TextInputEvent};
use crate::theme::ActiveTheme;

type SearchHandler = Rc<dyn Fn(&str, &mut Window, &mut App) + 'static>;

/// A search pill that widens while it is in use.
pub struct ExpandableSearch {
    input: Entity<TextInput>,
    placeholder: SharedString,
    expanded: bool,
    /// The clear `<button>`: a tab stop while it shows.
    clear: FocusHandle,
    clear_hovered: bool,
    on_search: Option<SearchHandler>,
}

const COLLAPSED_PLACEHOLDER: &str = "Quick search...";

impl ExpandableSearch {
    /// A collapsed pill with EasyUI's placeholder (`Search components, props...`).
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            TextInput::new(window, cx)
                .placeholder(COLLAPSED_PLACEHOLDER)
                .placeholder_color(rgb(0x6b6b6b))
        });
        cx.subscribe_in(&input, window, Self::on_input).detach();
        Self {
            input,
            placeholder: "Search components, props...".into(),
            expanded: false,
            clear: cx.focus_handle().tab_stop(true),
            clear_hovered: false,
            on_search: None,
        }
    }

    /// The placeholder while it is expanded.
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Runs `handler` with the query whenever it changes, and with `""` when it is cleared.
    pub fn on_search(mut self, handler: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_search = Some(Rc::new(handler));
        self
    }

    /// The query.
    pub fn value<'a>(&self, cx: &'a App) -> &'a str {
        self.input.read(cx).value()
    }

    /// Whether it is expanded.
    pub fn is_expanded(&self) -> bool {
        self.expanded
    }

    fn set_expanded(&mut self, expanded: bool, cx: &mut Context<Self>) {
        if self.expanded == expanded {
            return;
        }
        self.expanded = expanded;
        let placeholder = if expanded {
            self.placeholder.clone()
        } else {
            COLLAPSED_PLACEHOLDER.into()
        };
        self.input
            .update(cx, |input, cx| input.set_placeholder(placeholder, cx));
        cx.notify();
    }

    fn search(&self, query: &str, window: &mut Window, cx: &mut App) {
        if let Some(on_search) = self.on_search.clone() {
            on_search(query, window, cx);
        }
    }

    fn on_input(
        &mut self,
        input: &Entity<TextInput>,
        event: &TextInputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TextInputEvent::Change => {
                let query = input.read(cx).value().to_owned();
                self.search(&query, window, cx);
                cx.notify();
            }
            TextInputEvent::Focus => self.set_expanded(true, cx),
            TextInputEvent::Blur if input.read(cx).value().is_empty() => self.set_expanded(false, cx),
            _ => {}
        }
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_expanded(false, cx);
        self.clear_hovered = false;
        self.input.update(cx, |input, cx| input.clear(cx));
        self.search("", window, cx);
    }
}

impl Focusable for ExpandableSearch {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

fn hex(color: u32) -> Hsla {
    rgb(color).into()
}

impl Render for ExpandableSearch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = cx.entity_id().as_u64() as usize;
        let target = if self.expanded { 1. } else { 0. };
        let open = motion::animate(window, cx, ("expandable-search", id), target, Spring::SNAPPY);
        let width = motion::lerp(160., 280., open);
        // framer-motion 13 mixes the two colors in sRGB as written (measured on easyui.site).
        let border = motion::mix_css(hex(0x1f1f1f), hex(0x4a4a4a), open);
        let bg = motion::mix_css(hex(0x0e0e0e), hex(0x141414), open);
        let has_value = !self.input.read(cx).value().is_empty();
        let focused = self.input.read(cx).is_focused(window);
        let sm = window.viewport_size().width >= BREAKPOINT_SM;
        let hint = motion::presence(
            window,
            cx,
            ("expandable-search-hint", id),
            !has_value,
            Tween::FRAMER_DEFAULT,
        );
        // The clear button's `hover:text-text-primary transition-colors`.
        let clear_hover = motion::animate(
            window,
            cx,
            ("expandable-search-clear-hover", id),
            if self.clear_hovered { 1. } else { 0. },
            Tween::TAILWIND,
        );
        let clear_color = motion::mix_css(theme.text_subtle, theme.text_primary, clear_hover);
        let clear_focused = is_focus_visible(&self.clear, window, cx);

        div().relative().flex().items_center().child(
            div()
                .id(("expandable-search-box", id))
                .flex()
                .items_center()
                .w(px(width))
                .h_9()
                .px_3()
                .rounded(theme.rounded_lg())
                .border_1()
                .border_color(border)
                .bg(bg)
                .tw_shadow_xs()
                .input_frame(&self.input, cx)
                .child(Icon::new(IconName::Search).size(px(14.)).color(theme.text_subtle))
                .child(
                    div()
                        .relative()
                        .ml_2()
                        .flex_1()
                        .min_w_0()
                        .map(|field| if sm { field.tw_text_sm() } else { field.tw_text_xs() })
                        .text_color(theme.text_primary)
                        .child(self.input.clone())
                        // `focus-visible:ring-2 focus-visible:ring-[var(--indicator-active)]`, around the field only.
                        .when(focused, |field| {
                            field.child(outline(px(0.), 2., 0., theme.indicator_active))
                        }),
                )
                .when(has_value, |pill| {
                    pill.child(
                        // A `<button>`: a tab stop, clicked by Enter and Space too.
                        div()
                            .id(("expandable-search-clear", id))
                            .relative()
                            .p_0p5()
                            .rounded(theme.rounded())
                            .cursor_pointer()
                            .track_focus(&self.clear)
                            .on_hover(cx.listener(|this, hovered, _, cx| {
                                this.clear_hovered = *hovered;
                                cx.notify();
                            }))
                            .on_click(cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.close(window, cx);
                            }))
                            .child(Icon::new(IconName::X).size(px(14.)).color(clear_color))
                            .when(clear_focused, |button| {
                                button.child(focus_visible(theme.rounded(), theme.indicator_active))
                            }),
                    )
                })
                .when_some(hint.filter(|_| sm), |pill, opacity| {
                    pill.child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap_0p5()
                            .px_1p5()
                            .py_0p5()
                            .rounded(theme.rounded())
                            .bg(theme.surface_raised)
                            .border_1()
                            .border_color(theme.border)
                            .text_size(px(10.))
                            .line_height(px(15.))
                            .text_color(theme.text_subtle)
                            .font_family(theme.font_mono.clone())
                            .opacity(opacity)
                            .child(Icon::new(IconName::Command).size(px(10.)).color(theme.text_subtle))
                            .child("K"),
                    )
                }),
        )
    }
}
