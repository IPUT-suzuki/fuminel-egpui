//! EasyUI's Expandable Data Row (<https://easyui.site/components/expandable-data-row>).
//!
//! ## EasyUI との違い
//!
//! - The table picks its wide or its narrow layout by the window's width (768px, Tailwind's `md`), as EasyUI's
//!   `md:` picks by the viewport's.
//! - A row's details unfold to their measured height, where framer-motion animates to `height: auto`.
//! - The labels' `tracking-wider` is drawn by `text::TrackedText`, which paints each glyph after the spacing of the
//!   characters before it: GPUI has no letter-spacing.
//! - `avatar` and `role` of a user are kept but not drawn, as in EasyUI.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, App, ClipboardItem, ElementId, FontWeight, Hsla, IntoElement, ParentElement,
    Pixels, RenderOnce, SharedString, Styled, Task, Window, div, prelude::*, px, relative, rgb,
};

use crate::focus::{focus_ring, is_focus_visible, keyed_focus, outline_with_border};
use crate::icon::{Icon, IconName};
use crate::layout;
use crate::motion::Tween;
use crate::motion::{self, Spring};
use crate::pointer::Pointer;
use crate::showcase::{child_id, pulse_opacity};
use crate::tailwind::TailwindText;
use crate::tailwind::{
    AMBER_400, AMBER_500, BREAKPOINT_MD, BREAKPOINT_SM, EMERALD_400, EMERALD_500, NEUTRAL_500, ROSE_400, ROSE_500,
    WHITE,
};
use crate::text;
use crate::theme::{ActiveTheme, Theme};
use crate::truncate::TruncatedText;

/// The state of a [`DataRowItem`]'s account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DataRowStatus {
    /// Green.
    Active,
    /// Amber.
    Pending,
    /// Rose.
    Churned,
    /// Gray.
    Paused,
}

/// The person a row is about.
#[derive(Clone, Debug)]
pub struct DataRowUser {
    /// The name, whose first two letters make the avatar.
    pub name: SharedString,
    /// The email, which the details can copy.
    pub email: SharedString,
    /// A picture's URL. EasyUI does not draw it.
    pub avatar: Option<SharedString>,
    /// The person's role. EasyUI does not draw it.
    pub role: Option<SharedString>,
}

/// The account details of a row.
#[derive(Clone, Debug, Default)]
pub struct DataRowMetadata {
    /// The plan, or `Standard`.
    pub plan: Option<SharedString>,
    /// Sessions. EasyUI does not draw them.
    pub sessions: Option<u32>,
    /// When the account was last active, or `Recently`.
    pub last_active: Option<SharedString>,
    /// How the account pays, or `Card`.
    pub billing_method: Option<SharedString>,
    /// Where the account is, or `Unknown`.
    pub location: Option<SharedString>,
}

/// Something the account did, and when.
#[derive(Clone, Debug)]
pub struct DataRowActivity {
    /// What it did.
    pub action: SharedString,
    /// When, as written (`2 hours ago`).
    pub timestamp: SharedString,
}

/// A row of the table.
#[derive(Clone, Debug)]
pub struct DataRowItem {
    /// The row's id.
    pub id: SharedString,
    /// The person.
    pub user: DataRowUser,
    /// The account's state.
    pub status: DataRowStatus,
    /// The revenue, as written (`$4,280`).
    pub revenue: SharedString,
    /// When the account was added, as written.
    pub date: SharedString,
    /// The account's details.
    pub metadata: Option<DataRowMetadata>,
    /// What the account did lately.
    pub recent_activity: Vec<DataRowActivity>,
}

