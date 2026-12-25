//! EasyUI's Recovery Ledger (<https://easyui.site/components/recovery-ledger>): a timeline of snapshots, each
//! revertible and unfolding into its diff.
//!
//! ## EasyUI との違い
//!
//! - An entry's details unfold to their measured height, where framer-motion animates to `height: auto`.
//! - `timestamp` takes text: a `Date` is formatted by the caller. `details.metadata` is not taken, as EasyUI does
//!   not draw it, nor `className`.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, App, ElementId, Entity, FontWeight, Hsla, IntoElement, ParentElement, Pixels,
    RenderOnce, Result, SharedString, Styled, Task, Window, div, prelude::*, px, relative, rgb, turns,
};

use crate::focus::{focus_ring, is_focus_visible, keyed_focus, outline_with_border};
use crate::icon::{Icon, IconName};
use crate::layout;
use crate::motion::{self, Spring, Transition, Tween};
use crate::pointer::Pointer;
use crate::showcase::child_id;
use crate::tailwind::TailwindShadow;
use crate::tailwind::TailwindText;
use crate::tailwind::{EMERALD_400, EMERALD_500, WHITE};
use crate::theme::{ActiveTheme, Theme};

/// What an entry unfolds into.
#[derive(Clone, Debug, Default)]
pub struct LedgerDetails {
    /// A diff, shown as written in a monospaced box.
    pub diff: Option<SharedString>,
    /// A line under the diff.
    pub preview: Option<SharedString>,
}

/// A snapshot of the ledger.
#[derive(Clone, Debug)]
pub struct LedgerEntry {
    /// The snapshot's id.
    pub id: SharedString,
    /// When it was taken, as written.
    pub timestamp: SharedString,
    /// What was done.
    pub action: SharedString,
    /// A line about it.
    pub description: SharedString,
    /// Who did it.
    pub author: Option<SharedString>,
    /// What it unfolds into.
    pub details: Option<LedgerDetails>,
    /// Whether it can be reverted to.
    pub restorable: bool,
}

impl LedgerEntry {
    /// The snapshot `id`, taken at `timestamp`, of `action`.
    pub fn new(
        id: impl Into<SharedString>,
        timestamp: impl Into<SharedString>,
        action: impl Into<SharedString>,
        description: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            timestamp: timestamp.into(),
            action: action.into(),
            description: description.into(),
            author: None,
            details: None,
            restorable: true,
        }
    }

    /// Who did it.
    pub fn author(mut self, author: impl Into<SharedString>) -> Self {
        self.author = Some(author.into());
        self
    }

    /// A diff to unfold into.
    pub fn diff(mut self, diff: impl Into<SharedString>) -> Self {
        self.details.get_or_insert_with(LedgerDetails::default).diff = Some(diff.into());
        self
    }

    /// A line to unfold into, under the diff.
    pub fn preview(mut self, preview: impl Into<SharedString>) -> Self {
        self.details.get_or_insert_with(LedgerDetails::default).preview = Some(preview.into());
        self
    }

    /// Whether it can be reverted to.
    pub fn restorable(mut self, restorable: bool) -> Self {
        self.restorable = restorable;
        self
    }
}

/// How the ledger is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum LedgerVariant {
    /// With a line joining the entries.
    #[default]
    Timeline,
    /// Without it.
    Compact,
}

type OnRestore = Rc<dyn Fn(&SharedString, &mut Window, &mut App) -> Task<Result<()>> + 'static>;
type OnSelect = Rc<dyn Fn(&SharedString, &mut Window, &mut App) + 'static>;

/// A ledger of snapshots, newest first: the current one marked, the others revertible, each unfolding into its diff.
///
/// ```no_run
/// use egpui::{LedgerEntry, RecoveryLedger};
/// # fn view() -> impl gpui::IntoElement {
/// RecoveryLedger::new("history", [LedgerEntry::new("v1", "Yesterday", "Initial release", "First version.")])
///     .current_entry_id("v1")
/// # }
/// ```
#[derive(IntoElement)]
pub struct RecoveryLedger {
    id: ElementId,
    entries: Vec<LedgerEntry>,
    current_entry_id: Option<SharedString>,
    on_restore: Option<OnRestore>,
    on_select: Option<OnSelect>,
    variant: LedgerVariant,
}

impl RecoveryLedger {
    /// A ledger of `entries`.
    pub fn new(id: impl Into<ElementId>, entries: impl IntoIterator<Item = LedgerEntry>) -> Self {
        Self {
            id: id.into(),
            entries: entries.into_iter().collect(),
            current_entry_id: None,
            on_restore: None,
            on_select: None,
            variant: LedgerVariant::Timeline,
        }
    }

