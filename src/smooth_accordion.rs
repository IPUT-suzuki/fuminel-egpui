//! EasyUI's Smooth Accordion (<https://easyui.site/components/smooth-accordion>): sections that open and close with
//! their content's height following `springGentle`, and a chevron that turns over.
//!
//! The accordion keeps which sections are open; [`SmoothAccordion::default_open`] says which are open at first.
//!
//! # EasyUI との違い
//!
//! - The content's height is measured while drawing: the first frame of a section open at first is drawn closed.
//! - No `aria-expanded`.
//!
//! [`SmoothAccordionItem`] is one section on its own, for a page that keeps whether it is open (Gasho's
//! `SmoothAccordionItem`, which EasyUI has no separate component for): its title is any element and stays on one line,
//! it can be [`bare`](SmoothAccordionItem::bare), and [`animated(false)`](SmoothAccordionItem::animated) opens it with no
//! motion.

use gpui::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, FontWeight, Hsla, InteractiveElement, IntoElement, Refineable,
    RenderOnce, SharedString, StyleRefinement, Styled, Window, div, prelude::*, px, relative, rgb,
};
use std::rc::Rc;
use std::sync::Arc;

use crate::focus::{is_focus_visible, keyed_focus};
use crate::icon::{Icon, IconName};
use crate::layout::auto_height;
use crate::motion::{self, Spring, Tween};
use crate::overlay::{Ring, child_id, focus_rings};
use crate::tailwind::BREAKPOINT_SM;
use crate::tailwind::TailwindText;
use crate::theme::{ActiveTheme, Theme};

/// A section of a [`SmoothAccordion`].
pub struct AccordionItem {
    id: SharedString,
    title: SharedString,
    subtitle: Option<SharedString>,
    content: AnyElement,
}

impl AccordionItem {
    /// A section titled `title`, showing `content` when open. `id` tells it apart from the other sections.
    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>, content: impl IntoElement) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            subtitle: None,
            content: content.into_any_element(),
        }
    }

    /// The smaller line under the title.
    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }
}

/// Sections that open and close. See the [module](self).
#[derive(IntoElement)]
pub struct SmoothAccordion {
    id: ElementId,
    items: Vec<AccordionItem>,
    allow_multiple: bool,
    default_open: Vec<SharedString>,
    style: StyleRefinement,
}

impl SmoothAccordion {
    /// An accordion with no sections yet, one open at a time, none open at first. `id` tells it apart from the other
    /// elements of its parent.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            items: Vec::new(),
            allow_multiple: false,
            default_open: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    /// The sections.
    pub fn items(mut self, items: impl IntoIterator<Item = AccordionItem>) -> Self {
        self.items = items.into_iter().collect();
        self
    }

    /// Whether several sections can be open at once (`false`: opening one closes the others).
    pub fn allow_multiple(mut self, allow: bool) -> Self {
        self.allow_multiple = allow;
        self
    }

    /// The ids of the sections open at first.
    pub fn default_open<S: Into<SharedString>>(mut self, ids: impl IntoIterator<Item = S>) -> Self {
        self.default_open = ids.into_iter().map(Into::into).collect();
        self
    }
}

impl Styled for SmoothAccordion {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Opens or closes `id` among `open`, as EasyUI's `toggle` does.
pub(crate) fn toggle(open: &mut Vec<SharedString>, id: &SharedString, allow_multiple: bool) {
    let was_open = open.contains(id);
    if allow_multiple {
        if was_open {
            open.retain(|other| other != id);
        } else {
            open.push(id.clone());
        }
    } else {
        open.clear();
        if !was_open {
            open.push(id.clone());
        }
    }
}

pub(crate) fn item_key(id: &ElementId, name: &'static str, item: &SharedString) -> ElementId {
    ElementId::NamedChild(Arc::new(child_id(id, name)), item.clone())
}

impl RenderOnce for SmoothAccordion {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = self.id.clone();
        let default_open = self.default_open.clone();
        let state = window.use_keyed_state(child_id(&id, "open"), cx, move |_, _| default_open);
        let open_ids = state.read(cx).clone();
        let wide = window.viewport_size().width >= BREAKPOINT_SM;
        let allow_multiple = self.allow_multiple;

