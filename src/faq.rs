//! EasyUI's FAQ (<https://easyui.site/components/faq>): questions that open to their answers with their height
//! following `springGentle`, with an optional search field and category pills above them.
//!
//! It is a view, as its search field is a [`TextInput`]:
//!
//! ```no_run
//! use egpui::{FAQ, FAQItem};
//! use gpui::{Context, Entity, Window, prelude::*};
//!
//! struct Help {
//!     faq: Entity<FAQ>,
//! }
//!
//! impl Help {
//!     fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
//!         let faq = cx.new(|cx| {
//!             FAQ::new(window, cx)
//!                 .items([
//!                     FAQItem::new("install", "How do I install it?", "With the CLI.").category("Setup"),
//!                     FAQItem::new("theme", "Can I change the colors?", "Set a Theme.").category("Styling"),
//!                 ])
//!                 .searchable(true)
//!                 .show_categories(true)
//!                 .default_open(["install"])
//!         });
//!         Self { faq }
//!     }
//! }
//! # impl Render for Help {
//! #     fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { self.faq.clone() }
//! # }
//! ```
//!
//! # EasyUI との違い
//!
//! - `openIds` (controlled) is [`FAQ::open_ids`] and [`FAQ::set_open_ids`]. A press then only runs
//!   [`FAQ::on_open_change`]; to show the new ids, set them from there through `window.defer`, as GPUI does not let
//!   the parent change the FAQ from inside the FAQ's own call.
//! - `answer` is a text ([`FAQItem::new`]) or an element built each frame ([`FAQItem::answer_with`]); the search
//!   looks in a text answer only, as EasyUI looks only in string answers. `icon` is an [`IconName`], colored as its
//!   `span` colors it; `renderIcon` is [`FAQ::render_icon`].
//! - An answer's height is measured while drawing: the first frame of an item open at first is drawn closed.
//! - The page's `:focus-visible` outline and `focus-ring` show around the search field while it has the focus. The
//!   question buttons' `focus-ring` is cut where it leaves the card (its `overflow-hidden`), as in EasyUI.
//! - The `aria-*`, `role` and `id` attributes and `className` are left out.
//! - `group-hover:text-white` makes a hovered question white in the light palette too, as in EasyUI.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, ClickEvent, Context, ElementId, Entity, FocusHandle, FontWeight, Hsla, IntoElement, ParentElement,
    Render, SharedString, Styled, Subscription, Window, div, prelude::*, px, relative, rgb,
};

use crate::focus::{accepts_click, focus_ring, is_focus_visible, outline_with_border};
use crate::icon::{Icon, IconName};
use crate::layout::auto_height;
use crate::motion::Tween;
use crate::motion::{self, Spring};
use crate::tailwind::{BREAKPOINT_SM, TailwindText};
use crate::text_input::{InputFrame, TextInput, TextInputEvent};
use crate::theme::{ActiveTheme, shadow};

type AnswerBuilder = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement + 'static>;
type IconRenderer = Rc<dyn Fn(bool, &mut Window, &mut App) -> AnyElement + 'static>;
type OpenChangeHandler = Rc<dyn Fn(&[SharedString], &mut Window, &mut App) + 'static>;

/// The indicator of whether an item is open (`iconStyle`).
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FAQIconStyle {
    /// A chevron that turns over (`chevron`).
    #[default]
    Chevron,
    /// A plus that becomes a minus, turning over (`plus-minus`).
    PlusMinus,
    /// The chevron unless [`FAQ::render_icon`] draws one (`custom`).
    Custom,
}

/// How the items are laid out (`variant`).
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FAQVariant {
    /// One card, the items divided by lines (`unified`).
    #[default]
    Unified,
    /// A card for each item (`separated`).
    Separated,
}

#[derive(Clone)]
enum Answer {
    Text(SharedString),
    Element(AnswerBuilder),
}

/// A question of a [`FAQ`] (EasyUI's `FAQItem`).
#[derive(Clone)]
pub struct FAQItem {
    id: SharedString,
    question: SharedString,
    answer: Answer,
    category: Option<SharedString>,
    badge: Option<SharedString>,
    icon: Option<IconName>,
}