/// EasyUI's four example rows, which the table shows when given none.
pub fn default_items() -> Vec<DataRowItem> {
    fn item(
        id: &'static str,
        (name, email, role): (&'static str, &'static str, &'static str),
        status: DataRowStatus,
        revenue: &'static str,
        date: &'static str,
        (plan, sessions, last_active, billing_method, location): (
            &'static str,
            u32,
            &'static str,
            &'static str,
            &'static str,
        ),
        activity: &[(&'static str, &'static str)],
    ) -> DataRowItem {
        DataRowItem {
            id: id.into(),
            user: DataRowUser {
                name: name.into(),
                email: email.into(),
                avatar: None,
                role: Some(role.into()),
            },
            status,
            revenue: revenue.into(),
            date: date.into(),
            metadata: Some(DataRowMetadata {
                plan: Some(plan.into()),
                sessions: Some(sessions),
                last_active: Some(last_active.into()),
                billing_method: Some(billing_method.into()),
                location: Some(location.into()),
            }),
            recent_activity: activity
                .iter()
                .map(|(action, timestamp)| DataRowActivity {
                    action: (*action).into(),
                    timestamp: (*timestamp).into(),
                })
                .collect(),
        }
    }
    vec![
        item(
            "usr_01",
            ("Sarah Connor", "sarah.c@cyberdyne.io", "Lead Architect"),
            DataRowStatus::Active,
            "$4,280",
            "Oct 24, 2026",
            ("Enterprise Plus", 482, "12m ago", "Visa •••• 8841", "San Francisco, CA"),
            &[
                ("Upgraded team seat quota to 50 members", "2 hours ago"),
                ("Generated production API key for US-East cluster", "Yesterday"),
                ("Completed SAML SSO authentication setup", "3 days ago"),
            ],
        ),
        item(
            "usr_02",
            ("Marcus Vance", "marcus@hyperion.tech", "VP Engineering"),
            DataRowStatus::Pending,
            "$1,950",
            "Oct 22, 2026",
            ("Growth Pro", 124, "2h ago", "Mastercard •••• 1092", "London, UK"),
            &[
                ("Requested custom SOC2 compliance report", "4 hours ago"),
                ("Added 4 new engineers to developer workspace", "2 days ago"),
            ],
        ),
        item(
            "usr_03",
            ("Elena Rostova", "elena@solaris.design", "Principal Designer"),
            DataRowStatus::Active,
            "$3,400",
            "Oct 19, 2026",
            ("Design Scale", 890, "Just now", "Apple Pay", "Berlin, DE"),
            &[
                ("Exported component token dictionary (JSON)", "10m ago"),
                ("Created 8 new shared motion templates", "Yesterday"),
            ],
        ),
        item(
            "usr_04",
            ("Alex Chen", "alex@quantum-ops.co", "DevOps Lead"),
            DataRowStatus::Paused,
            "$850",
            "Oct 14, 2026",
            ("Starter Team", 42, "5d ago", "Invoice (Net-30)", "Toronto, CA"),
            &[("Paused subscription renewal pending budget review", "5 days ago")],
        ),
    ]
}

type ButtonAction = Box<dyn Fn(&mut Window, &mut App)>;
type RowAction = Rc<dyn Fn(&str, &DataRowItem, &mut Window, &mut App) + 'static>;

/// A table of accounts whose rows unfold into their details: the account, its recent activity, and actions.
///
/// ```no_run
/// use egpui::ExpandableDataRow;
/// # fn view() -> impl gpui::IntoElement {
/// ExpandableDataRow::new("accounts").allow_multiple(true)
/// # }
/// ```
#[derive(IntoElement)]
pub struct ExpandableDataRow {
    id: ElementId,
    items: Vec<DataRowItem>,
    allow_multiple: bool,
    default_expanded_ids: Vec<SharedString>,
    is_loading: bool,
    on_row_action: Option<RowAction>,
}

impl ExpandableDataRow {
    /// EasyUI's example rows, the first one open. `id` keeps which rows are open between frames.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            items: default_items(),
            allow_multiple: false,
            default_expanded_ids: vec!["usr_01".into()],
            is_loading: false,
            on_row_action: None,
        }
    }

    /// The rows.
    pub fn items(mut self, items: impl IntoIterator<Item = DataRowItem>) -> Self {
        self.items = items.into_iter().collect();
        self
    }

    /// Lets more than one row be open at once.
    pub fn allow_multiple(mut self, allow_multiple: bool) -> Self {
        self.allow_multiple = allow_multiple;
        self
    }

    /// The rows open at first.
    pub fn default_expanded_ids(mut self, ids: impl IntoIterator<Item = impl Into<SharedString>>) -> Self {
        self.default_expanded_ids = ids.into_iter().map(Into::into).collect();
        self
    }

    /// Shows three pulsing bars in place of the rows.
    pub fn is_loading(mut self, is_loading: bool) -> Self {
        self.is_loading = is_loading;
        self
    }

    /// Runs `handler` with `manage-billing` or `view-profile` and the row when those buttons are clicked.
    pub fn on_row_action(mut self, handler: impl Fn(&str, &DataRowItem, &mut Window, &mut App) + 'static) -> Self {
        self.on_row_action = Some(Rc::new(handler));
        self
    }
}

