//! EasyUI's Animated Tabs (<https://easyui.site/components/animated-tabs>).
//!
//! ## EasyUI との違い
//!
//! - 選んだタブの背景が動く `layoutId` は、タブの位置を毎フレーム測り、背景の位置と大きさを spring で動かす。
//!   別の Animated Tabs と背景を共有する `layoutId` の prop は無い。
//! - タブの `icon`（ReactNode）は [`IconName`] で受け、タブの文字の色で塗る。
//! - `backdrop-blur-xl` は無い。
//! - `aria-*` と `role` は無い。
//! - `className`・`tabsContainerClassName` は無い。

use std::rc::Rc;

use gpui::{
    AlignSelf, AnyElement, App, BoxShadow, ElementId, FocusHandle, FontWeight, Hsla, IntoElement, KeyDownEvent,
    ParentElement, Pixels, Refineable, RenderOnce, SharedString, StyleRefinement, Styled, Window, black, div,
    prelude::*, px,
};

use crate::focus::{self, keyed_focus};
use crate::icon::{Icon, IconName};
use crate::layout::{animate_bounds, slot_probe, use_slots};
use crate::motion::Tween;
use crate::motion::{self, Spring};
use crate::nav_layout::{key, key_n, ring};
use crate::pointer::Hover;
use crate::tailwind::BREAKPOINT_SM;
use crate::tailwind::TailwindText;
use crate::theme::{ActiveTheme, Theme, shadow};

type MetricsEdit = Box<dyn Fn(&mut AnimatedTabsMetrics)>;
type ColorsEdit = Box<dyn Fn(&mut AnimatedTabsColors)>;
type StyleEdit = Box<dyn Fn(StyleRefinement) -> StyleRefinement>;

/// The sizes of [`AnimatedTabs`], in px, as [`AnimatedTabs::metrics`] gets them: those of its variant.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct AnimatedTabsMetrics {
    /// The corners of the list of tabs.
    pub bar_radius: Pixels,
    /// The room inside the list's edge.
    pub bar_padding: f32,
    /// Between two tabs.
    pub bar_gap: f32,
    /// The corners of a tab and of the indicator.
    pub tab_radius: Pixels,
    /// A tab's height. `None` leaves it to the padding.
    pub tab_height: Option<f32>,
    /// The room at either side of a tab's content.
    pub tab_padding_x: f32,
    /// The room above and below a tab's content, when `tab_height` is `None`.
    pub tab_padding_y: f32,
    /// The size of the labels. `None` is 14px, or 12px in a window narrower than 640px, each with Tailwind's line
    /// height.
    pub text_size: Option<f32>,
    /// The height of a label's line, with `text_size`. `None` leaves the one inherited.
    pub line_height: Option<f32>,
    /// The width of the focus ring around a tab.
    pub focus_ring_width: f32,
    /// How far out of a tab its focus ring is.
    pub focus_ring_offset: f32,
}

/// The colors of [`AnimatedTabs`], as [`AnimatedTabs::colors`] gets them.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct AnimatedTabsColors {
    /// The list's ground.
    pub bar_background: Hsla,
    /// The list's edge.
    pub bar_border: Hsla,
    /// The indicator under the picked tab.
    pub indicator: Hsla,
    /// The indicator's edge.
    pub indicator_border: Hsla,
    /// The indicator's shadows.
    pub indicator_shadow: Vec<BoxShadow>,
    /// A tab not picked.
    pub text: Hsla,
    /// A tab not picked, under the pointer.
    pub text_hover: Hsla,
    /// The picked tab.
    pub text_active: Hsla,
    /// The ring around a tab that a key has the focus on.
    pub focus_ring: Hsla,
}

/// The look of an [`AnimatedTabs`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum AnimatedTabsVariant {
    /// A rounded rectangle.
    #[default]
    Default,
    /// A capsule.
    Glass,
    /// A capsule, as [`AnimatedTabsVariant::Glass`].
    Pill,
}

