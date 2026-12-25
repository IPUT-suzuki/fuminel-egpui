//! EasyUI's Smart Comparison (<https://easyui.site/components/smart-comparison>): plan cards over a matrix of features
//! by category, with a search field, a "Differences only" filter, categories that fold with `springGentle`, and a
//! plan switcher on narrow windows.
//!
//! It is a view, as its search field is a [`TextInput`]:
//!
//! ```no_run
//! use egpui::smart_comparison::{ComparisonCategory, ComparisonFeature, ComparisonPlan, SmartComparison};
//! use gpui::{Context, Entity, Window, prelude::*};
//!
//! struct Pricing {
//!     comparison: Entity<SmartComparison>,
//! }
//!
//! impl Pricing {
//!     fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
//!         let comparison = cx.new(|cx| {
//!             SmartComparison::new(window, cx)
//!                 .plans([
//!                     ComparisonPlan::new("free", "Free", "For trying it out", "$0"),
//!                     ComparisonPlan::new("pro", "Pro", "For teams", "$29").featured(true),
//!                 ])
//!                 .categories([ComparisonCategory::new(
//!                     "core",
//!                     "Core",
//!                     [ComparisonFeature::new("sso", "SSO").value("free", false).value("pro", true)],
//!                 )])
//!         });
//!         Self { comparison }
//!     }
//! }
//! # impl Render for Pricing {
//! #     fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { self.comparison.clone() }
//! # }
//! ```
//!
//! # EasyUI との違い
//!
//! - A value given as an element ([`ComparisonFeature::value_with`]) always counts as a difference for "Differences
//!   only": EasyUI compares `JSON.stringify` of the values, which a GPUI element has none of.
//! - The highlight under the selected plan of the narrow switcher (`layoutId`) is not drawn: its `-z-10` puts it under
//!   the switcher's ground, and easyui.site does not show it either. Only the buttons' text color moves.
//! - A feature's description shows above its Info button inside the category, which clips it as EasyUI's
//!   `overflow-hidden` does; `backdrop-blur-md` is left out (the tooltip's ground is opaque).
//! - The selected card is laid out as a block, the others as `flex justify-between`, as Tailwind's class merge makes
//!   them in EasyUI.
//! - `uppercase` is the text in capitals; `tracking-*` (letter spacing) is a [`TrackedText`](crate::text::TrackedText):
//!   GPUI's text has none.
//! - The `role` and `aria-*` attributes and `className` are left out.
//! - A plan's price and its period sit on one baseline (`items-baseline`) by the top margins
//!   `text::baseline_margins` gives: GPUI's text gives taffy no baseline, and `items_baseline()` lines the bottoms up.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Context, ElementId, Entity, FocusHandle, FontWeight, Hsla, IntoElement, KeyDownEvent,
    ParentElement, Render, SharedString, Styled, Subscription, Window, div, linear_color_stop, linear_gradient,
    prelude::*, px, relative, rgb,
};

use crate::focus::{accepts_click, focus_visible, is_focus_visible, outline_with_border};
use crate::icon::{Icon, IconName};
use crate::layout::auto_height;
use crate::motion::{self, Easing, Spring, Tween};
use crate::tailwind::TailwindShadow;
use crate::tailwind::{BREAKPOINT_SM, TailwindText};
use crate::tailwind::{EMERALD_400, EMERALD_500};
use crate::text::{self, TrackedText};
use crate::text_input::{InputFrame, TextInput, TextInputEvent};
use crate::theme::ActiveTheme;
use crate::truncate::TruncatedText;

type Handler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;
type ElementBuilder = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement + 'static>;

/// A plan (EasyUI's `ComparisonPlan`).
#[derive(Clone)]
pub struct ComparisonPlan {
    id: SharedString,
    name: SharedString,
    tagline: SharedString,
    price: SharedString,
    billing_period: Option<SharedString>,
    badge: Option<SharedString>,
    featured: bool,
    cta_text: Option<SharedString>,
    on_cta_click: Option<Handler>,
}