struct TableState {
    expanded: Vec<SharedString>,
    copied: Option<SharedString>,
    _reset_copied: Option<Task<()>>,
}

#[derive(Default)]
struct Measured {
    height: Pixels,
}

impl RenderOnce for ExpandableDataRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        if self.is_loading {
            return div()
                .w_full()
                .rounded(theme.rounded_xl())
                .border_1()
                .border_color(theme.border)
                .bg(theme.surface)
                .p_4()
                .flex()
                .flex_col()
                .gap_3()
                .children((0..3).map(|index| {
                    div()
                        .h_12()
                        .rounded(theme.rounded_lg())
                        .bg(theme.surface_raised)
                        .with_animation(index, Animation::new(Duration::from_secs(2)).repeat(), |bar, delta| {
                            bar.opacity(pulse_opacity(delta))
                        })
                }))
                .into_any_element();
        }

        let defaults = self.default_expanded_ids.clone();
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| TableState {
            expanded: defaults,
            copied: None,
            _reset_copied: None,
        });
        let (expanded, copied) = {
            let state = state.read(cx);
            (state.expanded.clone(), state.copied.clone())
        };
        let wide = window.viewport_size().width >= BREAKPOINT_MD;
        let small = window.viewport_size().width < BREAKPOINT_SM;
        let allow_multiple = self.allow_multiple;

        let rows: Vec<AnyElement> = self
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let key = child_id(&self.id, item.id.clone());
                let is_expanded = expanded.contains(&item.id);
                let pointer = Pointer::new(window, cx, child_id(&key, "pointer"));
                let hovered = motion::animate(
                    window,
                    cx,
                    child_id(&key, "hovered"),
                    if pointer.hovered { 1. } else { 0. },
                    Tween::TAILWIND,
                );
                let rotation = motion::animate(
                    window,
                    cx,
                    child_id(&key, "chevron"),
                    if is_expanded { 90. } else { 0. },
                    Spring::SNAPPY,
                );
                // `AnimatePresence initial={false}`: a row open at first is drawn open, without unfolding.
                let unfolded = motion::animate(
                    window,
                    cx,
                    child_id(&key, "unfolded"),
                    if is_expanded { 1. } else { 0. },
                    Spring::GENTLE,
                );
                let toggle = {
                    let state = state.clone();
                    let id = item.id.clone();
                    move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                        state.update(cx, |state, cx| {
                            let open = state.expanded.contains(&id);
                            if allow_multiple {
                                if open {
                                    state.expanded.retain(|other| *other != id);
                                } else {
                                    state.expanded.push(id.clone());
                                }
                            } else {
                                state.expanded = if open { Vec::new() } else { vec![id.clone()] };
                            }
                            cx.notify();
                        })
                    }
                };
                let header_focus = keyed_focus(window, cx, child_id(&key, "toggle-focus"), true);
                let header_focus_shown = is_focus_visible(&header_focus, window, cx);
                let header = div()
                    .id(child_id(&key, "toggle"))
                    .relative()
                    .w_full()
                    .map(|header| {
                        if small {
                            header.p(px(14.))
                        } else {
                            header.px_5().py(px(14.))
                        }
                    })
                    .cursor_pointer()
                    .track_focus(&header_focus)
                    .on_click(toggle)
                    .child(if wide {
                        wide_row(window, cx, &key, item, is_expanded, rotation, &theme).into_any_element()
                    } else {
                        narrow_row(item, rotation, &theme).into_any_element()
                    })
                    // `focus-ring`: the table's `overflow-hidden` cuts off its sides.
                    .when(header_focus_shown, |header| {
                        header.child(focus_ring(px(0.), theme.accent_ring))
                    });
                let details = (is_expanded || unfolded != 0.).then(|| {
                    let measured = window.use_keyed_state(child_id(&key, "measured"), cx, |_, _| Measured::default());
                    let height = measured.read(cx).height;
                    let content = details(
                        window,
                        cx,
                        &key,
                        item,
                        copied.as_ref() == Some(&item.id),
                        &state,
                        self.on_row_action.clone(),
                        wide,
                        small,
                        &theme,
                    );
                    let measure = layout::write_bounds(&measured, |measured, bounds| {
                        layout::set(&mut measured.height, bounds.size.height)
                    });
                    div()
                        .overflow_hidden()
                        .bg(theme.surface_raised.opacity(0.4))
                        .border_t_1()
                        .border_color(theme.border)
                        .opacity(unfolded.clamp(0., 1.))
                        .when(unfolded != 1., |panel| panel.h(height * unfolded.max(0.)))
                        .child(div().relative().child(content).child(measure))
                });
                let ground = motion::mix_css(
                    theme.surface_raised.opacity(0.),
                    theme.surface_raised.opacity(0.6),
                    hovered,
                );
                let row = div()
                    .id(key.clone())
                    .relative()
                    .bg(ground)
                    .when(index > 0, |row| row.border_t_1().border_color(rgb(0x1f1f1f)))
                    .child(header)
                    .children(details);
                pointer.track(row).into_any_element()
            })
            .collect();

        div()
            .w_full()
            .rounded(theme.rounded_xl())
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface)
            .overflow_hidden()
            .font_family(theme.font_sans.clone())
            .when(wide, |table| {
                let cell = |span: u16, label: &'static str| div().col_span(span).child(label);
                table.child(
                    div()
                        .grid()
                        .grid_cols(12)
                        .gap_4()
                        .px_5()
                        .py_3()
                        .border_b_1()
                        .border_color(theme.border)
                        .text_size(px(11.))
                        .font_family(theme.font_mono.clone())
                        .text_color(theme.text_subtle)
                        .bg(theme.surface_raised)
                        .child(cell(5, "User & Account"))
                        .child(cell(2, "Status"))
                        .child(cell(2, "Revenue"))
                        .child(cell(2, "Date Added"))
                        // `text-right`: the label is wider than its column, and CSS starts a line that overflows its
                        // box at the box's start, whatever its alignment, without breaking the word.
                        .child(cell(1, "Details").whitespace_nowrap()),
                )
            })
            .child(div().children(rows))
            .into_any_element()
    }
}