/// A tab of an [`AnimatedTabs`].
pub struct TabItem {
    id: SharedString,
    label: SharedString,
    icon: Option<IconName>,
    content: Option<AnyElement>,
    badge: Option<SharedString>,
    trailing: Option<AnyElement>,
}

impl TabItem {
    /// A tab named `id` among its tabs, labelled `label`.
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            content: None,
            badge: None,
            trailing: None,
        }
    }

    /// An icon before the label.
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// What is shown under the tabs while this one is active.
    pub fn content(mut self, content: impl IntoElement) -> Self {
        self.content = Some(content.into_any_element());
        self
    }

    /// A small tag after the label, such as a count.
    pub fn badge(mut self, badge: impl Into<SharedString>) -> Self {
        self.badge = Some(badge.into());
        self
    }

    /// An element of yours after the label, with its own look: a count, for one. It takes the label's color unless it
    /// sets one.
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing = Some(element.into_any_element());
        self
    }
}

type ChangeHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App) + 'static>;

/// Tabs with a background that glides to the active one, and its content fading in below.
///
/// ```no_run
/// use egpui::{AnimatedTabs, TabItem};
/// # fn view() -> impl gpui::IntoElement {
/// AnimatedTabs::new("tabs")
///     .tabs([
///         TabItem::new("overview", "Overview").content("Metrics"),
///         TabItem::new("security", "Security").badge("2").content("Keys"),
///     ])
///     .on_change(|id, _, _| println!("{id}"))
/// # }
/// ```
#[derive(IntoElement)]
pub struct AnimatedTabs {
    id: ElementId,
    tabs: Vec<TabItem>,
    default_tab: Option<SharedString>,
    active_tab: Option<SharedString>,
    on_change: Option<ChangeHandler>,
    render_content: bool,
    variant: AnimatedTabsVariant,
    wrap: bool,
    focusable: bool,
    focus_handle: Option<FocusHandle>,
    bar_style: Option<StyleEdit>,
    metrics: Option<MetricsEdit>,
    colors: Option<ColorsEdit>,
}