impl ComparisonPlan {
    /// The plan `name` at `price`, described by `tagline`.
    pub fn new(
        id: impl Into<SharedString>,
        name: impl Into<SharedString>,
        tagline: impl Into<SharedString>,
        price: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            tagline: tagline.into(),
            price: price.into(),
            billing_period: None,
            badge: None,
            featured: false,
            cta_text: None,
            on_cta_click: None,
        }
    }

    /// What the price is per (`mo`), after a slash.
    pub fn billing_period(mut self, period: impl Into<SharedString>) -> Self {
        self.billing_period = Some(period.into());
        self
    }

    /// A label on the card's top edge.
    pub fn badge(mut self, badge: impl Into<SharedString>) -> Self {
        self.badge = Some(badge.into());
        self
    }

    /// Whether the card stands out (and is selected at first, when no plan is given).
    pub fn featured(mut self, featured: bool) -> Self {
        self.featured = featured;
        self
    }

    /// The button's text (`Get Started`).
    pub fn cta_text(mut self, text: impl Into<SharedString>) -> Self {
        self.cta_text = Some(text.into());
        self
    }

    /// Runs `handler` when the button is pressed.
    pub fn on_cta_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_cta_click = Some(Rc::new(handler));
        self
    }
}

/// A plan's value of a feature.
#[derive(Clone)]
pub enum ComparisonValue {
    /// A check (`true`) or a dash (`false`).
    Bool(bool),
    /// A text.
    Text(SharedString),
    /// An element, built each frame.
    Element(ElementBuilder),
}

impl ComparisonValue {
    /// Whether two values are the same, as EasyUI's `JSON.stringify` compares them: an element is never the same.
    fn same(this: Option<&Self>, other: Option<&Self>) -> bool {
        match (this, other) {
            (None, None) => true,
            (Some(Self::Bool(a)), Some(Self::Bool(b))) => a == b,
            (Some(Self::Text(a)), Some(Self::Text(b))) => a == b,
            _ => false,
        }
    }
}

impl From<bool> for ComparisonValue {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<&'static str> for ComparisonValue {
    fn from(value: &'static str) -> Self {
        Self::Text(value.into())
    }
}

impl From<String> for ComparisonValue {
    fn from(value: String) -> Self {
        Self::Text(value.into())
    }
}

impl From<SharedString> for ComparisonValue {
    fn from(value: SharedString) -> Self {
        Self::Text(value)
    }
}

/// A row of the matrix (EasyUI's `ComparisonFeature`).
#[derive(Clone)]
pub struct ComparisonFeature {
    id: SharedString,
    name: SharedString,
    description: Option<SharedString>,
    values: HashMap<SharedString, ComparisonValue>,
}

impl ComparisonFeature {
    /// The feature `name`, with no values yet.
    pub fn new(id: impl Into<SharedString>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            description: None,
            values: HashMap::new(),
        }
    }

    /// What the Info button next to the name shows.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// The plan `plan_id`'s value: a `bool` or a text.
    pub fn value(mut self, plan_id: impl Into<SharedString>, value: impl Into<ComparisonValue>) -> Self {
        self.values.insert(plan_id.into(), value.into());
        self
    }

    /// The plan `plan_id`'s value, as an element that `build` makes each frame.
    pub fn value_with(
        mut self,
        plan_id: impl Into<SharedString>,
        build: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        self.values
            .insert(plan_id.into(), ComparisonValue::Element(Rc::new(build)));
        self
    }

    /// Whether the plans' values are not all the same (`isFeatureDifferentiated`).
    fn differs(&self, plans: &[ComparisonPlan]) -> bool {
        let Some((first, rest)) = plans.split_first() else {
            return true;
        };
        if rest.is_empty() {
            return true;
        }
        let first = self.values.get(&first.id);
        rest.iter()
            .any(|plan| !ComparisonValue::same(first, self.values.get(&plan.id)))
    }

    /// Whether the search finds it: `query` (in lower case) in the name or the description.
    fn matches(&self, query: &str) -> bool {
        self.name.to_lowercase().contains(query)
            || self
                .description
                .as_ref()
                .is_some_and(|description| description.to_lowercase().contains(query))
    }
}

/// A group of rows that folds (EasyUI's `ComparisonCategory`).
#[derive(Clone)]
pub struct ComparisonCategory {
    id: SharedString,
    title: SharedString,
    features: Vec<ComparisonFeature>,
}

impl ComparisonCategory {
    /// The rows `features` under `title`.
    pub fn new(
        id: impl Into<SharedString>,
        title: impl Into<SharedString>,
        features: impl IntoIterator<Item = ComparisonFeature>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            features: features.into_iter().collect(),
        }
    }
}

/// The comparison. See the [module](self).
pub struct SmartComparison {
    plans: Vec<ComparisonPlan>,
    categories: Vec<ComparisonCategory>,
    default_plan_id: Option<SharedString>,
    selected_plan_id: Option<SharedString>,
    enable_search: bool,
    enable_diff_filter: bool,
    search: Entity<TextInput>,
    diff_only: bool,
    collapsed: HashSet<SharedString>,
    active_tooltip: Option<SharedString>,
    /// What the pointer is over, for the `transition-*` of each part: `card-…`, `row-…` and so on.
    hovered: HashSet<String>,
    focus: HashMap<String, FocusHandle>,
    _subscriptions: Vec<Subscription>,
}

