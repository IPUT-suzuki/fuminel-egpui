//! EasyUI's Interactive Timeline (<https://easyui.site/components/interactive-timeline>): the steps of a run (a
//! deploy, a pipeline) down a line that fills as far as the last step done or under way; a step unfolds its details
//! when clicked.
//!
//! The timeline keeps which step is selected and which are open: at first the one of
//! [`InteractiveTimeline::default_selected_id`], or the first. A click on a step's node or card selects it and opens or
//! closes it.
//!
//! # EasyUI との違い
//!
//! - `animate-spin` and `animate-ping` are drawn by turning the loader icon and by changing the ping's size around its
//!   middle.
//! - The filled line's three-color gradient (blue, 80% blue, transparent) is two 2-color gradients one above the other.
//! - The details' height is measured while drawing: the first frame of an open step is drawn closed.
//! - No `aria-*` and no `title` tooltips.
//! - The In Progress badge's glow (`shadow-[0_0_12px_…]`) also lightens the badge through its 15% white background:
//!   GPUI draws a `BoxShadow` under the element too, where CSS draws it only outside. The status rings are lines
//!   outside the border for the same reason.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, App, ElementId, Entity, FontWeight, Hsla, IntoElement, Refineable, RenderOnce,
    SharedString, StyleRefinement, Styled, Task, Window, div, linear_color_stop, linear_gradient, prelude::*, px,
    relative, rgb,
};

use crate::focus::{is_focus_visible, keyed_focus};
use crate::icon::{Icon, IconName};
use crate::layout::auto_height;
use crate::motion::{self, Easing, Spring, Tween};
use crate::overlay::{Ring, child_id, focus_rings};
use crate::smooth_accordion::item_key;
use crate::tailwind::{BREAKPOINT_SM, ROSE_300, ROSE_400, ROSE_500, ShadowSize, TailwindShadow, TailwindText, WHITE};
use crate::text::TrackedText;
use crate::theme::{ActiveTheme, Theme, shadow};
use crate::truncate::TruncatedText;

/// Where a step of an [`InteractiveTimeline`] stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum TimelineStatus {
    /// Done.
    Completed,
    /// Under way.
    InProgress,
    /// Not started.
    #[default]
    Pending,
    /// Went wrong.
    Failed,
}

impl TimelineStatus {
    fn label(self) -> &'static str {
        match self {
            Self::Completed => "COMPLETED",
            Self::InProgress => "IN-PROGRESS",
            Self::Pending => "PENDING",
            Self::Failed => "FAILED",
        }
    }
}

/// A figure of a step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineMetric {
    /// What it measures.
    pub label: SharedString,
    /// How much.
    pub value: SharedString,
}

/// Who did a step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineAuthor {
    /// Their name.
    pub name: SharedString,
    /// Their role, in parentheses after the name.
    pub role: Option<SharedString>,
}

/// A step of an [`InteractiveTimeline`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineItem {
    /// What tells it apart from the other steps.
    pub id: SharedString,
    /// Its heading.
    pub title: SharedString,
    /// When it ran, as text.
    pub timestamp: SharedString,
    /// Where it stands.
    pub status: TimelineStatus,
    /// What it does, in its details.
    pub description: Option<SharedString>,
    /// A small label after the heading.
    pub tag: Option<SharedString>,
    /// The commit it ran on; its first 7 characters are shown, and a click copies it.
    pub commit_hash: Option<SharedString>,
    /// Its figures, in its details.
    pub metrics: Vec<TimelineMetric>,
    /// Who did it.
    pub author: Option<TimelineAuthor>,
}