impl AnimatedTabs {
    /// Tabs with none yet. `id` tells them apart from the other elements of their parent.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            tabs: Vec::new(),
            default_tab: None,
            active_tab: None,
            on_change: None,
            render_content: true,
            variant: AnimatedTabsVariant::default(),
            wrap: false,
            focusable: true,
            focus_handle: None,
            bar_style: None,
            metrics: None,
            colors: None,
        }
    }

    /// The tabs.
    pub fn tabs(mut self, tabs: impl IntoIterator<Item = TabItem>) -> Self {
        self.tabs = tabs.into_iter().collect();
        self
    }

    /// The tab active at first (the first one by default), while [`AnimatedTabs::active_tab`] is not given.
    pub fn default_tab(mut self, id: impl Into<SharedString>) -> Self {
        self.default_tab = Some(id.into());
        self
    }

    /// The active tab, kept by the parent: clicking a tab then only calls [`AnimatedTabs::on_change`].
    pub fn active_tab(mut self, id: impl Into<SharedString>) -> Self {
        self.active_tab = Some(id.into());
        self
    }

    /// Runs `handler` with the id of the tab that was picked.
    pub fn on_change(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    /// Whether the active tab's content is shown under the tabs (true by default).
    pub fn render_content(mut self, render_content: bool) -> Self {
        self.render_content = render_content;
        self
    }

    /// Gives the active tab your focus handle, to move the focus to it: it takes ← → Home End, and the handle goes
    /// with the tab picked. The other tabs then take no focus. It does so with [`AnimatedTabs::focusable`] off too.
    pub fn focus_handle(mut self, handle: &FocusHandle) -> Self {
        self.focus_handle = Some(handle.clone());
        self
    }

    /// Whether the tabs and the panel take the focus, from Tab or a click (they do by default). Without it, a click
    /// does not move the focus to them, Tab does not stop at them, and so the arrow keys pick no tab.
    pub fn focusable(mut self, focusable: bool) -> Self {
        self.focusable = focusable;
        self
    }

    /// The look of the tabs.
    pub fn variant(mut self, variant: AnimatedTabsVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Whether tabs too many for one line go on to the next, the list being no wider than its parent.
    pub fn wrap(mut self, wrap: bool) -> Self {
        self.wrap = wrap;
        self
    }

    /// Styles the list of tabs: to stretch it across its parent, for one.
    pub fn bar_style(mut self, style: impl Fn(StyleRefinement) -> StyleRefinement + 'static) -> Self {
        self.bar_style = Some(Box::new(style));
        self
    }

    /// Changes the sizes of the variant.
    pub fn metrics(mut self, edit: impl Fn(&mut AnimatedTabsMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }

    /// Changes the theme's colors of the tabs.
    pub fn colors(mut self, edit: impl Fn(&mut AnimatedTabsColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    fn resolved(&self, theme: &Theme) -> (AnimatedTabsMetrics, AnimatedTabsColors) {
        let dark = theme.is_dark();
        let capsule = matches!(self.variant, AnimatedTabsVariant::Glass | AnimatedTabsVariant::Pill);
        let mut metrics = AnimatedTabsMetrics {
            bar_radius: if capsule { px(9999.) } else { theme.rounded_lg() },
            bar_padding: 4.,
            bar_gap: 4.,
            tab_radius: if capsule { px(9999.) } else { theme.rounded_md() },
            tab_height: None,
            tab_padding_x: if capsule { 16. } else { 14. },
            tab_padding_y: 6.,
            text_size: None,
            line_height: None,
            focus_ring_width: 1.,
            focus_ring_offset: 1.,
        };
        if let Some(edit) = &self.metrics {
            edit(&mut metrics);
        }
        let mut colors = AnimatedTabsColors {
            bar_background: if dark { theme.surface } else { theme.surface_raised },
            bar_border: theme.border,
            indicator: if dark { theme.surface_raised } else { theme.surface },
            indicator_border: if dark { theme.border } else { theme.border_hover },
            // `shadow-xs`.
            indicator_shadow: vec![shadow(0., 1., 2., 0., black().opacity(0.05))],
            text: if dark { theme.text_subtle } else { theme.text_muted },
            text_hover: theme.text_secondary,
            text_active: theme.text_primary,
            focus_ring: theme.accent_ring,
        };
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        (metrics, colors)
    }
}

struct State {
    active: SharedString,
    default_tab: Option<SharedString>,
    /// The tab whose content is drawn: while it differs from the active one, it is leaving.
    shown: Option<SharedString>,
}

// The slot the row of tabs is measured in; the tabs are measured in the slots of their indices.
const ROW: usize = usize::MAX;

impl RenderOnce for AnimatedTabs {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let (metrics, colors) = self.resolved(&theme);
        let radius = metrics.tab_radius;
        let sm = window.viewport_size().width >= BREAKPOINT_SM;

        let id = self.id;
        let first = self.tabs.first().map(|tab| tab.id.clone()).unwrap_or_default();
        let default_tab = self.default_tab.clone();
        let state = window.use_keyed_state(key(&id, "state"), cx, |_, _| State {
            active: default_tab.clone().unwrap_or(first),
            default_tab: default_tab.clone(),
            shown: None,
        });
        // `useEffect` on `defaultTab`: a new default is picked while the parent does not keep the active tab.
        state.update(cx, |state, _| {
            if state.default_tab != self.default_tab {
                state.default_tab = self.default_tab.clone();
                if let (Some(default_tab), None) = (&self.default_tab, &self.active_tab) {
                    state.active = default_tab.clone();
                }
            }
        });
        let active = self.active_tab.clone().unwrap_or_else(|| state.read(cx).active.clone());
        let controlled = self.active_tab.is_some();
        let measured = use_slots(window, cx, key(&id, "bounds"));
        let ids: Rc<Vec<SharedString>> = Rc::new(self.tabs.iter().map(|tab| tab.id.clone()).collect());
        let focus: Rc<Vec<_>> = Rc::new(
            (0..self.tabs.len())
                .map(|index| keyed_focus(window, cx, key_n(&id, "focus", index), false))
                .collect(),
        );

        let pick = {
            let state = state.clone();
            let on_change = self.on_change.clone();
            move |tab: &SharedString, window: &mut Window, cx: &mut App| {
                if !controlled {
                    state.update(cx, |state, cx| {
                        state.active = tab.clone();
                        cx.notify();
                    });
                }
                if let Some(on_change) = &on_change {
                    on_change(tab, window, cx);
                }
            }
        };
        let pick = Rc::new(pick);

        // `self-start`: the tabs keep their width, while the panel takes the root's.
        let mut row = div();
        row.style().align_self = Some(AlignSelf::FlexStart);
        let mut row = row
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(metrics.bar_gap))
            .p(px(metrics.bar_padding))
            .border_1()
            .border_color(colors.bar_border)
            .bg(colors.bar_background)
            .rounded(metrics.bar_radius)
            .when(self.wrap, |row| row.flex_wrap().max_w_full())
            .child(slot_probe(&measured, ROW));
        if let Some(style) = &self.bar_style {
            row.style().refine(&style(StyleRefinement::default()));
        }

        let active_index = self.tabs.iter().position(|tab| tab.id == active);
        if let Some(target) = active_index.and_then(|index| measured.read(cx).relative(index, ROW)) {
            let bounds = animate_bounds(window, cx, &key(&id, "indicator"), target, Spring::MORPH);
            row = row.child(
                div()
                    .absolute()
                    .left(bounds.origin.x)
                    .top(bounds.origin.y)
                    .w(bounds.size.width)
                    .h(bounds.size.height)
                    .rounded(radius)
                    .border_1()
                    .border_color(colors.indicator_border)
                    .bg(colors.indicator)
                    .shadow(colors.indicator_shadow.clone()),
            );
        }

        let mut contents = Vec::new();
        for (index, tab) in self.tabs.into_iter().enumerate() {
            let is_active = tab.id == active;
            let hover = Hover::colors(window, cx, key_n(&id, "tab", index));
            let activeness = motion::animate(
                window,
                cx,
                key_n(&id, "tab-active", index),
                if is_active { 1. } else { 0. },
                Tween::TAILWIND,
            );
            let color = motion::mix_css(
                hover.mix(colors.text, colors.text_hover),
                colors.text_active,
                activeness,
            );
            // `tabIndex={isActive ? 0 : -1}`: only the active tab is a tab stop; the others take the focus from a
            // click or an arrow key.
            let tab_focus = match tab_focus(self.focus_handle.is_some(), self.focusable, is_active) {
                TabFocus::Yours => self.focus_handle.clone().map(|handle| handle.tab_stop(true)),
                TabFocus::Own => Some(focus[index].clone().tab_stop(is_active)),
                TabFocus::None => None,
            };
            let focus_visible = tab_focus
                .as_ref()
                .is_some_and(|handle| focus::is_focus_visible(handle, window, cx));

            let tab_id = tab.id.clone();
            let on_key = {
                let (ids, focus, pick) = (ids.clone(), focus.clone(), pick.clone());
                let yours = self.focus_handle.clone();
                move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                    if focus::modified_move(&event.keystroke) {
                        return;
                    }
                    let count = ids.len();
                    let next = match event.keystroke.key.as_str() {
                        "right" => (index + 1) % count,
                        "left" => (index + count - 1) % count,
                        "home" => 0,
                        "end" => count - 1,
                        _ => return,
                    };
                    cx.stop_propagation();
                    pick(&ids[next], window, cx);
                    focus::focus_from_key(yours.as_ref().unwrap_or(&focus[next]), window, cx);
                }
            };
            let on_click = {
                let pick = pick.clone();
                let tab_id = tab_id.clone();
                move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| pick(&tab_id, window, cx)
            };

            row = row.child(
                div()
                    .id(key_n(&id, "tab-button", index))
                    .when_some(tab_focus, |tab, handle| tab.track_focus(&handle))
                    .relative()
                    .flex()
                    .items_center()
                    .gap_2()
                    .map(|tab| match metrics.tab_height {
                        Some(height) => tab.h(px(height)),
                        None => tab.py(px(metrics.tab_padding_y)),
                    })
                    .px(px(metrics.tab_padding_x))
                    .rounded(radius)
                    .map(|tab| match metrics.text_size {
                        Some(size) => tab
                            .text_size(px(size))
                            .when_some(metrics.line_height, |tab, height| tab.line_height(px(height))),
                        None if sm => tab.tw_text_sm(),
                        None => tab.tw_text_xs(),
                    })
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(color)
                    .cursor_pointer()
                    .child(slot_probe(&measured, index))
                    .on_hover(hover.listener())
                    .on_click(on_click)
                    .on_key_down(on_key)
                    .child(
                        div()
                            .relative()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .children(tab.icon.map(|icon| Icon::new(icon).color(color)))
                            .child(tab.label)
                            .children(tab.badge.map(|badge| {
                                let (bg, border) = if dark {
                                    (theme.surface_raised, theme.border)
                                } else {
                                    (theme.surface_hover, theme.border)
                                };
                                div()
                                    .px_1p5()
                                    .py_0p5()
                                    .text_size(px(10.))
                                    .font_family(theme.font_mono.clone())
                                    .rounded(theme.rounded())
                                    .bg(bg)
                                    .border_1()
                                    .border_color(border)
                                    .text_color(theme.text_secondary)
                                    .child(badge)
                            }))
                            .children(tab.trailing),
                    )
                    // `.focus-ring:focus-visible`
                    .when(focus_visible, |tab| {
                        tab.child(focus::outline(
                            radius,
                            metrics.focus_ring_width,
                            metrics.focus_ring_offset,
                            colors.focus_ring,
                        ))
                    }),
            );
            contents.push((tab_id, tab.content));
        }

        // `tabIndex={0}`: the panel is a tab stop, with `focus-visible:outline-none focus-visible:ring-2
        // focus-visible:ring-[var(--indicator-active)]`.
        let panel_focus = keyed_focus(window, cx, key(&id, "panel-focus"), true);
        let panel_visible = focus::is_focus_visible(&panel_focus, window, cx);
        let mut panel = div()
            .id(key(&id, "panel"))
            .when(self.focusable, |panel| panel.track_focus(&panel_focus))
            .relative()
            .min_h(px(60.));
        if self.render_content {
            // `AnimatePresence mode="wait"`: the content leaving goes before the next one comes in.
            let index_of = |tab: &SharedString, contents: &[(SharedString, Option<AnyElement>)]| {
                contents.iter().position(|(id, content)| id == tab && content.is_some())
            };
            let mut drawn = None;
            let shown = state.read(cx).shown.clone();
            if let Some(index) = shown
                .filter(|shown| *shown != active)
                .and_then(|leaving| index_of(&leaving, &contents))
                && let Some(progress) =
                    motion::presence(window, cx, key_n(&id, "content", index), false, Spring::GENTLE)
            {
                drawn = Some((index, progress, -6.));
            }
            if drawn.is_none()
                && let Some(index) = index_of(&active, &contents)
            {
                let progress = motion::presence(window, cx, key_n(&id, "content", index), true, Spring::GENTLE);
                drawn = Some((index, progress.unwrap_or(0.), 6.));
            }
            let shown = drawn.map(|(index, _, _)| contents[index].0.clone());
            state.update(cx, |state, _| state.shown = shown);

            if let Some((index, progress, offset)) = drawn
                && let Some(content) = contents.swap_remove(index).1
            {
                panel = panel.child(
                    div()
                        .relative()
                        .top(px(offset * (1. - progress)))
                        .opacity(progress.clamp(0., 1.))
                        .tw_text_sm()
                        .text_color(theme.text_secondary)
                        .child(content),
                );
            }
        }

        let panel = panel.when(panel_visible, |panel| {
            panel.child(ring(px(0.), 2., theme.indicator_active))
        });
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(row)
            .when(self.render_content, |tabs| tabs.child(panel))
    }
}

/// The focus handle a tab tracks.
#[derive(Debug, PartialEq)]
enum TabFocus {
    /// The one [`AnimatedTabs::focus_handle`] got.
    Yours,
    /// One of its own.
    Own,
    None,
}

/// Yours goes to the active tab alone, and no other tab then takes the focus.
fn tab_focus(has_yours: bool, focusable: bool, active: bool) -> TabFocus {
    match (has_yours, focusable) {
        (true, _) if active => TabFocus::Yours,
        (false, true) => TabFocus::Own,
        _ => TabFocus::None,
    }
}

#[cfg(test)]
mod tests {
    use gpui::{px, red};

    use super::{AnimatedTabs, AnimatedTabsVariant, Theme};

    #[test]
    fn sizes_and_colors_start_from_the_variant_and_take_the_callers() {
        let theme = Theme::dark();
        let (metrics, colors) = AnimatedTabs::new("t").resolved(&theme);
        assert_eq!((metrics.tab_radius, metrics.tab_padding_x), (theme.rounded_md(), 14.));
        assert_eq!(colors.indicator, theme.surface_raised);
        let (metrics, colors) = AnimatedTabs::new("t")
            .variant(AnimatedTabsVariant::Pill)
            .metrics(|metrics| metrics.tab_height = Some(30.))
            .colors(|colors| colors.indicator = red())
            .resolved(&theme);
        assert_eq!((metrics.tab_radius, metrics.tab_padding_x), (px(9999.), 16.));
        assert_eq!(metrics.tab_height, Some(30.));
        assert_eq!(colors.indicator, red());
    }

    #[test]
    fn your_handle_goes_to_the_active_tab_alone() {
        use super::{TabFocus, tab_focus};

        for focusable in [true, false] {
            assert_eq!(tab_focus(true, focusable, true), TabFocus::Yours);
            assert_eq!(tab_focus(true, focusable, false), TabFocus::None);
        }
        assert_eq!(tab_focus(false, true, false), TabFocus::Own);
        assert_eq!(tab_focus(false, false, true), TabFocus::None);
    }

    #[gpui::test]
    fn an_arrow_with_a_modifier_goes_to_what_holds_the_tabs(cx: &mut gpui::TestAppContext) {
        use gpui::{IntoElement, SharedString};

        let tabs = cx.update(|cx| cx.focus_handle());
        let keys = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let picked = std::rc::Rc::new(std::cell::RefCell::new(Vec::<SharedString>::new()));
        let (_, mut cx) = cx.add_window_view({
            let (tabs, keys, picked) = (tabs.clone(), keys.clone(), picked.clone());
            move |_, _| crate::focus::Holder {
                draw: std::rc::Rc::new(move || {
                    let picked = picked.clone();
                    AnimatedTabs::new("t")
                        .tabs([super::TabItem::new("a", "A"), super::TabItem::new("b", "B")])
                        .focus_handle(&tabs)
                        .on_change(move |id, _, _| picked.borrow_mut().push(id.clone()))
                        .into_any_element()
                }),
                keys,
            }
        });
        let cx = &mut cx;
        cx.run_until_parked_with_frame();
        cx.update(|window, cx| window.focus(&tabs, cx));
        cx.run_until_parked_with_frame();

        cx.simulate_keystrokes("alt-right");
        assert_eq!(
            (keys.borrow().clone(), picked.borrow().len()),
            (vec!["alt-right".to_string()], 0)
        );
        cx.simulate_keystrokes("right");
        assert_eq!(
            (keys.borrow().len(), picked.borrow().clone()),
            (1, vec![SharedString::from("b")])
        );
    }
}