/// The first two letters of a name, in capitals.
pub fn initials(name: &str) -> String {
    name.chars().take(2).collect::<String>().to_uppercase()
}

fn status_badge(status: DataRowStatus, theme: &Theme) -> impl IntoElement {
    let tinted = |base: u32| Hsla::from(rgb(base));
    let (label, bg, text, border, dot): (&str, Hsla, Hsla, Hsla, Hsla) = match status {
        DataRowStatus::Active => (
            "Active",
            tinted(EMERALD_500).opacity(0.1),
            tinted(EMERALD_400),
            tinted(EMERALD_500).opacity(0.2),
            tinted(EMERALD_400),
        ),
        DataRowStatus::Pending => (
            "Pending",
            tinted(AMBER_500).opacity(0.1),
            tinted(AMBER_400),
            tinted(AMBER_500).opacity(0.2),
            tinted(AMBER_400),
        ),
        DataRowStatus::Paused => (
            "Paused",
            tinted(NEUTRAL_500).opacity(0.1),
            theme.text_secondary,
            tinted(NEUTRAL_500).opacity(0.2),
            tinted(0x808080),
        ),
        DataRowStatus::Churned => (
            "Churned",
            tinted(ROSE_500).opacity(0.1),
            tinted(ROSE_400),
            tinted(ROSE_500).opacity(0.2),
            tinted(ROSE_400),
        ),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_1p5()
        .px_2()
        .py_0p5()
        .rounded_full()
        .bg(bg)
        .text_color(text)
        .text_size(px(10.))
        .font_family(theme.font_mono.clone())
        .border_1()
        .border_color(border)
        .child(div().size_1().rounded_full().bg(dot))
        .child(label)
}

fn avatar(name: &str, size: Pixels, text: Pixels, theme: &Theme) -> impl IntoElement {
    div()
        .flex_none()
        .size(size)
        .rounded_full()
        .bg(theme.surface_raised)
        .border_1()
        .border_color(theme.border)
        .flex()
        .items_center()
        .justify_center()
        .text_size(text)
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text_primary)
        .child(initials(name))
}