    /// The entry in effect now.
    pub fn current_entry_id(mut self, id: impl Into<SharedString>) -> Self {
        self.current_entry_id = Some(id.into());
        self
    }

    /// Runs `handler` with the entry whose "Revert" is clicked; the entry shows a spinner until its task ends. Without
    /// it, there are no "Revert" buttons.
    pub fn on_restore(
        mut self,
        handler: impl Fn(&SharedString, &mut Window, &mut App) -> Task<Result<()>> + 'static,
    ) -> Self {
        self.on_restore = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` with the entry whose chevron is clicked.
    pub fn on_select(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    /// How the ledger is drawn.
    pub fn variant(mut self, variant: LedgerVariant) -> Self {
        self.variant = variant;
        self
    }
}

#[derive(Default)]
struct LedgerState {
    expanded: Option<SharedString>,
    restoring: Option<SharedString>,
    _restore: Option<Task<()>>,
}

#[derive(Default)]
struct Measured {
    height: Pixels,
}

impl RenderOnce for RecoveryLedger {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = self.id.clone();
        let state = window.use_keyed_state(id.clone(), cx, |_, _| LedgerState::default());
        let (expanded, restoring) = {
            let state = state.read(cx);
            (state.expanded.clone(), state.restoring.clone())
        };
        let entries: Vec<AnyElement> = self
            .entries
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                ledger_entry(
                    window,
                    cx,
                    &self,
                    &state,
                    index,
                    entry,
                    expanded.as_ref() == Some(&entry.id),
                    &restoring,
                    &theme,
                )
                .into_any_element()
            })
            .collect();
        div()
            .w_full()
            .rounded(theme.rounded_2xl())
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .overflow_hidden()
            .child(
                div()
                    .px_4()
                    .py_3()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.surface_raised)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(Icon::new(IconName::Clock).size(px(16.)).color(theme.text_subtle))
                            .child(
                                div()
                                    .tw_text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text_primary)
                                    .child("Recovery Ledger"),
                            )
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .font_family(theme.font_mono.clone())
                                    .text_color(theme.text_subtle)
                                    .bg(theme.surface_raised)
                                    .px_2()
                                    .py_0p5()
                                    .rounded_full()
                                    .border_1()
                                    .border_color(theme.border)
                                    .child(format!("{} snapshots", self.entries.len())),
                            ),
                    ),
            )
            .child(
                div()
                    .relative()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .when(self.variant == LedgerVariant::Timeline, |list| {
                        list.child(
                            div()
                                .absolute()
                                .top_6()
                                .bottom_6()
                                .left_7()
                                .w(px(2.))
                                .bg(theme.surface_hover),
                        )
                    })
                    .children(entries),
            )
    }
}

#[allow(clippy::too_many_arguments)]
fn ledger_entry(
    window: &mut Window,
    cx: &mut App,
    ledger: &RecoveryLedger,
    state: &Entity<LedgerState>,
    index: usize,
    entry: &LedgerEntry,
    is_expanded: bool,
    restoring: &Option<SharedString>,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let key = child_id(&ledger.id, entry.id.clone());
    let delay = index as f32 * 0.05;
    let rise = motion::animate_from(
        window,
        cx,
        child_id(&key, "y"),
        10.,
        0.,
        Transition::from(Spring::FRAMER_TRANSFORM).delay(delay),
    );
    let shown = motion::animate_from(
        window,
        cx,
        child_id(&key, "opacity"),
        0.,
        1.,
        Transition::from(Tween::FRAMER_DEFAULT).delay(delay),
    );
    let emerald = |value: u32| Hsla::from(rgb(value));
    let is_current = ledger.current_entry_id.as_ref() == Some(&entry.id);
    let is_restoring = restoring.as_ref() == Some(&entry.id);

    let pip_pointer = Pointer::new(window, cx, child_id(&key, "pip"));
    let pip_hover = motion::animate(
        window,
        cx,
        child_id(&key, "pip-hover"),
        if pip_pointer.hovered { 1. } else { 0. },
        Tween::TAILWIND,
    );
    let pip = div()
        .id(child_id(&key, "pip-dot"))
        .absolute()
        .left_0()
        .top_3()
        .size_4()
        .rounded_full()
        .border_2()
        .bg(theme.surface)
        .flex()
        .items_center()
        .justify_center()
        .border_color(if is_current {
            emerald(EMERALD_400)
        } else {
            motion::mix_css(theme.border, theme.border_hover, pip_hover)
        })
        .when(is_current, |pip| {
            pip.child(div().size_1p5().rounded_full().bg(emerald(EMERALD_400)))
        });
    let pip = pip_pointer.track(pip);

    let card_pointer = Pointer::new(window, cx, child_id(&key, "card"));
    let card_hover = motion::animate(
        window,
        cx,
        child_id(&key, "card-hover"),
        if card_pointer.hovered && !is_current && !is_expanded {
            1.
        } else {
            0.
        },
        Tween::TAILWIND,
    );
    let (card_bg, card_border) = if is_current {
        (theme.surface_raised, emerald(EMERALD_500).opacity(0.3))
    } else if is_expanded {
        (theme.surface_raised, theme.border_hover)
    } else {
        (
            motion::mix_css(theme.surface, theme.surface_raised, card_hover),
            motion::mix_css(theme.border, theme.border_hover, card_hover),
        )
    };

    let revert = (!is_current && entry.restorable && ledger.on_restore.is_some()).then(|| {
        let button = Pointer::new(window, cx, child_id(&key, "revert"));
        let hover = motion::animate(
            window,
            cx,
            child_id(&key, "revert-hover"),
            if button.hovered { 1. } else { 0. },
            Tween::TAILWIND,
        );
        let icon: AnyElement = if is_restoring {
            Icon::new(IconName::LoaderCircle)
                .size(px(12.))
                .color(motion::mix_css(theme.text_secondary, rgb(0x050505), hover))
                .with_animation(
                    child_id(&key, "spin"),
                    Animation::new(Duration::from_secs(1)).repeat(),
                    |icon, delta| icon.rotate(turns(delta)),
                )
                .into_any_element()
        } else {
            Icon::new(IconName::RotateCcw)
                .size(px(12.))
                .color(motion::mix_css(theme.text_secondary, rgb(0x050505), hover))
                .into_any_element()
        };
        let on_restore = ledger.on_restore.clone();
        let state = state.clone();
        let entry_id = entry.id.clone();
        // `disabled` while any entry restores: out of the tab order then.
        let busy = restoring.is_some();
        let focus = keyed_focus(window, cx, child_id(&key, "revert-focus"), true);
        let focus_shown = !busy && is_focus_visible(&focus, window, cx);
        let element = div()
            .id(child_id(&key, "revert-button"))
            .relative()
            .px_2p5()
            .py_1()
            .rounded(theme.rounded_lg())
            .text_size(px(10.))
            .font_weight(FontWeight::MEDIUM)
            .bg(motion::mix_css(theme.surface_raised, rgb(0xfafafa), hover))
            .text_color(motion::mix_css(theme.text_secondary, rgb(0x050505), hover))
            .border_1()
            .border_color(theme.border)
            .flex()
            .items_center()
            .gap_1()
            .map(|button| {
                if busy {
                    button.cursor_default()
                } else {
                    button.cursor_pointer().track_focus(&focus)
                }
            })
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                let Some(on_restore) = &on_restore else {
                    return;
                };
                if busy {
                    return;
                }
                let work = on_restore(&entry_id, window, cx);
                let weak = state.downgrade();
                let task = window.spawn(cx, async move |cx| {
                    work.await.ok();
                    cx.update(|_, cx| {
                        if let Some(state) = weak.upgrade() {
                            state.update(cx, |state, cx| {
                                state.restoring = None;
                                cx.notify();
                            });
                        }
                    })
                    .ok();
                });
                state.update(cx, |state, cx| {
                    state.restoring = Some(entry_id.clone());
                    state._restore = Some(task);
                    cx.notify();
                });
            })
            .child(icon)
            .child("Revert")
            // The page's `:focus-visible` outline.
            .when(focus_shown, |button| {
                button.child(outline_with_border(
                    theme.rounded_lg(),
                    1.,
                    2.,
                    2.,
                    theme.indicator_active,
                ))
            });
        button.track(element)
    });

    let chevron_pointer = Pointer::new(window, cx, child_id(&key, "chevron"));
    let chevron_focus = keyed_focus(window, cx, child_id(&key, "toggle-focus"), true);
    let chevron_focus_shown = is_focus_visible(&chevron_focus, window, cx);
    let turned = motion::animate(
        window,
        cx,
        child_id(&key, "turn"),
        if is_expanded { 180. } else { 0. },
        Spring::SNAPPY,
    );
    let toggle = {
        let state = state.clone();
        let on_select = ledger.on_select.clone();
        let entry_id = entry.id.clone();
        move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
            state.update(cx, |state, cx| {
                state.expanded = if state.expanded.as_ref() == Some(&entry_id) {
                    None
                } else {
                    Some(entry_id.clone())
                };
                cx.notify();
            });
            if let Some(on_select) = &on_select {
                on_select(&entry_id, window, cx);
            }
        }
    };
    let chevron = div()
        .id(child_id(&key, "toggle"))
        .relative()
        .p_1()
        .rounded(theme.rounded())
        .cursor_pointer()
        .track_focus(&chevron_focus)
        .on_click(toggle)
        .child(
            Icon::new(IconName::ChevronDown)
                .size(px(14.))
                .color(if chevron_pointer.hovered {
                    rgb(WHITE).into()
                } else {
                    theme.text_subtle
                })
                .rotate(gpui::Radians(turned.to_radians())),
        )
        // `focus-ring rounded`
        .when(chevron_focus_shown, |chevron| {
            chevron.child(focus_ring(theme.rounded(), theme.accent_ring))
        });
    let chevron = chevron_pointer.track(chevron);

    let details = details(window, cx, &key, entry, is_expanded, theme);

    let card = div()
        .id(child_id(&key, "card-box"))
        .relative()
        .p_3()
        .rounded(theme.rounded_xl())
        .border_1()
        .border_color(card_border)
        .bg(card_bg)
        .when(is_current, |card| card.tw_shadow_xs())
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .tw_text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text_primary)
                                        .child(entry.action.clone()),
                                )
                                .when(is_current, |row| {
                                    row.child(
                                        div()
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded(theme.rounded())
                                            .text_size(px(9.))
                                            .font_family(theme.font_mono.clone())
                                            .bg(emerald(EMERALD_500).opacity(0.1))
                                            .text_color(emerald(EMERALD_400))
                                            .border_1()
                                            .border_color(emerald(EMERALD_500).opacity(0.2))
                                            .child("Current Head"),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(theme.text_secondary)
                                .mt_0p5()
                                .line_height(relative(1.625))
                                .child(entry.description.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .text_size(px(10.))
                                .font_family(theme.font_mono.clone())
                                .text_color(theme.text_subtle)
                                .mt_2()
                                .child(entry.timestamp.clone())
                                .children(entry.author.clone().map(|author| {
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .child(Icon::new(IconName::User).size(px(10.)).color(theme.text_subtle))
                                        .child(author)
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap_1p5()
                        .children(revert)
                        .child(chevron),
                ),
        )
        .children(details);
    let card = card_pointer.track(card);

    div()
        .id(key)
        .relative()
        .top(px(rise))
        .opacity(shown.clamp(0., 1.))
        .pl_8()
        .child(pip)
        .child(card)
}

/// The diff and preview of an open entry, unfolding to their height.
fn details(
    window: &mut Window,
    cx: &mut App,
    key: &ElementId,
    entry: &LedgerEntry,
    is_expanded: bool,
    theme: &Theme,
) -> Option<gpui::Div> {
    let details = entry.details.clone()?;
    let shown = motion::presence(window, cx, child_id(key, "details"), is_expanded, Spring::SMOOTH)?;
    let measured = window.use_keyed_state(child_id(key, "measured"), cx, |_, _| Measured::default());
    let height = measured.read(cx).height;
    let measure = layout::write_bounds(&measured, |measured, bounds| {
        layout::set(&mut measured.height, bounds.size.height)
    });
    let content = div()
        .relative()
        .children(details.diff.map(|diff| {
            div()
                .p_2()
                .rounded(theme.rounded_lg())
                .bg(theme.bg)
                .border_1()
                .border_color(theme.border)
                .font_family(theme.font_mono.clone())
                .text_size(px(10.))
                .text_color(theme.text_secondary)
                .line_height(relative(1.625))
                .overflow_hidden()
                .children(diff.split('\n').map(|line| {
                    div().whitespace_nowrap().child(if line.is_empty() {
                        " ".to_string()
                    } else {
                        line.to_string()
                    })
                }))
        }))
        .children(details.preview.map(|preview| {
            div()
                .tw_text_xs()
                .text_color(theme.text_secondary)
                .mt_2()
                .child(preview)
        }))
        .child(measure);
    Some(
        div()
            .mt_3()
            .pt_2p5()
            .border_t_1()
            .border_color(theme.border)
            .overflow_hidden()
            .opacity(shown.clamp(0., 1.))
            // The panel's border and top padding stay while its content unfolds, as in a border-box of `height: 0`.
            .when(shown < 1., |panel| panel.h(px(11.) + height * shown.max(0.)))
            .child(content),
    )
}