impl SmartComparison {
    /// A comparison with no plans: the search field and the filter on.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextInput::new(window, cx).placeholder("Filter capabilities..."));
        let subscriptions = vec![cx.subscribe_in(&search, window, |_, _, event, _, cx| {
            if matches!(
                event,
                TextInputEvent::Change | TextInputEvent::Focus | TextInputEvent::Blur
            ) {
                cx.notify();
            }
        })];
        Self {
            plans: Vec::new(),
            categories: Vec::new(),
            default_plan_id: None,
            selected_plan_id: None,
            enable_search: true,
            enable_diff_filter: true,
            search,
            diff_only: false,
            collapsed: HashSet::new(),
            active_tooltip: None,
            hovered: HashSet::new(),
            focus: HashMap::new(),
            _subscriptions: subscriptions,
        }
    }

    /// The plans, a column each.
    pub fn plans(mut self, plans: impl IntoIterator<Item = ComparisonPlan>) -> Self {
        self.plans = plans.into_iter().collect();
        self
    }

    /// The rows, by category.
    pub fn categories(mut self, categories: impl IntoIterator<Item = ComparisonCategory>) -> Self {
        self.categories = categories.into_iter().collect();
        self
    }

    /// The plan selected at first (the featured plan's otherwise, or the first).
    pub fn default_plan_id(mut self, id: impl Into<SharedString>) -> Self {
        self.default_plan_id = Some(id.into());
        self
    }

    /// Whether a search field filters the rows (`true`).
    pub fn enable_search(mut self, enable: bool) -> Self {
        self.enable_search = enable;
        self
    }

    /// Whether the "Differences only" button shows (`true`).
    pub fn enable_diff_filter(mut self, enable: bool) -> Self {
        self.enable_diff_filter = enable;
        self
    }

    /// The selected plan: the only one shown on a narrow window.
    pub fn selected_plan_id(&self) -> SharedString {
        self.selected_plan_id
            .clone()
            .or_else(|| self.default_plan_id.clone())
            .or_else(|| self.plans.iter().find(|plan| plan.featured).map(|plan| plan.id.clone()))
            .or_else(|| self.plans.first().map(|plan| plan.id.clone()))
            .unwrap_or_default()
    }

    /// The categories with the rows the search and the filter find, the empty ones left out.
    fn filtered(&self, cx: &App) -> Vec<ComparisonCategory> {
        let query = self.search.read(cx).value();
        let blank = query.trim().is_empty();
        let query = query.to_lowercase();
        self.categories
            .iter()
            .map(|category| ComparisonCategory {
                features: category
                    .features
                    .iter()
                    .filter(|feature| blank || feature.matches(&query))
                    .filter(|feature| !self.diff_only || feature.differs(&self.plans))
                    .cloned()
                    .collect(),
                ..category.clone()
            })
            .filter(|category| !category.features.is_empty())
            .collect()
    }

    fn select(&mut self, id: SharedString, cx: &mut Context<Self>) {
        self.selected_plan_id = Some(id);
        cx.notify();
    }

    /// The tab stop `key`, made the first time it is drawn.
    fn focus_handle(&mut self, key: String, cx: &mut Context<Self>) -> FocusHandle {
        self.focus
            .entry(key)
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }

    /// How far (0 to 1) the hover of `key` is, with `transition-*`'s 150ms.
    fn hover(&self, key: String, window: &mut Window, cx: &mut Context<Self>) -> f32 {
        let on = self.hovered.contains(&key);
        let entity = cx.entity_id().as_u64() as usize;
        motion::animate(
            window,
            cx,
            ElementId::NamedChild(Arc::new(ElementId::from(("smart-comparison", entity))), key.into()),
            if on { 1. } else { 0. },
            Tween::TAILWIND,
        )
    }

    /// Keeps whether the pointer is over `key`.
    fn track_hover(key: String, cx: &mut Context<Self>) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        cx.listener(move |this, hovered: &bool, _, cx| {
            if *hovered {
                this.hovered.insert(key.clone());
            } else {
                this.hovered.remove(&key);
            }
            cx.notify();
        })
    }

    /// The search field and the filter, then the plan switcher on a narrow window.
    fn controls(&mut self, wide: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let search = self.enable_search.then(|| {
            self.search
                .update(cx, |search, _| search.set_placeholder_color(hex(0x6b6b6b)));
            let focused = self.search.read(cx).is_focused(window);
            div()
                .relative()
                .map(|wrap| if wide { wrap.w_64() } else { wrap.flex_1() })
                .flex()
                .items_center()
                .pl_9()
                .pr_3()
                .py_1p5()
                .rounded(theme.rounded_lg())
                .bg(theme.surface_raised)
                .border_1()
                .border_color(theme.border)
                .tw_text_xs()
                .text_color(theme.text_primary)
                .input_frame(&self.search, cx)
                .child(
                    div()
                        .absolute()
                        .left_3()
                        .top_0()
                        .bottom_0()
                        .flex()
                        .items_center()
                        .child(Icon::new(IconName::Search).size(px(14.)).color(theme.text_subtle)),
                )
                .child(div().w_full().child(self.search.clone()))
                // `focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-white`.
                .when(focused, |field| {
                    field.child(outline_with_border(theme.rounded_lg(), 1., 1., 0., gpui::white()))
                })
        });

        let filter = self.enable_diff_filter.then(|| {
            let handle = self.focus_handle("diff".into(), cx);
            let hover = self.hover("diff".into(), window, cx);
            let on = self.diff_only;
            let (ground, text, border) = if on {
                (hex(0xfafafa), hex(0x050505), hex(0xfafafa))
            } else {
                (
                    theme.surface_raised,
                    motion::mix_css(theme.text_secondary, theme.text_primary, hover),
                    motion::mix_css(theme.border, theme.border_hover, hover),
                )
            };
            let toggle = |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                this.diff_only = !this.diff_only;
                cx.notify();
            };
            div()
                .id("smart-comparison-diff")
                .track_focus(&handle)
                .relative()
                .flex_none()
                .flex()
                .items_center()
                .gap_1p5()
                .px_3()
                .py_1p5()
                .rounded(theme.rounded_lg())
                .border_1()
                .border_color(border)
                .bg(ground)
                .tw_text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(text)
                .cursor_pointer()
                .on_hover(Self::track_hover("diff".into(), cx))
                .on_click(cx.listener({
                    let handle = handle.clone();
                    move |this, event: &gpui::ClickEvent, window, cx| {
                        if accepts_click(&handle, event, cx) {
                            toggle(this, window, cx);
                        }
                    }
                }))
                .child(Icon::new(IconName::Funnel).size(px(12.)).color(text))
                .child("Differences only")
                // The page's `:focus-visible` outline: the button has no focus classes.
                .when(is_focus_visible(&handle, window, cx), |button| {
                    button.child(outline_with_border(
                        theme.rounded_lg(),
                        1.,
                        2.,
                        2.,
                        theme.indicator_active,
                    ))
                })
        });

        let switcher = (!wide).then(|| {
            let selected = self.selected_plan_id();
            let buttons: Vec<AnyElement> = self
                .plans
                .clone()
                .into_iter()
                .map(|plan| {
                    let key = format!("segment-{}", plan.id);
                    let handle = self.focus_handle(key.clone(), cx);
                    let hover = self.hover(key.clone(), window, cx);
                    let on = self.hover_target(&format!("segment-on-{}", plan.id), plan.id == selected, window, cx);
                    let rest = motion::mix_css(theme.text_subtle, theme.text_secondary, hover);
                    let id = plan.id.clone();
                    let ring = is_focus_visible(&handle, window, cx);
                    div()
                        .id(ElementId::Name(key.clone().into()))
                        .track_focus(&handle)
                        .relative()
                        .flex_1()
                        .flex()
                        .justify_center()
                        .py_1p5()
                        .px_2()
                        .rounded(theme.rounded_lg())
                        .tw_text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(motion::mix_css(rest, gpui::white(), on))
                        .cursor_pointer()
                        .on_hover(Self::track_hover(key, cx))
                        .on_click(cx.listener({
                            let handle = handle.clone();
                            move |this, event: &gpui::ClickEvent, _, cx| {
                                if accepts_click(&handle, event, cx) {
                                    this.select(id.clone(), cx);
                                }
                            }
                        }))
                        .child(plan.name.clone())
                        .when(ring, |button| {
                            button.child(focus_visible(theme.rounded_lg(), theme.indicator_active))
                        })
                        .into_any_element()
                })
                .collect();
            div()
                .flex()
                .items_center()
                .p_1()
                .bg(theme.surface_raised)
                .rounded(theme.rounded_xl())
                .border_1()
                .border_color(theme.border)
                .children(buttons)
        });

        div()
            .flex()
            .map(|bar| {
                if wide {
                    bar.flex_row().items_center()
                } else {
                    bar.flex_col()
                }
            })
            .justify_between()
            .gap_3()
            .pb_4()
            .mb_4()
            .border_b_1()
            .border_color(theme.border)
            .child(div().flex().items_center().gap_3().children(search).children(filter))
            .children(switcher)
            .into_any_element()
    }

    /// `transition-colors` toward `on` under `key`.
    fn hover_target(&self, key: &str, on: bool, window: &mut Window, cx: &mut Context<Self>) -> f32 {
        let entity = cx.entity_id().as_u64() as usize;
        motion::animate(
            window,
            cx,
            ElementId::NamedChild(
                Arc::new(ElementId::from(("smart-comparison", entity))),
                key.to_owned().into(),
            ),
            if on { 1. } else { 0. },
            Tween::TAILWIND,
        )
    }

    /// A plan's card: its name, tagline, price and button.
    fn card(&mut self, plan: &ComparisonPlan, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let selected = self.selected_plan_id() == plan.id;
        let card_key = format!("card-{}", plan.id);
        let handle = self.focus_handle(card_key.clone(), cx);
        let hover = self.hover(card_key.clone(), window, cx);
        let cta_key = format!("cta-{}", plan.id);
        let cta_handle = self.focus_handle(cta_key.clone(), cx);
        let cta_hover = self.hover(cta_key.clone(), window, cx);

        let badge = plan.badge.clone().map(|badge| {
            div()
                .absolute()
                .top(px(-10.))
                .right_3()
                .px_2()
                .py_0p5()
                .rounded_full()
                .bg(hex(0xfafafa))
                .text_color(hex(0x050505))
                .font_family(theme.font_mono.clone())
                .text_size(px(10.))
                .font_weight(FontWeight::SEMIBOLD)
                .tw_shadow_sm()
                .child(TrackedText::new(badge.to_uppercase(), 0.05))
        });

        let top = div()
            .child(
                div().flex().items_center().justify_between().gap_2().mb_1().child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .tw_text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_primary)
                        .child(plan.name.clone())
                        .when(plan.featured, |name| {
                            name.child(Icon::new(IconName::Sparkles).size(px(14.)).color(gpui::white()))
                        }),
                ),
            )
            .child(
                div()
                    .mb_3()
                    .text_size(px(11.))
                    .line_height(relative(1.375))
                    .text_color(theme.text_secondary)
                    .child(plan.tagline.clone()),
            );

        let (cta_ground, cta_text) = if plan.featured {
            (motion::mix_css(hex(0xfafafa), gpui::white(), cta_hover), hex(0x050505))
        } else {
            (
                motion::mix_css(theme.surface_raised, theme.surface, cta_hover),
                motion::mix_css(theme.text_secondary, theme.text_primary, cta_hover),
            )
        };
        let on_cta = plan.on_cta_click.clone();
        let cta_click = cta_handle.clone();
        let cta_ring = is_focus_visible(&cta_handle, window, cx);
        let cta = div()
            .id(ElementId::Name(cta_key.clone().into()))
            .track_focus(&cta_handle)
            .relative()
            .w_full()
            .flex()
            .justify_center()
            .py_2()
            .px_3()
            .rounded(theme.rounded_lg())
            .tw_text_xs()
            .font_weight(if plan.featured {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .bg(cta_ground)
            .text_color(cta_text)
            .when(!plan.featured, |cta| cta.border_1().border_color(theme.border))
            .cursor_pointer()
            .on_hover(Self::track_hover(cta_key, cx))
            .on_click(move |event, window, cx| {
                // `e.stopPropagation()`: the card does not take the press.
                cx.stop_propagation();
                if !accepts_click(&cta_click, event, cx) {
                    return;
                }
                if let Some(handler) = &on_cta {
                    handler(window, cx);
                }
            })
            .child(plan.cta_text.clone().unwrap_or_else(|| "Get Started".into()))
            // `focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-white`.
            .when(cta_ring, |cta| {
                cta.child(outline_with_border(
                    theme.rounded_lg(),
                    if plan.featured { 0. } else { 1. },
                    1.,
                    0.,
                    gpui::white(),
                ))
            });

        // `items-baseline` (GPUI aligns the bottoms): the 20px price on its 28px line and the 10px period on its 15px
        // line, both in JetBrains Mono.
        let [price_top, period_top] =
            text::baseline_margins([text::mono_baseline(20., 28.), text::mono_baseline(10., 15.)]);
        let bottom = div()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_1()
                    .mb_3()
                    .child(
                        div()
                            .mt(price_top)
                            .tw_text_xl()
                            .line_height(relative(1.4))
                            .font_weight(FontWeight::BOLD)
                            .font_family(theme.font_mono.clone())
                            .text_color(theme.text_primary)
                            .child(TrackedText::new(plan.price.clone(), -0.025)),
                    )
                    .children(plan.billing_period.clone().map(|period| {
                        div()
                            .mt(period_top)
                            .text_size(px(10.))
                            .line_height(px(15.))
                            .font_family(theme.font_mono.clone())
                            .text_color(theme.text_subtle)
                            .child(format!("/{period}"))
                    })),
            )
            .child(cta);

        let id = plan.id.clone();
        let press_id = plan.id.clone();
        let card_handle = handle.clone();
        let ring = is_focus_visible(&handle, window, cx);
        div()
            .id(ElementId::Name(card_key.clone().into()))
            .track_focus(&handle)
            .relative()
            .p_4()
            .rounded(theme.rounded_xl())
            .border_1()
            .flex()
            .flex_col()
            .when(!selected, |card| card.justify_between())
            .cursor_pointer()
            .map(|card| {
                if plan.featured {
                    card.bg(linear_gradient(
                        180.,
                        linear_color_stop(hex(0x141414), 0.),
                        linear_color_stop(hex(0x0e0e0e), 1.),
                    ))
                    .border_color(gpui::white().opacity(0.3))
                    .tw_shadow_md()
                } else {
                    card.bg(theme.surface)
                        .border_color(motion::mix_css(theme.border, theme.border_hover, hover))
                }
            })
            .on_hover(Self::track_hover(card_key, cx))
            // A `div role="button"` takes no click from a key: its `onKeyDown` selects on the press.
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                if !event.is_keyboard() {
                    this.select(id.clone(), cx)
                }
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                // `event.target !== event.currentTarget`: a key on the card's button is the button's.
                let keystroke = &event.keystroke;
                if card_handle.is_focused(window)
                    && !keystroke.modifiers.modified()
                    && matches!(keystroke.key.as_str(), "space" | "enter")
                {
                    this.select(press_id.clone(), cx);
                    cx.stop_propagation();
                }
            }))
            .children(badge)
            .child(top)
            .child(bottom)
            // `focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--indicator-active)]`.
            .when(ring, |card| {
                card.child(outline_with_border(
                    theme.rounded_xl(),
                    1.,
                    2.,
                    0.,
                    theme.indicator_active,
                ))
            })
            .into_any_element()
    }

    /// A category: its header, and its rows unfolding with `springGentle`.
    fn category(
        &mut self,
        category: &ComparisonCategory,
        wide: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let entity = cx.entity_id().as_u64() as usize;
        let collapsed = self.collapsed.contains(&category.id);
        let key = |name: &str| {
            ElementId::NamedChild(
                Arc::new(ElementId::from(("smart-comparison", entity))),
                format!("{name}-{}", category.id).into(),
            )
        };
        let header_key = format!("category-{}", category.id);
        let handle = self.focus_handle(header_key.clone(), cx);
        let hover = self.hover(header_key.clone(), window, cx);
        let hovered = self.hovered.contains(&header_key);
        let turn = motion::animate(
            window,
            cx,
            key("chevron"),
            if collapsed { -std::f32::consts::FRAC_PI_2 } else { 0. },
            Tween::new(0.15, Easing::EASE_IN_OUT),
        );
        // `AnimatePresence initial={false}`: a category shows open at first.
        let shown = motion::animate(
            window,
            cx,
            key("shown"),
            if collapsed { 0. } else { 1. },
            Spring::GENTLE,
        );

        let toggle = {
            let id = category.id.clone();
            move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                if !this.collapsed.remove(&id) {
                    this.collapsed.insert(id.clone());
                }
                cx.notify();
            }
        };
        let header = div()
            .id(ElementId::Name(header_key.clone().into()))
            .track_focus(&handle)
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .py_2()
            .cursor_pointer()
            .on_hover(Self::track_hover(header_key, cx))
            // `focus-visible:outline-none`: no ring.
            .on_click(cx.listener({
                let handle = handle.clone();
                move |this, event: &gpui::ClickEvent, window, cx| {
                    if accepts_click(&handle, event, cx) {
                        toggle(this, window, cx);
                    }
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .tw_text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(motion::mix_css(theme.text_primary, gpui::white(), hover))
                    .child(div().size_1p5().rounded_full().bg(gpui::white().opacity(0.7)))
                    .child(TrackedText::new(category.title.to_uppercase(), 0.05)),
            )
            .child(
                Icon::new(IconName::ChevronDown)
                    .size(px(16.))
                    .color(if hovered { gpui::white() } else { theme.text_subtle })
                    .rotate(gpui::radians(turn)),
            );

        let rows = (!collapsed || shown > 0.001).then(|| {
            let features: Vec<AnyElement> = category
                .features
                .iter()
                .map(|feature| self.row(feature, wide, window, cx))
                .collect();
            auto_height(
                window,
                cx,
                key("height"),
                shown,
                div().flex().flex_col().gap_1().pt_1().children(features),
            )
            .opacity(shown.clamp(0., 1.))
        });

        div().py_3().child(header).children(rows).into_any_element()
    }

    /// A feature's row: its name and Info button, then each plan's value.
    fn row(
        &mut self,
        feature: &ComparisonFeature,
        wide: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let row_key = format!("row-{}", feature.id);
        let hover = self.hover(row_key.clone(), window, cx);
        let selected = self.selected_plan_id();

        let info = feature.description.clone().map(|description| {
            let info_key = format!("info-{}", feature.id);
            let handle = self.focus_handle(info_key.clone(), cx);
            let hovered = self.hovered.contains(&info_key);
            let open = self.active_tooltip.as_ref() == Some(&feature.id);
            let enter_id = feature.id.clone();
            let toggle = {
                let id = feature.id.clone();
                move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                    this.active_tooltip = if this.active_tooltip.as_ref() == Some(&id) {
                        None
                    } else {
                        Some(id.clone())
                    };
                    cx.notify();
                }
            };
            let tooltip = open.then(|| {
                div().absolute().left_0().bottom(relative(1.)).pb_1().child(
                    div()
                        .w_48()
                        .p_2()
                        .rounded(theme.rounded_lg())
                        .bg(theme.surface_raised)
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(10.))
                        .text_color(theme.text_secondary)
                        .tw_shadow_md()
                        .child(description),
                )
            });
            div()
                .relative()
                .flex_none()
                .child(
                    div()
                        .id(ElementId::Name(info_key.clone().into()))
                        .track_focus(&handle)
                        .relative()
                        .cursor_pointer()
                        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                            // `onMouseEnter` shows the description and `onMouseLeave` hides it.
                            let key = format!("info-{enter_id}");
                            if *hovered {
                                this.hovered.insert(key);
                                this.active_tooltip = Some(enter_id.clone());
                            } else {
                                this.hovered.remove(&key);
                                this.active_tooltip = None;
                            }
                            cx.notify();
                        }))
                        .on_click(cx.listener({
                            let handle = handle.clone();
                            move |this, event: &gpui::ClickEvent, window, cx| {
                                if accepts_click(&handle, event, cx) {
                                    toggle(this, window, cx);
                                }
                            }
                        }))
                        .child(Icon::new(IconName::Info).size(px(12.)).color(if hovered {
                            theme.text_primary
                        } else {
                            theme.text_subtle
                        }))
                        .when(is_focus_visible(&handle, window, cx), |button| {
                            button.child(focus_visible(px(0.), theme.indicator_active))
                        }),
                )
                .children(tooltip)
        });

        let name = div()
            .flex()
            .items_center()
            .gap_1p5()
            .min_w_0()
            .pr_2()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .tw_text_xs()
                    .text_color(theme.text_primary)
                    .child(TruncatedText::new(feature.name.clone())),
            )
            .children(info);

        let cells: Vec<AnyElement> = self
            .plans
            .iter()
            .filter(|plan| wide || plan.id == selected)
            .map(|plan| {
                let active = plan.id == selected;
                let value = feature.values.get(&plan.id).map(|value| value_cell(value, window, cx));
                div()
                    .flex()
                    .items_center()
                    .map(|cell| {
                        if wide {
                            cell.justify_center()
                        } else {
                            cell.justify_between()
                        }
                    })
                    // `py-1` stays on the selected plan's cell at every width, as Tailwind's class merge leaves it.
                    .when(active, |cell| cell.py_1())
                    .when(!wide, |cell| {
                        cell.child(
                            div()
                                .text_size(px(11.))
                                .font_family(theme.font_mono.clone())
                                .text_color(theme.text_subtle)
                                .child(format!("{}:", plan.name)),
                        )
                    })
                    .child(div().children(value))
                    .into_any_element()
            })
            .collect();

        div()
            .id(ElementId::Name(row_key.clone().into()))
            .grid()
            .grid_cols(if wide { 4 } else { 1 })
            .gap_4()
            .py_2p5()
            .px_2()
            .rounded(theme.rounded_lg())
            .bg(theme.surface_raised.opacity(hover))
            .items_center()
            .tw_text_xs()
            .on_hover(Self::track_hover(row_key, cx))
            .child(name)
            .children(cells)
            .into_any_element()
    }
}