/// A row on a wide window: twelve columns.
fn wide_row(
    window: &mut Window,
    cx: &mut App,
    key: &ElementId,
    item: &DataRowItem,
    is_expanded: bool,
    rotation: f32,
    theme: &Theme,
) -> impl IntoElement {
    let view = Pointer::new(window, cx, child_id(key, "view"));
    let view_label = div()
        .id(child_id(key, "view"))
        .relative()
        .text_size(px(11.))
        .font_family(theme.font_mono.clone())
        .text_color(if view.hovered {
            rgb(WHITE).into()
        } else {
            theme.text_subtle
        })
        .child(if is_expanded { "Hide" } else { "View" });
    div()
        .grid()
        .grid_cols(12)
        .gap_4()
        .items_center()
        .child(
            div()
                .col_span(5)
                .flex()
                .items_center()
                .gap_3()
                .min_w_0()
                .child(
                    Icon::new(IconName::ChevronRight)
                        .size(px(14.))
                        .color(theme.text_subtle)
                        .rotate(gpui::Radians(rotation.to_radians())),
                )
                .child(avatar(&item.user.name, px(28.), px(11.), theme))
                .child(
                    div()
                        .min_w_0()
                        .child(
                            div()
                                .tw_text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_primary)
                                .truncate()
                                .child(TruncatedText::new(item.user.name.clone())),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(theme.text_subtle)
                                .truncate()
                                .font_family(theme.font_mono.clone())
                                .child(TruncatedText::new(item.user.email.clone())),
                        ),
                ),
        )
        .child(div().col_span(2).flex().child(status_badge(item.status, theme)))
        .child(
            div()
                .col_span(2)
                .tw_text_xs()
                .font_family(theme.font_mono.clone())
                .text_color(theme.text_primary)
                .font_weight(FontWeight::MEDIUM)
                .child(item.revenue.clone()),
        )
        .child(
            div()
                .col_span(2)
                .tw_text_xs()
                .font_family(theme.font_mono.clone())
                .text_color(theme.text_subtle)
                .child(item.date.clone()),
        )
        .child(div().col_span(1).flex().justify_end().child(view.track(view_label)))
}

/// A row on a narrow window: the avatar, the name and status, and the revenue and email under them.
fn narrow_row(item: &DataRowItem, rotation: f32, theme: &Theme) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2p5()
                .min_w_0()
                .child(avatar(&item.user.name, px(32.), px(12.), theme))
                .child(
                    div()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .tw_text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text_primary)
                                        .truncate()
                                        .child(TruncatedText::new(item.user.name.clone())),
                                )
                                .child(status_badge(item.status, theme)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .mt_0p5()
                                .text_size(px(11.))
                                .font_family(theme.font_mono.clone())
                                .text_color(theme.text_subtle)
                                .child(
                                    div()
                                        .text_color(theme.text_primary)
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(item.revenue.clone()),
                                )
                                .child("·")
                                .child(div().truncate().child(TruncatedText::new(item.user.email.clone()))),
                        ),
                ),
        )
        .child(
            div().flex_none().p_1().child(
                Icon::new(IconName::ChevronRight)
                    .size(px(16.))
                    .color(theme.text_subtle)
                    .rotate(gpui::Radians(rotation.to_radians())),
            ),
        )
}