impl FAQItem {
    /// `question`, answered by `answer`. `id` tells it apart from the other items.
    pub fn new(
        id: impl Into<SharedString>,
        question: impl Into<SharedString>,
        answer: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            question: question.into(),
            answer: Answer::Text(answer.into()),
            category: None,
            badge: None,
            icon: None,
        }
    }

    /// Answers with an element that `build` makes each frame (a `ReactNode` answer), in place of the text.
    pub fn answer_with(mut self, build: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.answer = Answer::Element(Rc::new(build));
        self
    }

    /// The category the pills filter by.
    pub fn category(mut self, category: impl Into<SharedString>) -> Self {
        self.category = Some(category.into());
        self
    }

    /// A small label under the question.
    pub fn badge(mut self, badge: impl Into<SharedString>) -> Self {
        self.badge = Some(badge.into());
        self
    }

    /// An icon before the question.
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Whether the search finds the item: `query` (in lower case) in the question or a text answer.
    fn matches(&self, query: &str) -> bool {
        self.question.to_lowercase().contains(query)
            || matches!(&self.answer, Answer::Text(text) if text.to_lowercase().contains(query))
    }
}

/// The questions and answers. See the [module](self).
#[allow(clippy::upper_case_acronyms)]
pub struct FAQ {
    items: Vec<FAQItem>,
    allow_multiple: bool,
    open: Vec<SharedString>,
    controlled: bool,
    on_open_change: Option<OpenChangeHandler>,
    icon_style: FAQIconStyle,
    render_icon: Option<IconRenderer>,
    searchable: bool,
    search: Entity<TextInput>,
    search_placeholder: SharedString,
    show_categories: bool,
    category: SharedString,
    variant: FAQVariant,
    /// The item whose question the pointer is over (`group-hover`).
    hovered: Option<SharedString>,
    /// The pills' and the questions' focus handles: they are `<button>`s, so Tab stops at them.
    focus: HashMap<String, FocusHandle>,
    _subscriptions: Vec<Subscription>,
}