        let sections: Vec<AnyElement> = self
            .items
            .into_iter()
            .enumerate()
            .map(|(index, item)| {
                let open = open_ids.contains(&item.id);
                let turn = motion::animate(
                    window,
                    cx,
                    item_key(&id, "chevron", &item.id),
                    if open { std::f32::consts::PI } else { 0. },
                    Spring::SNAPPY,
                );
                // `AnimatePresence initial={false}`: a section open at first does not unfold.
                let shown = motion::animate(
                    window,
                    cx,
                    item_key(&id, "content", &item.id),
                    if open { 1. } else { 0. },
                    Spring::GENTLE,
                );
                let content = (open || shown > 0.001).then(|| {
                    let body = div()
                        .px_4()
                        .pb_4()
                        .pt_1()
                        .map(|body| if wide { body.tw_text_sm() } else { body.tw_text_xs() })
                        .text_color(theme.text_secondary)
                        .line_height(relative(1.625))
                        .child(item.content);
                    auto_height(window, cx, item_key(&id, "height", &item.id), shown, body).opacity(shown.clamp(0., 1.))
                });
                let toggle_open = {
                    let state = state.clone();
                    let item_id = item.id.clone();
                    move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                        state.update(cx, |open, cx| {
                            toggle(open, &item_id, allow_multiple);
                            cx.notify();
                        });
                    }
                };
                let focus = keyed_focus(window, cx, item_key(&id, "trigger-focus", &item.id), true);
                let focus_visible = is_focus_visible(&focus, window, cx);
                div()
                    .when(index > 0, |section| section.border_t_1().border_color(rgb(0x1f1f1f)))
                    .child(
                        div()
                            .id(item_key(&id, "trigger", &item.id))
                            .track_focus(&focus)
                            .flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .p_4()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text_primary)
                            .hover(|style| style.bg(theme.surface_raised))
                            .cursor_pointer()
                            .on_click(toggle_open)
                            .child(
                                div()
                                    .child(div().tw_text_sm().child(item.title))
                                    .children(item.subtitle.map(|subtitle| {
                                        div()
                                            .mt_0p5()
                                            .tw_text_xs()
                                            .text_color(theme.text_subtle)
                                            .child(subtitle)
                                    })),
                            )
                            .child(
                                div().ml_2().flex_none().child(
                                    Icon::new(IconName::ChevronDown)
                                        .size(px(16.))
                                        .color(theme.text_subtle)
                                        .rotate(gpui::radians(turn)),
                                ),
                            )
                            // `focus-ring`
                            .children(focus_rings(focus_visible, px(0.), 0., &[Ring::focus_ring(&theme)])),
                    )
                    .children(content)
                    .into_any_element()
            })
            .collect();

        let mut root = div()
            .id(id)
            .flex()
            .flex_col()
            .rounded(theme.rounded_xl())
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface)
            .overflow_hidden();
        root.style().refine(&self.style);
        root.children(sections)
    }
}

/// The colors of a [`SmoothAccordionItem`], as [`SmoothAccordionItem::colors`] changes them. They start as the colors
/// the sections of a [`SmoothAccordion`] are drawn in.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct SmoothAccordionColors {
    /// The ground of the framed item.
    pub background: Hsla,
    /// The border of the framed item.
    pub border: Hsla,
    /// The ground of the title's button under the pointer, framed.
    pub hover: Hsla,
    /// The ground of the title's button under the pointer, [bare](SmoothAccordionItem::bare).
    pub bare_hover: Hsla,
    /// The title.
    pub title: Hsla,
    /// The chevron.
    pub chevron: Hsla,
    /// The chevron under the pointer (anywhere in the title's button).
    pub chevron_hover: Hsla,
    /// The text of the body.
    pub body: Hsla,
    /// The ring round the title's button while a key has the focus on it.
    pub focus_ring: Hsla,
}