/// A plan's value: a check or a dash in a circle, a text in mono, or the element.
fn value_cell(value: &ComparisonValue, window: &mut Window, cx: &mut App) -> AnyElement {
    let theme = cx.theme().clone();
    match value {
        ComparisonValue::Bool(true) => div()
            .size_5()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(Hsla::from(rgb(EMERALD_500)).opacity(0.1))
            .border_1()
            .border_color(Hsla::from(rgb(EMERALD_500)).opacity(0.2))
            .child(Icon::new(IconName::Check).size(px(12.)).color(rgb(EMERALD_400)))
            .into_any_element(),
        ComparisonValue::Bool(false) => div()
            .size_5()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(theme.surface_raised)
            .child(Icon::new(IconName::Minus).size(px(12.)).color(theme.text_subtle))
            .into_any_element(),
        ComparisonValue::Text(text) => div()
            .tw_text_xs()
            .font_family(theme.font_mono.clone())
            .text_color(theme.text_primary)
            .child(text.clone())
            .into_any_element(),
        ComparisonValue::Element(build) => build(window, cx),
    }
}

fn hex(color: u32) -> Hsla {
    rgb(color).into()
}

impl Render for SmartComparison {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let wide = window.viewport_size().width >= BREAKPOINT_SM;
        let controls = self.controls(wide, window, cx);