impl FAQ {
    /// A FAQ with no items: one open at a time, chevrons, no search, no pills, one card.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextInput::new(window, cx));
        let subscriptions = vec![cx.subscribe_in(&search, window, |_, _, event, _, cx| {
            if matches!(
                event,
                TextInputEvent::Change | TextInputEvent::Focus | TextInputEvent::Blur
            ) {
                cx.notify();
            }
        })];
        Self {
            items: Vec::new(),
            allow_multiple: false,
            open: Vec::new(),
            controlled: false,
            on_open_change: None,
            icon_style: FAQIconStyle::Chevron,
            render_icon: None,
            searchable: false,
            search,
            search_placeholder: "Search questions...".into(),
            show_categories: false,
            category: "All".into(),
            variant: FAQVariant::Unified,
            hovered: None,
            focus: HashMap::new(),
            _subscriptions: subscriptions,
        }
    }

    /// The questions.
    pub fn items(mut self, items: impl IntoIterator<Item = FAQItem>) -> Self {
        self.items = items.into_iter().collect();
        self
    }

    /// Whether several items can be open at once (`false`: opening one closes the others).
    pub fn allow_multiple(mut self, allow: bool) -> Self {
        self.allow_multiple = allow;
        self
    }

    /// The ids of the items open at first (`defaultOpen`).
    pub fn default_open<S: Into<SharedString>>(mut self, ids: impl IntoIterator<Item = S>) -> Self {
        self.open = ids.into_iter().map(Into::into).collect();
        self
    }

    /// The ids of the items open, kept by the parent (`openIds`): a press no longer opens or closes an item by
    /// itself, and only runs [`FAQ::on_open_change`].
    pub fn open_ids<S: Into<SharedString>>(mut self, ids: impl IntoIterator<Item = S>) -> Self {
        self.open = ids.into_iter().map(Into::into).collect();
        self.controlled = true;
        self
    }

    /// Sets the ids of the items open, and keeps them for the parent from now on (`openIds`).
    pub fn set_open_ids(&mut self, ids: Vec<SharedString>, cx: &mut Context<Self>) {
        self.open = ids;
        self.controlled = true;
        cx.notify();
    }

    /// The ids of the items open.
    pub fn opened(&self) -> &[SharedString] {
        &self.open
    }

    /// Runs `handler` with the ids that a press opens (`onOpenChange`).
    pub fn on_open_change(mut self, handler: impl Fn(&[SharedString], &mut Window, &mut App) + 'static) -> Self {
        self.on_open_change = Some(Rc::new(handler));
        self
    }

    /// The indicator of whether an item is open.
    pub fn icon_style(mut self, style: FAQIconStyle) -> Self {
        self.icon_style = style;
        self
    }

    /// Draws the indicator with `render` (given whether the item is open), in place of [`FAQ::icon_style`]'s.
    pub fn render_icon(mut self, render: impl Fn(bool, &mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.render_icon = Some(Rc::new(render));
        self
    }

    /// Whether a search field filters the items.
    pub fn searchable(mut self, searchable: bool) -> Self {
        self.searchable = searchable;
        self
    }

    /// The search field's placeholder.
    pub fn search_placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.search_placeholder = placeholder.into();
        self
    }

    /// Whether pills filter the items by category.
    pub fn show_categories(mut self, show: bool) -> Self {
        self.show_categories = show;
        self
    }

    /// How the items are laid out.
    pub fn variant(mut self, variant: FAQVariant) -> Self {
        self.variant = variant;
        self
    }

    fn focus_handle(&mut self, name: String, cx: &mut Context<Self>) -> FocusHandle {
        self.focus
            .entry(name)
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }

    /// `All` and each item's category in order, when [`FAQ::show_categories`] and any item has one.
    fn categories(&self) -> Vec<SharedString> {
        if !self.show_categories {
            return Vec::new();
        }
        let mut categories: Vec<SharedString> = Vec::new();
        for category in self.items.iter().filter_map(|item| item.category.as_ref()) {
            if !categories.contains(category) {
                categories.push(category.clone());
            }
        }
        if categories.is_empty() {
            return categories;
        }
        categories.insert(0, "All".into());
        categories
    }

    /// The items the category and the search find.
    fn filtered(&self, cx: &App) -> Vec<FAQItem> {
        let query = self.search.read(cx).value();
        let blank = query.trim().is_empty();
        let query = query.to_lowercase();
        self.items
            .iter()
            .filter(|item| self.category == "All" || item.category.as_ref() == Some(&self.category))
            .filter(|item| blank || item.matches(&query))
            .cloned()
            .collect()
    }

    fn toggle(&mut self, id: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let mut next = self.open.clone();
        let was_open = next.contains(id);
        if self.allow_multiple {
            if was_open {
                next.retain(|other| other != id);
            } else {
                next.push(id.clone());
            }
        } else {
            next.clear();
            if !was_open {
                next.push(id.clone());
            }
        }
        if !self.controlled {
            self.open = next.clone();
            cx.notify();
        }
        if let Some(handler) = self.on_open_change.clone() {
            handler(&next, window, cx);
        }
    }

    /// The indicator: `renderIcon`'s, or a chevron or plus/minus that turns over with `springSnappy`.
    fn indicator(
        &self,
        id: &SharedString,
        open: bool,
        hover: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(render) = self.render_icon.clone() {
            return render(open, window, cx);
        }
        let entity = cx.entity_id().as_u64() as usize;
        let turn = motion::animate(
            window,
            cx,
            (ElementId::from(("faq-indicator", entity)), id.clone()),
            if open { std::f32::consts::PI } else { 0. },
            Spring::SNAPPY,
        );
        let name = match (self.icon_style, open) {
            (FAQIconStyle::PlusMinus, true) => IconName::Minus,
            (FAQIconStyle::PlusMinus, false) => IconName::Plus,
            _ => IconName::ChevronDown,
        };
        let color = motion::mix_css(hex(0x6f6f6f), cx.theme().text_primary, hover);
        Icon::new(name)
            .size(px(16.))
            .color(color)
            .rotate(gpui::radians(turn))
            .into_any_element()
    }
}

fn hex(color: u32) -> Hsla {
    rgb(color).into()
}