impl TimelineItem {
    /// A step titled `title` that ran at `timestamp`.
    pub fn new(
        id: impl Into<SharedString>,
        title: impl Into<SharedString>,
        timestamp: impl Into<SharedString>,
        status: TimelineStatus,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            timestamp: timestamp.into(),
            status,
            description: None,
            tag: None,
            commit_hash: None,
            metrics: Vec::new(),
            author: None,
        }
    }

    /// What it does.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// A small label after the heading.
    pub fn tag(mut self, tag: impl Into<SharedString>) -> Self {
        self.tag = Some(tag.into());
        self
    }

    /// The commit it ran on.
    pub fn commit_hash(mut self, hash: impl Into<SharedString>) -> Self {
        self.commit_hash = Some(hash.into());
        self
    }

    /// A figure, after the others.
    pub fn metric(mut self, label: impl Into<SharedString>, value: impl Into<SharedString>) -> Self {
        self.metrics.push(TimelineMetric {
            label: label.into(),
            value: value.into(),
        });
        self
    }

    /// Who did it.
    pub fn author(mut self, name: impl Into<SharedString>, role: Option<SharedString>) -> Self {
        self.author = Some(TimelineAuthor {
            name: name.into(),
            role,
        });
        self
    }
}

type SelectHandler = Rc<dyn Fn(&TimelineItem, &mut Window, &mut App) + 'static>;

/// Steps down a line. See the [module](self).
#[derive(IntoElement)]
pub struct InteractiveTimeline {
    id: ElementId,
    items: Vec<TimelineItem>,
    default_selected_id: Option<SharedString>,
    on_item_select: Option<SelectHandler>,
    collapsible: bool,
    style: StyleRefinement,
}

impl InteractiveTimeline {
    /// A timeline with no steps yet. `id` tells it apart from the other elements of its parent.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            items: Vec::new(),
            default_selected_id: None,
            on_item_select: None,
            collapsible: true,
            style: StyleRefinement::default(),
        }
    }

    /// The steps, in order.
    pub fn items(mut self, items: impl IntoIterator<Item = TimelineItem>) -> Self {
        self.items = items.into_iter().collect();
        self
    }

    /// The step selected and open at first (the first step).
    pub fn default_selected_id(mut self, id: impl Into<SharedString>) -> Self {
        self.default_selected_id = Some(id.into());
        self
    }

    /// Runs when a step is clicked, with that step.
    pub fn on_item_select(mut self, handler: impl Fn(&TimelineItem, &mut Window, &mut App) + 'static) -> Self {
        self.on_item_select = Some(Rc::new(handler));
        self
    }

    /// Whether a click opens and closes a step's details (`true`; otherwise every step stays closed).
    pub fn collapsible(mut self, collapsible: bool) -> Self {
        self.collapsible = collapsible;
        self
    }
}