        let selected = self.selected_plan_id();
        let plans = self.plans.clone();
        let cards: Vec<AnyElement> = plans
            .iter()
            .filter(|plan| wide || plan.id == selected)
            .map(|plan| self.card(plan, window, cx))
            .collect();
        let total: usize = self.categories.iter().map(|category| category.features.len()).sum();
        let header = div()
            .grid()
            .grid_cols(if wide { 4 } else { 1 })
            .gap_4()
            .pb_6()
            .border_b_1()
            .border_color(theme.border)
            .when(wide, |header| {
                header.child(
                    div()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .child(
                            div()
                                .text_size(px(11.))
                                .font_family(theme.font_mono.clone())
                                .text_color(theme.text_subtle)
                                .child(TrackedText::new("FEATURE MATRIX", 0.1)),
                        )
                        .child(
                            div()
                                .mt_0p5()
                                .tw_text_xs()
                                .text_color(theme.text_secondary)
                                .child(format!("{total} specifications")),
                        ),
                )
            })
            .children(cards);

        let categories = self.filtered(cx);
        let body = if categories.is_empty() {
            div()
                .py_12()
                .flex()
                .justify_center()
                .tw_text_xs()
                .text_color(theme.text_subtle)
                .child("No features match your current search or difference filters.")
                .into_any_element()
        } else {
            let groups: Vec<AnyElement> = categories
                .iter()
                .enumerate()
                .map(|(index, category)| {
                    let group = self.category(category, wide, window, cx);
                    div()
                        .when(index > 0, |group| group.border_t_1().border_color(hex(0x1f1f1f)))
                        .child(group)
                        .into_any_element()
                })
                .collect();
            div().flex().flex_col().children(groups).into_any_element()
        };