impl Render for FAQ {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let entity = cx.entity_id().as_u64() as usize;
        let wide = window.viewport_size().width >= BREAKPOINT_SM;
        let key = |name: &'static str, id: &SharedString| {
            ElementId::NamedChild(Arc::new(ElementId::from((name, entity))), id.clone())
        };

        let mut root = div()
            .w_full()
            .max_w(px(768.))
            .mx_auto()
            .flex()
            .flex_col()
            .gap_4()
            .line_height(relative(1.5));

        if self.searchable {
            let placeholder = self.search_placeholder.clone();
            self.search.update(cx, |search, cx| {
                if search.placeholder_text() != &placeholder {
                    search.set_placeholder(placeholder, cx);
                }
                search.set_placeholder_color(theme.text_subtle);
            });
            let focused = self.search.read(cx).is_focused(window);
            let lit = motion::animate(
                window,
                cx,
                ("faq-search", entity),
                if focused { 1. } else { 0. },
                Tween::TAILWIND,
            );
            let radius = theme.rounded_xl();
            root = root.child(
                div()
                    .id(("faq-search-box", entity))
                    .relative()
                    .h_10()
                    .w_full()
                    .flex()
                    .items_center()
                    .pl_10()
                    .pr_4()
                    .rounded(radius)
                    .border_1()
                    .border_color(motion::mix_css(theme.border, theme.border_hover, lit))
                    .bg(theme.surface_raised)
                    .tw_text_xs()
                    .text_color(theme.text_primary)
                    .input_frame(&self.search, cx)
                    .child(
                        div()
                            .absolute()
                            .left(px(14.))
                            .top_0()
                            .bottom_0()
                            .flex()
                            .items_center()
                            .child(Icon::new(IconName::Search).size(px(16.)).color(theme.text_subtle)),
                    )
                    .child(div().w_full().child(self.search.clone()))
                    // `focus-visible:ring-2 ring-[var(--indicator-active)]`, then `.focus-ring`'s outline over it.
                    .when(focused, |field| {
                        field
                            .child(outline_with_border(radius, 1., 2., 0., theme.indicator_active))
                            .child(outline_with_border(radius, 1., 1., 1., theme.accent_ring))
                    }),
            );
        }

        let categories = self.categories();
        if categories.len() > 1 {
            let pills: Vec<AnyElement> = categories
                .into_iter()
                .enumerate()
                .map(|(index, category)| {
                    let selected = self.category == category;
                    let pick = category.clone();
                    let handle = self.focus_handle(format!("category-{category}"), cx);
                    let ring = is_focus_visible(&handle, window, cx);
                    div()
                        .id(("faq-category", index))
                        .track_focus(&handle)
                        .relative()
                        .flex_none()
                        .px_3()
                        .py_1p5()
                        .rounded(theme.rounded_lg())
                        .tw_text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .cursor_pointer()
                        .map(|pill| {
                            if selected {
                                pill.bg(theme.surface_raised)
                                    .text_color(theme.text_primary)
                                    .border_1()
                                    .border_color(theme.border)
                            } else {
                                pill.text_color(theme.text_subtle)
                                    .hover(|pill| pill.text_color(theme.text_primary).bg(theme.surface))
                            }
                        })
                        .on_click(cx.listener({
                            let handle = handle.clone();
                            move |this, event: &ClickEvent, _, cx| {
                                if !accepts_click(&handle, event, cx) {
                                    return;
                                }
                                this.category = pick.clone();
                                cx.notify();
                            }
                        }))
                        .child(category)
                        // `.focus-ring:focus-visible`.
                        .when(ring, |pill| {
                            pill.child(outline_with_border(
                                theme.rounded_lg(),
                                if selected { 1. } else { 0. },
                                1.,
                                1.,
                                theme.accent_ring,
                            ))
                        })
                        .into_any_element()
                })
                .collect();
            root = root.child(
                div()
                    .id(("faq-categories", entity))
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .overflow_x_scroll()
                    // `overflow-x-auto` makes the other axis `auto` too: a pill's outline is cut at the top.
                    .overflow_y_hidden()
                    .pb_1()
                    .children(pills),
            );
        }

        let items = self.filtered(cx);
        if items.is_empty() {
            return root.child(
                div()
                    .p_8()
                    .flex()
                    .flex_col()
                    .items_center()
                    .rounded(theme.rounded_xl())
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.surface)
                    .child(
                        div().mb_2().opacity(0.6).child(
                            Icon::new(IconName::CircleQuestionMark)
                                .size(px(24.))
                                .color(theme.text_subtle),
                        ),
                    )
                    .child(
                        div()
                            .tw_text_xs()
                            .text_color(theme.text_subtle)
                            .child("No matching questions found."),
                    ),
            );
        }

        let separated = self.variant == FAQVariant::Separated;
        let count = items.len();
        let rows: Vec<AnyElement> = items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let open = self.open.contains(&item.id);
                let hovered = self.hovered.as_ref() == Some(&item.id);
                let hover = motion::animate(
                    window,
                    cx,
                    key("faq-hover", &item.id),
                    if hovered { 1. } else { 0. },
                    Tween::TAILWIND,
                );
                // `AnimatePresence initial={false}`: an item open at first does not unfold.
                let shown = motion::animate(
                    window,
                    cx,
                    key("faq-shown", &item.id),
                    if open { 1. } else { 0. },
                    Spring::GENTLE,
                );

                let question = div()
                    .child(
                        div()
                            .map(|text| if wide { text.tw_text_sm() } else { text.tw_text_xs() })
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(motion::mix_css(theme.text_primary, gpui::white(), hover))
                            .child(item.question.clone()),
                    )
                    .children(item.badge.clone().map(|badge| {
                        // An `inline-block` on a line of the `<div>` (16px, line-height 24px): with its `mt-1`,
                        // its top is 7px down the line.
                        div().h(px(24.)).flex().items_start().child(
                            div()
                                .mt(px(7.))
                                .px_1p5()
                                .py_0p5()
                                .rounded(theme.rounded())
                                .border_1()
                                .border_color(theme.border)
                                .bg(theme.surface_raised)
                                .font_family(theme.font_mono.clone())
                                .text_size(px(9.))
                                .line_height(relative(1.))
                                .text_color(theme.text_secondary)
                                .child(badge),
                        )
                    }));
                let indicator = self.indicator(&item.id, open, hover, window, cx);
                let toggle_id = item.id.clone();
                let hover_id = item.id.clone();
                let handle = self.focus_handle(format!("question-{}", item.id), cx);
                let ring = is_focus_visible(&handle, window, cx);
                let header = div()
                    .id(key("faq-header", &item.id))
                    .track_focus(&handle)
                    .relative()
                    .flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .map(|header| if wide { header.p_5() } else { header.p_4() })
                    .cursor_pointer()
                    .when(!separated, |header| {
                        header
                            .text_color(theme.text_primary)
                            .bg(theme.surface_raised.opacity(hover))
                            // GPUI's `overflow_hidden` cuts square: the first and the last header keep the
                            // box's corners themselves.
                            .when(index == 0, |header| header.rounded_t(theme.rounded_xl() - px(1.)))
                            .when(index + 1 == count && shown <= 0., |header| {
                                header.rounded_b(theme.rounded_xl() - px(1.))
                            })
                    })
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered {
                            this.hovered = Some(hover_id.clone());
                        } else if this.hovered.as_ref() == Some(&hover_id) {
                            this.hovered = None;
                        }
                        cx.notify();
                    }))
                    .on_click(cx.listener({
                        let handle = handle.clone();
                        move |this, event: &ClickEvent, window, cx| {
                            if !accepts_click(&handle, event, cx) {
                                return;
                            }
                            this.toggle(&toggle_id, window, cx);
                        }
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .pr_4()
                            .children(item.icon.map(|icon| {
                                Icon::new(icon).size(px(16.)).color(motion::mix_css(
                                    theme.text_subtle,
                                    theme.text_primary,
                                    hover,
                                ))
                            }))
                            .child(question),
                    )
                    .child(div().flex_none().child(indicator))
                    // `.focus-ring:focus-visible`: the card's `overflow-hidden` cuts it where it leaves the card.
                    .when(ring, |header| header.child(focus_ring(px(0.), theme.accent_ring)));

                let content = (open || shown > 0.001).then(|| {
                    let answer = match &item.answer {
                        Answer::Text(text) => text.clone().into_any_element(),
                        Answer::Element(build) => build(window, cx),
                    };
                    let body = div()
                        .map(|body| if wide { body.px_5().pb_5() } else { body.px_4().pb_4() })
                        .map(|body| {
                            if separated {
                                body.border_t_1().border_color(theme.border).pt_3()
                            } else {
                                body.pt_1()
                            }
                        })
                        .map(|body| if wide { body.tw_text_sm() } else { body.tw_text_xs() })
                        .line_height(relative(1.625))
                        .text_color(theme.text_secondary)
                        .child(answer);
                    auto_height(window, cx, key("faq-height", &item.id), shown, body).opacity(shown.clamp(0., 1.))
                });

                if separated {
                    // `transition-all duration-200` between the closed and the open card.
                    let lit = motion::animate(
                        window,
                        cx,
                        key("faq-card", &item.id),
                        if open { 1. } else { 0. },
                        Tween::tailwind(0.2),
                    );
                    let border = motion::mix_css(
                        motion::mix_css(theme.border, theme.border_hover, if hovered { 1. } else { 0. }),
                        theme.border_hover,
                        lit,
                    );
                    div()
                        .rounded(theme.rounded_xl())
                        .border_1()
                        .border_color(border)
                        .bg(motion::mix_css(theme.surface, theme.surface_raised, lit))
                        .when(lit > 0., |card| {
                            card.shadow(vec![shadow(0., 4., 20., 0., gpui::black().opacity(0.4 * lit))])
                        })
                        .overflow_hidden()
                        .child(header)
                        .children(content)
                        .into_any_element()
                } else {
                    div()
                        .when(index > 0, |row| row.border_t_1().border_color(rgb(0x1f1f1f)))
                        .child(header)
                        .children(content)
                        .into_any_element()
                }
            })
            .collect();

        if separated {
            root.child(div().flex().flex_col().gap_2p5().children(rows))
        } else {
            root.child(
                div()
                    .flex()
                    .flex_col()
                    .rounded(theme.rounded_xl())
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.surface)
                    .overflow_hidden()
                    .children(rows),
            )
        }
    }
}