impl Styled for InteractiveTimeline {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

struct TimelineState {
    selected: Option<SharedString>,
    expanded: Vec<SharedString>,
    copied: Option<(SharedString, Task<()>)>,
}

/// How far down the line fills: to the last step done or under way, as a fraction of the steps' height.
fn progress(items: &[TimelineItem]) -> f32 {
    let last = items
        .iter()
        .rposition(|item| matches!(item.status, TimelineStatus::Completed | TimelineStatus::InProgress));
    match last {
        Some(index) if items.len() > 1 => index as f32 / (items.len() - 1) as f32,
        _ => 0.,
    }
}

const BLUE: u32 = 0x3b82f6;

fn hex(color: u32) -> Hsla {
    rgb(color).into()
}

fn status_node(item: &TimelineItem, selected: bool, focus_visible: bool, id: &ElementId, theme: &Theme) -> gpui::Div {
    let node = div()
        .relative()
        .size_9()
        .flex_none()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .border_1();
    // Tailwind's `ring-*` as lines just outside the border: a `BoxShadow` in GPUI would also fill under the node, whose
    // background is see-through when it failed.
    let (node, ring) = match item.status {
        TimelineStatus::Completed => (
            node.bg(theme.surface_raised).border_color(hex(BLUE)),
            Some(Ring::tailwind(1., hex(BLUE).opacity(0.2))),
        ),
        TimelineStatus::InProgress => (
            node.bg(theme.surface_raised).border_color(hex(BLUE)).tw_shadow_xs(),
            Some(Ring::tailwind(2., hex(BLUE).opacity(0.3))),
        ),
        TimelineStatus::Failed => (
            node.bg(hex(ROSE_500).opacity(0.1)).border_color(hex(ROSE_500)),
            Some(Ring::tailwind(1., hex(ROSE_500).opacity(0.3))),
        ),
        TimelineStatus::Pending if selected => (node.bg(theme.surface_raised).border_color(theme.border_hover), None),
        TimelineStatus::Pending => (node.bg(theme.surface).border_color(theme.border), None),
    };
    // `focus-visible:ring-2 focus-visible:ring-white` in place of the status's ring.
    let ring = if focus_visible {
        Some(Ring::tailwind(2., hex(WHITE)))
    } else {
        ring
    };
    // Drawn first, under the ping and the icon, as a ring is under the element's content.
    let node = node.children(focus_rings(
        ring.is_some(),
        px(18.),
        1.,
        &ring.into_iter().collect::<Vec<_>>(),
    ));
    // `animate-ping`, drawn under the icon.
    let node = node.when(item.status == TimelineStatus::InProgress, |node| {
        node.child(
            div()
                .absolute()
                .rounded_full()
                .bg(hex(BLUE).opacity(0.2))
                .with_animation(
                    item_key(id, "ping", &item.id),
                    Animation::new(Duration::from_secs(1)).repeat(),
                    |ping, t| {
                        let grow = Easing::CubicBezier(0., 0., 0.2, 1.).apply((t / 0.75).min(1.));
                        let scale = 1. + grow;
                        let size = 36. * scale;
                        ping.left(px((34. - size) / 2.))
                            .top(px((34. - size) / 2.))
                            .size(px(size))
                            .opacity(1. - grow)
                    },
                ),
        )
    });
    let icon = match item.status {
        TimelineStatus::Completed => Icon::new(IconName::Check)
            .size(px(14.))
            .color(hex(WHITE))
            .into_any_element(),
        TimelineStatus::InProgress => div()
            .with_animation(
                item_key(id, "spin", &item.id),
                Animation::new(Duration::from_secs(1)).repeat(),
                |spinner, t| {
                    spinner.child(
                        Icon::new(IconName::LoaderCircle)
                            .size(px(14.))
                            .color(hex(WHITE))
                            .rotate(gpui::radians(t * std::f32::consts::TAU)),
                    )
                },
            )
            .into_any_element(),
        TimelineStatus::Failed => Icon::new(IconName::CircleAlert)
            .size(px(14.))
            .color(hex(ROSE_400))
            .into_any_element(),
        TimelineStatus::Pending => Icon::new(IconName::Clock)
            .size(px(14.))
            .color(hex(0x606060))
            .into_any_element(),
    };
    node.child(icon)
}

fn badge(status: TimelineStatus, theme: &Theme) -> gpui::Div {
    let badge = div()
        .text_size(px(10.))
        .font_family(theme.font_mono.clone())
        .px_2()
        .py_0p5()
        .rounded(theme.rounded())
        .border_1()
        // `uppercase tracking-wider`
        .child(TrackedText::new(status.label(), 0.05));
    match status {
        TimelineStatus::Completed => badge
            .bg(hex(WHITE).opacity(0.1))
            .text_color(hex(WHITE))
            .border_color(hex(WHITE).opacity(0.2)),
        TimelineStatus::InProgress => badge
            .bg(hex(WHITE).opacity(0.15))
            .text_color(hex(WHITE))
            .border_color(hex(WHITE).opacity(0.3))
            .shadow(vec![shadow(0., 0., 12., 0., hex(WHITE).opacity(0.15))]),
        TimelineStatus::Failed => badge
            .bg(hex(ROSE_500).opacity(0.1))
            .text_color(hex(ROSE_300))
            .border_color(hex(ROSE_500).opacity(0.3)),
        TimelineStatus::Pending => badge
            .bg(theme.surface_raised)
            .text_color(theme.text_subtle)
            .border_color(theme.border),
    }
}

fn details(
    item: &TimelineItem,
    id: &ElementId,
    state: &Entity<TimelineState>,
    copied: bool,
    wide: bool,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let theme = &cx.theme().clone();
    let metrics = (!item.metrics.is_empty()).then(|| {
        div()
            .grid()
            .grid_cols(if wide { 3 } else { 2 })
            .gap_2()
            .pt_1()
            .children(item.metrics.iter().map(|metric| {
                div()
                    .p_2p5()
                    .rounded(theme.rounded_lg())
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .text_size(px(10.))
                            .font_family(theme.font_mono.clone())
                            .text_color(theme.text_subtle)
                            .child(metric.label.to_uppercase()),
                    )
                    // The value is an inline `<span>`: it sits on the box's own 16px/24px line, its baseline on the 16px
                    // text's.
                    .child(
                        div().h_6().pt(px(5.25)).child(
                            div()
                                .tw_text_xs()
                                .font_family(theme.font_mono.clone())
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_primary)
                                .child(metric.value.clone()),
                        ),
                    )
            }))
    });

    let author = item.author.clone().map(|author| {
        div()
            .flex()
            .items_center()
            .gap_1p5()
            .child(div().size_1p5().rounded_full().bg(hex(0x6b6b6b)))
            .child(div().text_color(theme.text_secondary).child(author.name))
            .children(
                author
                    .role
                    .map(|role| div().text_color(theme.text_subtle).child(format!("({role})"))),
            )
    });

    let commit = item.commit_hash.clone().map(|hash| {
        let group = format!("timeline-commit-{}", item.id);
        let short: String = hash.chars().take(7).collect();
        let state = state.clone();
        let focus = keyed_focus(window, cx, item_key(id, "commit-focus", &item.id), true);
        let focus_visible = is_focus_visible(&focus, window, cx);
        div()
            .id(item_key(id, "commit", &item.id))
            .track_focus(&focus)
            // `focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-white`
            .children(focus_rings(
                focus_visible,
                theme.rounded(),
                1.,
                &[Ring::tailwind(1., hex(WHITE))],
            ))
            .group(group.clone())
            .flex()
            .items_center()
            .gap_1p5()
            .px_2()
            .py_1()
            .rounded(theme.rounded())
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .text_color(theme.text_secondary)
            .hover(|style| {
                style
                    .bg(theme.surface_raised)
                    .border_color(theme.border_hover)
                    .text_color(theme.text_primary)
            })
            .cursor_pointer()
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                cx.write_clipboard(
                    gpui::ClipboardKind::Standard,
                    gpui::ClipboardItem::new_string(hash.to_string()),
                );
                let target = state.clone();
                let task = window.spawn(cx, async move |cx| {
                    cx.background_executor().timer(Duration::from_secs(2)).await;
                    target.update(cx, |state, cx| {
                        state.copied = None;
                        cx.notify();
                    });
                });
                let hash = hash.clone();
                state.update(cx, |state, cx| {
                    state.copied = Some((hash, task));
                    cx.notify();
                });
            })
            .child(
                Icon::new(IconName::GitCommitHorizontal)
                    .size(px(12.))
                    .color(theme.text_secondary)
                    .group_hover_color(group, theme.text_primary),
            )
            .child(short)
            .child(if copied {
                Icon::new(IconName::CheckCheck).size(px(12.)).color(hex(WHITE))
            } else {
                Icon::new(IconName::Copy).size(px(12.)).color(theme.text_subtle)
            })
    });

    div()
        .pt_3()
        .mt_3()
        .border_t_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap_3()
        .children(item.description.clone().map(|description| {
            div()
                .tw_text_xs()
                .text_color(theme.text_secondary)
                .line_height(relative(1.625))
                .child(description)
        }))
        .children(metrics)
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .pt_2()
                .text_size(px(11.))
                .font_family(theme.font_mono.clone())
                .text_color(theme.text_subtle)
                .children(author)
                .children(commit),
        )
}