        div()
            .w_full()
            .rounded(theme.rounded_xl())
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface)
            .map(|root| if wide { root.p_5() } else { root.p_3p5() })
            .text_color(theme.text_primary)
            .line_height(relative(1.5))
            .overflow_hidden()
            .child(controls)
            .child(header)
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // "Differences only" hides a row whose values are all the same: a slip here hides rows without a sign.
    #[test]
    fn a_feature_differs_when_any_plan_has_another_value() {
        let plans = [
            ComparisonPlan::new("a", "A", "", "$0"),
            ComparisonPlan::new("b", "B", "", "$1"),
        ];
        let same = ComparisonFeature::new("same", "Same").value("a", true).value("b", true);
        let other = ComparisonFeature::new("other", "Other").value("a", "1").value("b", "2");
        let kinds = ComparisonFeature::new("kinds", "Kinds")
            .value("a", true)
            .value("b", "true");
        let missing = ComparisonFeature::new("missing", "Missing").value("a", false);
        let none = ComparisonFeature::new("none", "None");
        assert!(!same.differs(&plans));
        assert!(other.differs(&plans));
        assert!(kinds.differs(&plans));
        assert!(missing.differs(&plans));
        assert!(!none.differs(&plans));
        assert!(same.differs(&plans[..1]));
    }
}