impl SmoothAccordionColors {
    fn of(theme: &Theme) -> Self {
        Self {
            background: theme.surface,
            border: theme.border,
            hover: theme.surface_raised,
            bare_hover: theme.text_primary.opacity(0.04),
            title: theme.text_primary,
            chevron: theme.text_subtle,
            chevron_hover: theme.text_primary,
            body: theme.text_secondary,
            focus_ring: theme.accent_ring,
        }
    }
}

/// The sizes of a [`SmoothAccordionItem`], as [`SmoothAccordionItem::metrics`] changes them. They start as the sizes of
/// a section of a [`SmoothAccordion`] (`p-4`, a 16px chevron, `rounded-xl`).
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct SmoothAccordionMetrics {
    /// The corners of the framed item, in px. `None` is the theme's `rounded-xl`.
    pub radius: Option<f32>,
    /// The padding of the title's button and of the body, framed, in px.
    pub padding: f32,
    /// The space between the title and the chevron, in px.
    pub gap: f32,
    /// The side of the chevron, in px.
    pub chevron_size: f32,
    /// How far the title's button of a bare item reaches past what holds it, on each side, in px (`-mx-1.5`).
    pub bare_overhang: f32,
    /// The corners of the title's button of a bare item, in px. `None` is the theme's `rounded-lg`.
    pub bare_radius: Option<f32>,
    /// The line height of the body, as a multiple of its size (`leading-relaxed`).
    pub body_line_height: f32,
}

impl SmoothAccordionMetrics {
    fn of() -> Self {
        Self {
            radius: None,
            padding: 16.,
            gap: 8.,
            chevron_size: 16.,
            bare_overhang: 6.,
            bare_radius: None,
            body_line_height: 1.625,
        }
    }
}

/// The names a window test finds the parts of a [`SmoothAccordionItem`] by (GPUI's `debug_selector`), as
/// [`SmoothAccordionItem::selectors`] sets them. None has a name by default.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct SmoothAccordionSelectors {
    /// The item itself.
    pub root: Option<SharedString>,
    /// The title's button.
    pub button: Option<SharedString>,
}

fn selected<T: InteractiveElement>(element: T, name: &Option<SharedString>) -> T {
    match name {
        Some(name) => {
            let name = name.to_string();
            element.debug_selector(move || name.clone())
        }
        None => element,
    }
}

type Edit<T> = Box<dyn Fn(&mut T)>;
type ToggleHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// One section on its own, which its parent opens and closes (the `SmoothAccordionItem` of a page that keeps whether
/// it is open): the title is any element, on one line and cut with an ellipsis; the chevron turns over; the body opens
/// and closes by its height and opacity. See the [module](self).
///
/// ```no_run
/// use egpui::SmoothAccordionItem;
/// # fn view(open: bool) -> impl gpui::IntoElement {
/// SmoothAccordionItem::new("details", "Details", "What it says.")
///     .open(open)
///     .on_toggle(|_, _, _| { /* flip `open` */ })
/// # }
/// ```
#[derive(IntoElement)]
pub struct SmoothAccordionItem {
    id: ElementId,
    title: AnyElement,
    body: AnyElement,
    open: bool,
    bare: bool,
    animated: bool,
    focusable: bool,
    focus_handle: Option<FocusHandle>,
    on_toggle: Option<ToggleHandler>,
    colors: Option<Edit<SmoothAccordionColors>>,
    metrics: Option<Edit<SmoothAccordionMetrics>>,
    selectors: Option<Edit<SmoothAccordionSelectors>>,
    style: StyleRefinement,
}

impl SmoothAccordionItem {
    /// A closed section with a `title` and a `body`. `id` tells it apart from the other elements of its parent.
    pub fn new(id: impl Into<ElementId>, title: impl IntoElement, body: impl IntoElement) -> Self {
        Self {
            id: id.into(),
            title: title.into_any_element(),
            body: body.into_any_element(),
            open: false,
            bare: false,
            animated: true,
            focusable: true,
            focus_handle: None,
            on_toggle: None,
            colors: None,
            metrics: None,
            selectors: None,
            style: StyleRefinement::default(),
        }
    }