impl RenderOnce for InteractiveTimeline {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = self.id.clone();
        let first = self
            .default_selected_id
            .clone()
            .or_else(|| self.items.first().map(|item| item.id.clone()));
        let state = window.use_keyed_state(child_id(&id, "timeline"), cx, move |_, _| TimelineState {
            selected: first.clone(),
            expanded: first.into_iter().collect(),
            copied: None,
        });
        let (selected, expanded, copied) = {
            let state = state.read(cx);
            (
                state.selected.clone(),
                state.expanded.clone(),
                state.copied.as_ref().map(|(hash, _)| hash.clone()),
            )
        };
        let wide = window.viewport_size().width >= BREAKPOINT_SM;
        let filled = motion::animate_from(
            window,
            cx,
            child_id(&id, "progress"),
            0.,
            progress(&self.items),
            Spring::GENTLE,
        );

        let steps: Vec<AnyElement> = self
            .items
            .iter()
            .map(|item| {
                let open = expanded.contains(&item.id);
                let is_selected = selected.as_ref() == Some(&item.id);
                let group = format!("timeline-item-{}", item.id);
                let select = {
                    let state = state.clone();
                    let item = item.clone();
                    let on_select = self.on_item_select.clone();
                    let collapsible = self.collapsible;
                    move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                        state.update(cx, |state, cx| {
                            state.selected = Some(item.id.clone());
                            if collapsible {
                                if state.expanded.contains(&item.id) {
                                    state.expanded.retain(|id| id != &item.id);
                                } else {
                                    state.expanded.push(item.id.clone());
                                }
                            }
                            cx.notify();
                        });
                        if let Some(on_select) = &on_select {
                            on_select(&item, window, cx);
                        }
                    }
                };

                let turn = motion::animate(
                    window,
                    cx,
                    item_key(&id, "chevron", &item.id),
                    if open { std::f32::consts::PI } else { 0. },
                    Tween::ease_in_out(0.2),
                );
                // `AnimatePresence initial={false}`: a step open at first does not unfold.
                let shown = motion::animate(
                    window,
                    cx,
                    item_key(&id, "details", &item.id),
                    if open { 1. } else { 0. },
                    Spring::GENTLE,
                );
                let copied = copied
                    .as_ref()
                    .is_some_and(|hash| Some(hash) == item.commit_hash.as_ref());
                let more = (open || shown > 0.001).then(|| {
                    let content = details(item, &id, &state, copied, wide, window, cx);
                    auto_height(window, cx, item_key(&id, "height", &item.id), shown, content)
                        .opacity(shown.clamp(0., 1.))
                });

                let header = div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_2()
                                    .mb_1()
                                    .child(
                                        div()
                                            .map(|title| if wide { title.tw_text_sm() } else { title.tw_text_xs() })
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(theme.text_primary)
                                            .truncate()
                                            .child(TruncatedText::new(item.title.clone())),
                                    )
                                    .children(item.tag.clone().map(|tag| {
                                        div()
                                            .text_size(px(10.))
                                            .font_family(theme.font_mono.clone())
                                            .px_2()
                                            .py_0p5()
                                            .rounded(theme.rounded())
                                            .bg(theme.surface_raised)
                                            .border_1()
                                            .border_color(theme.border)
                                            .text_color(theme.text_secondary)
                                            .child(tag)
                                    }))
                                    .child(badge(item.status, &theme)),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .font_family(theme.font_mono.clone())
                                    .text_color(theme.text_subtle)
                                    .child(item.timestamp.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .flex_none()
                            .when(self.collapsible, |box_| {
                                box_.child(
                                    div().p_1().child(
                                        Icon::new(IconName::ChevronDown)
                                            .size(px(16.))
                                            .color(theme.text_subtle)
                                            .group_hover_color(group.clone(), theme.text_primary)
                                            .rotate(gpui::radians(turn)),
                                    ),
                                )
                            }),
                    );

                // `role="button" tabIndex={0}`: Enter and Space click it, as its `onKeyDown` does.
                let card_focus = keyed_focus(window, cx, item_key(&id, "card-focus", &item.id), true);
                let card_visible = is_focus_visible(&card_focus, window, cx);
                let node_focus = keyed_focus(window, cx, item_key(&id, "node-focus", &item.id), true);
                let node_visible = is_focus_visible(&node_focus, window, cx);
                let card = div()
                    .id(item_key(&id, "card", &item.id))
                    .track_focus(&card_focus)
                    .flex_1()
                    .min_w_0()
                    .rounded(theme.rounded_xl())
                    .border_1()
                    .cursor_pointer()
                    .overflow_hidden()
                    .p(if wide { px(16.) } else { px(14.) })
                    .map(|card| {
                        if is_selected {
                            card.bg(theme.surface_raised)
                                .border_color(theme.border_hover)
                                .tw_shadow_xs()
                        } else {
                            card.bg(theme.surface)
                                .border_color(theme.border)
                                .hover(|style| style.border_color(theme.border_hover).bg(theme.surface_raised))
                        }
                    })
                    // `focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--indicator-active)]`
                    .when(card_visible, |card| {
                        let mut shadows = vec![shadow(0., 0., 0., 2., theme.indicator_active)];
                        if is_selected {
                            shadows.extend(ShadowSize::Xs.shadows());
                        }
                        card.shadow(shadows)
                    })
                    .on_click(select.clone())
                    .child(header)
                    .children(more);

                div()
                    .id(item_key(&id, "step", &item.id))
                    .group(group)
                    .relative()
                    .flex()
                    .items_start()
                    .gap_4()
                    .child(
                        status_node(item, is_selected, node_visible, &id, &theme)
                            .id(item_key(&id, "node", &item.id))
                            .track_focus(&node_focus)
                            .cursor_pointer()
                            .on_click(select),
                    )
                    .child(card)
                    .into_any_element()
            })
            .collect();

        let blue = hex(BLUE);
        let mut root = div()
            .id(id)
            .w_full()
            .rounded(theme.rounded_xl())
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface)
            .p(if wide { px(20.) } else { px(14.) })
            .text_color(theme.text_primary);
        root.style().refine(&self.style);
        root.child(
            div()
                .relative()
                .child(
                    div()
                        .absolute()
                        .left(px(17.))
                        .top_6()
                        .bottom_6()
                        .w(px(2.))
                        .bg(theme.surface_hover),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(17.))
                        .top_6()
                        .w(px(2.))
                        .h(relative(filled.max(0.)))
                        .flex()
                        .flex_col()
                        // `from-[#3B82F6] via-[#3B82F6]/80 to-transparent`.
                        .child(div().w_full().h(relative(0.5)).bg(linear_gradient(
                            180.,
                            linear_color_stop(blue, 0.),
                            linear_color_stop(blue.opacity(0.8), 1.),
                        )))
                        .child(div().w_full().h(relative(0.5)).bg(linear_gradient(
                            180.,
                            linear_color_stop(blue.opacity(0.8), 0.),
                            linear_color_stop(blue.opacity(0.), 1.),
                        ))),
                )
                .child(
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .gap(if wide { px(16.) } else { px(12.) })
                        .children(steps),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_fills_to_the_last_step_done_or_under_way() {
        let step = |status| TimelineItem::new("id", "title", "now", status);
        let items = [
            step(TimelineStatus::Completed),
            step(TimelineStatus::InProgress),
            step(TimelineStatus::Pending),
            step(TimelineStatus::Pending),
        ];
        assert!((progress(&items) - 1. / 3.).abs() < 1e-6);
        assert_eq!(progress(&items[2..]), 0.);
        assert_eq!(progress(&items[..1]), 0.);
    }
}