/// A label over a part of the details: 10px, capitals, spaced apart.
fn section_label(text: &str, theme: &Theme) -> impl IntoElement {
    text::tracked(&text.to_uppercase(), 10., 0.05)
        .text_size(px(10.))
        .font_family(theme.font_mono.clone())
        .text_color(theme.text_subtle)
}

/// The details of an open row: its account, its recent activity, and its actions.
#[allow(clippy::too_many_arguments)]
fn details(
    window: &mut Window,
    cx: &mut App,
    key: &ElementId,
    item: &DataRowItem,
    copied: bool,
    state: &gpui::Entity<TableState>,
    on_row_action: Option<RowAction>,
    wide: bool,
    small: bool,
    theme: &Theme,
) -> impl IntoElement {
    let metadata = item.metadata.clone().unwrap_or_default();
    let pair = |label: &'static str, value: SharedString, primary: bool, mono: bool| {
        div()
            .flex()
            .items_center()
            .justify_between()
            .py_1()
            .border_b_1()
            .border_color(theme.border.opacity(0.6))
            .child(div().text_color(theme.text_subtle).child(label))
            .child(
                div()
                    .text_color(if primary {
                        theme.text_primary
                    } else {
                        theme.text_secondary
                    })
                    .when(primary, |value| value.font_weight(FontWeight::MEDIUM))
                    .when(mono, |value| {
                        value.font_family(theme.font_mono.clone()).text_size(px(11.))
                    })
                    .child(value),
            )
    };
    let account = div()
        .flex()
        .flex_col()
        .gap_3()
        .child(section_label("Account Metadata", theme))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .tw_text_xs()
                .child(pair(
                    "Plan Tier",
                    metadata.plan.unwrap_or("Standard".into()),
                    true,
                    false,
                ))
                .child(pair(
                    "Location",
                    metadata.location.unwrap_or("Unknown".into()),
                    false,
                    false,
                ))
                .child(pair(
                    "Payment Method",
                    metadata.billing_method.unwrap_or("Card".into()),
                    false,
                    true,
                ))
                .child(pair(
                    "Last Active",
                    metadata.last_active.unwrap_or("Recently".into()),
                    false,
                    true,
                )),
        );

    let activity = div()
        .flex()
        .flex_col()
        .gap_3()
        .child(section_label("Recent Activity", theme))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2p5()
                .children(item.recent_activity.iter().map(|entry| {
                    div()
                        .flex()
                        .items_start()
                        .gap_2p5()
                        .tw_text_xs()
                        .child(div().flex_none().size_1p5().mt_1p5().rounded_full().bg(rgb(0x6b6b6b)))
                        .child(
                            div()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap_0p5()
                                .child(
                                    div()
                                        .text_color(theme.text_primary)
                                        .text_size(px(11.))
                                        .line_height(relative(1.625))
                                        .child(entry.action.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.))
                                        .font_family(theme.font_mono.clone())
                                        .text_color(theme.text_subtle)
                                        .child(entry.timestamp.clone()),
                                ),
                        )
                })),
        );

    let copy = {
        let state = state.clone();
        let email = item.user.email.clone();
        let id = item.id.clone();
        move |cx: &mut App| {
            cx.write_clipboard(
                gpui::ClipboardKind::Standard,
                ClipboardItem::new_string(email.to_string()),
            );
            state.update(cx, |state, cx| {
                state.copied = Some(id.clone());
                // EasyUI's timeout clears the copied mark 2s later.
                state._reset_copied = Some(cx.spawn(async move |state, cx| {
                    cx.background_executor().timer(Duration::from_secs(2)).await;
                    state
                        .update(cx, |state, cx| {
                            state.copied = None;
                            cx.notify();
                        })
                        .ok();
                }));
                cx.notify();
            });
        }
    };
    let row_action = |action: &'static str| {
        let on_row_action = on_row_action.clone();
        let item = item.clone();
        move |window: &mut Window, cx: &mut App| {
            if let Some(on_row_action) = &on_row_action {
                on_row_action(action, &item, window, cx);
            }
        }
    };
    let mut action_button =
        |name: &'static str, label: &'static str, icon: IconName, icon_color: Hsla, run: ButtonAction| {
            let button_key = child_id(key, name);
            let pointer = Pointer::new(window, cx, child_id(&button_key, "pointer"));
            let focus = keyed_focus(window, cx, child_id(&button_key, "focus"), true);
            let focus_shown = is_focus_visible(&focus, window, cx);
            // `transition-colors`
            let hovered = motion::animate(
                window,
                cx,
                child_id(&button_key, "hover"),
                if pointer.hovered { 1. } else { 0. },
                Tween::TAILWIND,
            );
            let button = div()
                .id(button_key)
                .relative()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .px_2p5()
                .py_1p5()
                .rounded(theme.rounded_lg())
                .bg(motion::mix_css(theme.surface_raised, rgb(0x171717), hovered))
                .border_1()
                .border_color(theme.border)
                .tw_text_xs()
                .text_color(motion::mix_css(theme.text_secondary, theme.text_primary, hovered))
                .cursor_pointer()
                .track_focus(&focus)
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    run(window, cx);
                })
                .child(label)
                .child(Icon::new(icon).size(px(12.)).color(icon_color))
                // `focus-ring`
                .when(focus_shown, |button| {
                    button.child(outline_with_border(theme.rounded_lg(), 1., 1., 1., theme.accent_ring))
                });
            pointer.track(button)
        };
    let (copy_icon, copy_color) = if copied {
        (IconName::Check, Hsla::from(rgb(EMERALD_400)))
    } else {
        (IconName::Copy, theme.text_subtle)
    };
    let buttons = [
        action_button(
            "copy",
            "Copy Email",
            copy_icon,
            copy_color,
            Box::new(move |_, cx| copy(cx)),
        ),
        action_button(
            "billing",
            "Manage Billing",
            IconName::CreditCard,
            theme.text_subtle,
            Box::new(row_action("manage-billing")),
        ),
        action_button(
            "profile",
            "User Profile",
            IconName::ArrowUpRight,
            theme.text_subtle,
            Box::new(row_action("view-profile")),
        ),
    ];
    let actions = div()
        .flex()
        .flex_col()
        .justify_between()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(section_label("Actions", theme))
                .child(div().flex().flex_col().gap_1p5().children(buttons)),
        )
        .child(
            div()
                .text_size(px(10.))
                .font_family(theme.font_mono.clone())
                .text_color(theme.text_subtle)
                .pt_2()
                .border_t_1()
                .border_color(theme.border.opacity(0.6))
                .child(format!("Ref: {}", item.id)),
        );

    let grid = if wide {
        div()
            .grid()
            .grid_cols(12)
            .gap_8()
            .child(account.col_span(5))
            .child(activity.col_span(4))
            .child(actions.col_span(3))
    } else {
        div()
            .flex()
            .flex_col()
            .gap_6()
            .child(account)
            .child(activity)
            .child(actions)
    };
    div()
        .map(|panel| if small { panel.p_4() } else { panel.p_5().pl_12() })
        .flex()
        .flex_col()
        .gap_5()
        .child(grid)
}

#[cfg(test)]
mod tests {
    use super::initials;

    #[test]
    fn takes_the_first_two_letters_in_capitals() {
        assert_eq!(initials("Sarah Connor"), "SA");
        assert_eq!(initials("é"), "É");
    }
}