    /// Whether the body is shown. The parent keeps it: [`SmoothAccordionItem::on_toggle`] says when to change it.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Draws no frame, to sit in what holds it: the title's button reaches 6px past it on each side, and the body has no
    /// padding at its sides.
    pub fn bare(mut self, bare: bool) -> Self {
        self.bare = bare;
        self
    }

    /// Runs when the title's button is clicked, or pressed with the keys.
    pub fn on_toggle(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }

    /// Whether the chevron turns, the body opens and closes, and the ground and the chevron change under the pointer
    /// over time (they do by default). Without it they are where they end at once, as for a person who asked for less
    /// motion.
    pub fn animated(mut self, animated: bool) -> Self {
        self.animated = animated;
        self
    }

    /// Whether the title's button takes the focus and the keys (it does by default). Without it the item draws no
    /// focus ring and is not a tab stop; the handle of [`SmoothAccordionItem::focus_handle`] is not used.
    pub fn focusable(mut self, focusable: bool) -> Self {
        self.focusable = focusable;
        self
    }

    /// The focus handle of the title's button, in place of one the item keeps.
    pub fn focus_handle(mut self, handle: &FocusHandle) -> Self {
        self.focus_handle = Some(handle.clone());
        self
    }

    /// Changes the theme's colors of the item.
    pub fn colors(mut self, edit: impl Fn(&mut SmoothAccordionColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// Changes the sizes of the item.
    pub fn metrics(mut self, edit: impl Fn(&mut SmoothAccordionMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }

    /// Names the item's parts for a window test to find them by.
    pub fn selectors(mut self, edit: impl Fn(&mut SmoothAccordionSelectors) + 'static) -> Self {
        self.selectors = Some(Box::new(edit));
        self
    }
}

impl Styled for SmoothAccordionItem {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SmoothAccordionItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let mut colors = SmoothAccordionColors::of(&theme);
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        let mut metrics = SmoothAccordionMetrics::of();
        if let Some(edit) = &self.metrics {
            edit(&mut metrics);
        }
        let mut selectors = SmoothAccordionSelectors::default();
        if let Some(edit) = &self.selectors {
            edit(&mut selectors);
        }
        let (id, open, bare, animated) = (self.id.clone(), self.open, self.bare, self.animated);

        // `transition-colors` on the title's button, and `group-hover:` on its chevron.
        let hover_state = window.use_keyed_state(child_id(&id, "hover"), cx, |_, _| false);
        let hovered = *hover_state.read(cx);
        let along = if animated {
            motion::animate(
                window,
                cx,
                child_id(&id, "hover-along"),
                hovered as u8 as f32,
                Tween::TAILWIND,
            )
        } else {
            hovered as u8 as f32
        };
        let turn = if animated {
            motion::animate(
                window,
                cx,
                child_id(&id, "chevron"),
                if open { 1. } else { 0. },
                Spring::SNAPPY,
            )
        } else if open {
            1.
        } else {
            0.
        };
        // `AnimatePresence initial={false}`: an item open at first does not unfold.
        let shown = if animated {
            motion::animate(
                window,
                cx,
                child_id(&id, "body"),
                if open { 1. } else { 0. },
                Spring::GENTLE,
            )
        } else if open {
            1.
        } else {
            0.
        };

        let radius = metrics.radius.map_or_else(|| theme.rounded_xl(), px);
        let inner = radius - px(1.);
        let hover_color = if bare { colors.bare_hover } else { colors.hover };
        let ground = motion::mix_css(hover_color.opacity(0.), hover_color, along);

        let focus = match (self.focusable, self.focus_handle) {
            (false, _) => None,
            (true, Some(handle)) => Some(handle),
            (true, None) => Some(keyed_focus(window, cx, child_id(&id, "button-focus"), true)),
        };
        let focus_visible = focus.as_ref().is_some_and(|focus| is_focus_visible(focus, window, cx));
        let button_radius = if bare {
            metrics.bare_radius.map_or_else(|| theme.rounded_lg(), px)
        } else {
            inner
        };

        let button = div()
            .id(child_id(&id, "button"))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(metrics.gap))
            .cursor_pointer()
            .when_some(focus, |button, focus| button.track_focus(&focus))
            .map(|button| {
                if bare {
                    // `-mx-1.5 w-[calc(100%+0.75rem)] px-1.5 py-1`.
                    button
                        .mx(px(-metrics.bare_overhang))
                        .px(px(metrics.bare_overhang))
                        .py_1()
                        .rounded(button_radius)
                } else {
                    button
                        .w_full()
                        .p(px(metrics.padding))
                        .rounded_t(button_radius)
                        .when(!open, |button| button.rounded_b(button_radius))
                }
            })
            .bg(ground)
            .on_hover(move |hovered, _, cx| {
                hover_state.update(cx, |state, cx| {
                    *state = *hovered;
                    cx.notify();
                })
            })
            .when_some(self.on_toggle, |button, on_toggle| {
                button.on_click(move |event, window, cx| on_toggle(event, window, cx))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .tw_text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.title)
                    .child(self.title),
            )
            .child(
                div().flex_none().child(
                    Icon::new(IconName::ChevronDown)
                        .size(px(metrics.chevron_size))
                        .color(motion::mix(colors.chevron, colors.chevron_hover, along))
                        .rotate(gpui::radians(turn * std::f32::consts::PI)),
                ),
            )
            .children(focus_rings(
                focus_visible,
                button_radius,
                0.,
                &[Ring::tailwind(2., colors.focus_ring)],
            ));
        let button = selected(button, &selectors.button);

        let content = (open || shown > 0.001).then(|| {
            let body = div()
                .flex()
                .flex_col()
                .pt_1()
                .when(!bare, |body| body.px(px(metrics.padding)).pb(px(metrics.padding)))
                .tw_text_sm()
                .line_height(relative(metrics.body_line_height))
                .text_color(colors.body)
                .child(self.body);
            auto_height(window, cx, child_id(&id, "height"), shown, body).opacity(shown.clamp(0., 1.))
        });

        let mut root = div()
            .id(id)
            .flex()
            .flex_col()
            .when(!bare, |root| {
                root.rounded(radius)
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.background)
            })
            .child(button)
            .children(content);
        root.style().refine(&self.style);
        selected(root, &selectors.root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Modifiers, TestAppContext, VisualTestContext, size};
    use std::cell::Cell;

    #[test]
    fn opening_one_closes_the_others_unless_several_may_be_open() {
        let (a, b): (SharedString, SharedString) = ("a".into(), "b".into());
        let mut open = vec![a.clone()];
        toggle(&mut open, &b, false);
        assert_eq!(open, std::slice::from_ref(&b));
        toggle(&mut open, &b, false);
        assert!(open.is_empty());
        toggle(&mut open, &a, true);
        toggle(&mut open, &b, true);
        assert_eq!(open, [a.clone(), b.clone()]);
        toggle(&mut open, &a, true);
        assert_eq!(open, [b]);
    }

    /// A window with the item `make` makes, 400px wide, at 40px from the top left.
    fn item_window(cx: &mut TestAppContext, make: impl Fn() -> SmoothAccordionItem + 'static) -> VisualTestContext {
        let (_, cx) = cx.add_window_view(move |_, _| crate::focus::Holder {
            draw: Rc::new(move || div().p_10().child(div().w(px(400.)).child(make())).into_any_element()),
            keys: Default::default(),
        });
        cx.run_until_parked_with_frame();
        cx
    }

    fn drawn(cx: &mut VisualTestContext) {
        for _ in 0..2 {
            cx.update(|window, _| window.refresh());
            cx.run_until_parked_with_frame();
        }
    }

    // `p-4` button over `px-4 pt-1 pb-4`, in a 1px border; bare, a `py-1` button 6px past its place on each side.
    #[gpui::test]
    fn an_item_of_its_own_opens_under_its_title_framed_or_bare(cx: &mut TestAppContext) {
        for (bare, closed, open) in [(false, 2. + 52., 54. + 4. + 100. + 16.), (true, 28., 28. + 4. + 100.)] {
            for is_open in [false, true] {
                let mut cx = item_window(cx, move || {
                    SmoothAccordionItem::new("item", "title", div().h(px(100.)).debug_selector(|| "content".into()))
                        .open(is_open)
                        .bare(bare)
                        .animated(false)
                        .selectors(|s| {
                            s.root = Some("root".into());
                            s.button = Some("button".into());
                        })
                });
                let cx = &mut cx;
                drawn(cx);
                let root = cx.debug_bounds("root").expect("drawn");
                let height = if is_open { open } else { closed };
                assert_eq!(root.size, size(px(400.), px(height)), "bare: {bare}, open: {is_open}");
                let button = cx.debug_bounds("button").expect("drawn");
                let (x, width) = if bare { (-6., 412.) } else { (1., 398.) };
                assert_eq!(
                    (button.origin.x - root.origin.x, button.size.width),
                    (px(x), px(width)),
                    "bare: {bare}"
                );
                assert_eq!(cx.debug_bounds("content").is_some(), is_open, "bare: {bare}");
            }
        }
    }

    // The parent keeps whether it is open: a click only tells it.
    #[gpui::test]
    fn a_click_on_the_title_tells_the_parent_and_does_not_open_the_item(cx: &mut TestAppContext) {
        let toggled = Rc::new(Cell::new(0));
        let mut cx = item_window(cx, {
            let toggled = toggled.clone();
            move || {
                let toggled = toggled.clone();
                SmoothAccordionItem::new("item", "title", "body")
                    .animated(false)
                    .on_toggle(move |_, _, _| toggled.set(toggled.get() + 1))
                    .selectors(|s| s.button = Some("button".into()))
            }
        });
        let cx = &mut cx;
        let button = cx.debug_bounds("button").expect("drawn");
        cx.simulate_click(button.center(), Modifiers::none());
        drawn(cx);
        assert_eq!(toggled.get(), 1);
        assert!(cx.debug_bounds("button").expect("drawn").size.height < px(60.));
    }

    // Which handle a press focuses does not show in a picture.
    #[gpui::test]
    fn the_title_takes_the_focus_handle_it_is_given_unless_it_may_not_be_focused(cx: &mut TestAppContext) {
        for focusable in [true, false] {
            let handle = cx.update(|cx| cx.focus_handle());
            let mut cx = item_window(cx, {
                let handle = handle.clone();
                move || {
                    SmoothAccordionItem::new("item", "title", "body")
                        .focusable(focusable)
                        .focus_handle(&handle)
                        .selectors(|s| s.button = Some("button".into()))
                }
            });
            let cx = &mut cx;
            let at = cx.debug_bounds("button").expect("drawn").center();
            cx.simulate_click(at, Modifiers::none());
            assert_eq!(cx.update(|window, _| handle.is_focused(window)), focusable);
        }
    }

    // Under `animated(false)`, a section is where it ends in the first frame it is told: the body is at its full height
    // once measured, with no spring on the way.
    #[gpui::test]
    fn an_item_that_is_not_animated_opens_at_once(cx: &mut TestAppContext) {
        let open = Rc::new(Cell::new(false));
        let (_, mut window) = cx.add_window_view({
            let open = open.clone();
            move |_, _| crate::focus::Holder {
                draw: Rc::new(move || {
                    SmoothAccordionItem::new("item", "title", div().h(px(100.)))
                        .open(open.get())
                        .bare(true)
                        .animated(false)
                        .selectors(|s| s.root = Some("root".into()))
                        .into_any_element()
                }),
                keys: Default::default(),
            }
        });
        let window = &mut window;
        window.run_until_parked_with_frame();
        drawn(window);
        let closed = window.debug_bounds("root").expect("drawn").size.height;
        open.set(true);
        drawn(window);
        drawn(window);
        let opened = window.debug_bounds("root").expect("drawn").size.height;
        assert_eq!(opened - closed, px(4. + 100.));
    }
}
