//! EasyUI's Sidebar (<https://easyui.site/components/sidebar>).
//!
//! ## EasyUI との違い
//!
//! - 項目の `icon`（ReactNode）は [`IconName`] で受け、項目の文字の色で 18px に描く。
//! - `header`・`footer` は、畳まれているかを受け取って要素を返す関数で受ける（`useSidebar` の代わり）。EasyUI は、
//!   畳まれているとき `header` の 2 つ目からの子を CSS で隠すが、GPUI では子を選んで隠せないので、関数の側で出し分ける。
//! - `className` は [`Styled`] で受け、広い画面の `aside` に足す。
//! - `md:`（768px）は、ウィンドウの幅で分ける。
//! - 今の項目の背景・子の点（`layoutId`）と hover の背景は、項目の位置を毎フレーム測って動かす。hover の背景は、
//!   hover したときの位置ではなく、その項目の今の位置へ動く。
//! - 狭い画面の引き出しを左へドラッグして閉じる動き（framer-motion の `drag`）は、マウスの位置を追って写す（3px 動いて
//!   から追い、`dragElastic` 0.5 で半分だけ動き、離したときに 80px より左か 400px/s より速く左へ動いていれば閉じ、
//!   そうでなければ spring 200/40 で戻る）。開いている間に背景のスクロールを止める動き（`body` の `overflow: hidden`）と、
//!   `backdrop-blur-[2px]` は無い。引き出しはウィンドウの最後に描くので、Tab で引き出しの項目へ移る順も、ページの
//!   ほかの要素の後になる（EasyUI は `aside` のすぐ後）。
//! - ⌘B / Ctrl+B と Esc は、フォーカスの場所によらず受け取る（GPUI の `observe_keystrokes`）。
//! - `aria-*` は無い。`tabular-nums` は `SidebarMetrics` の `tabular_nums` で付けられる（既定では付けない）。
//!
//! ## 選択肢（Gasho.GPUI のサイドバーのために足したもの。既定は EasyUI のまま）
//!
//! - [`Sidebar::colors`]・[`Sidebar::metrics`]・[`Sidebar::selectors`]・[`Sidebar::animated`]: 色・大きさと動き方・窓の試験が探す名前・動きを止める指定。
//! - [`SidebarSection::pinned`]: 一覧がスクロールしても上に残る区画。残る部分と一覧のそれぞれに、hover の背景と今の項目の背景が滑る。
//!   [`SidebarMetrics::scroll_edge`] で、一覧が残る部分の下へスクロールされている間、線と影が落ちる。
//! - [`SidebarSection::content`]: 呼ぶ側が行を並べる所。行は [`SidebarRow`] で作り、項目と同じく背景が滑る。
//! - [`Sidebar::tip_face`]・[`Sidebar::toggle_icon`]・[`Sidebar::chevron_icon`]・[`SidebarItem::icon_with`]: 呼ぶ側の要素で置き換える所。
//! - [`Sidebar::width_follows`] は、幅を端のドラッグで変えている間、幅がばねを通さずに付いてくる指定。
//! - [`Sidebar::scroll_handle`]: 一覧の `ScrollHandle` を呼ぶ側が持つ。
//! - `SidebarMetrics` の `tip_slide`: tooltip が出るときの 4px の動きを、透明度と別の曲線にする。
//! - `SidebarMetrics` の `drawer_closes_on_press`: 引き出しの背景を、押した瞬間に閉じる（既定は、押して離したときに閉じる）。
//! - `SidebarMetrics` の `tabular_nums`: 数の印の数字を同じ幅にする（OpenType の `tnum`）。
//!
//! EasyUI との違い（下の選択肢で変えたときも残るもの）:
//!
//! - 呼ぶ側の行（[`SidebarRow`]）へ滑る hover の背景・今の項目の背景・tooltip は、行が前のフレームに測られた場所へ向かう。行が動いた最初のフレームは 1 フレーム遅れる。

use std::collections::HashSet;
use std::rc::Rc;
use web_time::Instant;

use gpui::{
    Anchor, AnyElement, App, ClickEvent, ElementId, Entity, FontWeight, HoverListenerMode, Hsla, IntoElement,
    MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Refineable, RenderOnce, ScrollHandle,
    SharedString, StyleRefinement, Styled, Window, anchored, deferred, div, point, prelude::*, px, rgb,
};

use crate::focus::{self, keyed_focus};
use crate::icon::{Icon, IconName};
use crate::layout::{Slots, glide as slot_glide, slot_probe, use_slots};
use crate::motion::{self, Easing, Spring, Transition, Tween};
use crate::nav_layout::{fixed, key, key_n, on_window_key};
use crate::pointer::{self, Hover};
use crate::tailwind::TailwindShadow;
use crate::tailwind::TailwindText;
use crate::tailwind::{NEUTRAL_100, NEUTRAL_400, NEUTRAL_500, NEUTRAL_800, NEUTRAL_900};
use crate::theme::ActiveTheme;
use crate::truncate::TruncatedText;

mod options;
mod rows;

pub use options::{SidebarColors, SidebarLook, SidebarMetrics, SidebarPart, SidebarSelectors};
use rows::{Owner, glide};
pub use rows::{SidebarRow, SidebarRows};

fn hsla(color: u32) -> Hsla {
    rgb(color).into()
}

const SPRING: Spring = Spring::new(420., 36., 0.8);
const FADE: Tween = Tween::ease_in_out(0.15);
const LIST: Tween = Tween::new(0.22, Easing::CubicBezier(0.32, 0.72, 0., 1.));
const CHEVRON: Tween = Tween::tailwind(0.2);
const TIP: Tween = Tween::ease_in_out(0.12);
/// framer-motion's spring back to the drag constraints, with `dragElastic` and no momentum.
const SNAP_BACK: Spring = Spring::new(200., 40., 1.);
/// How far the list is scrolled before the part that stays casts its shadow on it, in px.
const SCROLLED: f32 = 2.;
/// How far below the part that stays its shadow reaches: 8 down, 12 in and 3σ of 8 out.
const SCROLLED_REACH: f32 = 24.;
/// The height of the box casting that shadow, whose top edge is too far up to cast any of it.
const SCROLLED_CASTER: f32 = 64.;
/// A transition that ends in the same frame: what motion becomes without [`Sidebar::animated`].
const NO_MOTION: Tween = Tween::tailwind(0.001);

type IconFn = Rc<dyn Fn(Pixels, Hsla) -> AnyElement + 'static>;
type ChevronFn = Rc<dyn Fn(Pixels, Hsla, f32) -> AnyElement + 'static>;
type TipFace = Rc<dyn Fn(&SharedString) -> AnyElement + 'static>;
type Edit<T> = Box<dyn Fn(&mut T)>;
type SectionContent = Rc<dyn Fn(&SidebarLook, &mut Window, &mut App) -> AnyElement + 'static>;

/// A link under a [`SidebarItem`].
#[derive(Clone)]
pub struct SidebarChild {
    id: SharedString,
    label: SharedString,
    badge: Option<SharedString>,
}

impl SidebarChild {
    /// A link labelled `label`, told apart by `id`.
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            badge: None,
        }
    }

    /// A count or tag after the label.
    pub fn badge(mut self, badge: impl ToString) -> Self {
        self.badge = Some(badge.to_string().into());
        self
    }
}

/// A link of a [`Sidebar`], or a group of links when it has children.
#[derive(Clone)]
pub struct SidebarItem {
    id: SharedString,
    label: SharedString,
    icon: Option<IconName>,
    icon_with: Option<IconFn>,
    badge: Option<SharedString>,
    tip: Option<SharedString>,
    children: Vec<SidebarChild>,
}

impl SidebarItem {
    /// A link labelled `label`, told apart by `id`.
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            icon_with: None,
            badge: None,
            tip: None,
            children: Vec::new(),
        }
    }

    /// The icon before the label, the only thing shown when the sidebar is collapsed.
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// The icon made by the caller, from its size (18px) and the color of the item's text now: for an icon of another
    /// icon set, which `egpui`'s [`IconName`] does not have. It is used in place of [`icon`](Self::icon).
    pub fn icon_with(mut self, icon: impl Fn(Pixels, Hsla) -> AnyElement + 'static) -> Self {
        self.icon_with = Some(Rc::new(icon));
        self
    }

    /// A count or tag after the label.
    pub fn badge(mut self, badge: impl ToString) -> Self {
        self.badge = Some(badge.to_string().into());
        self
    }

    /// What the tooltip tells while the sidebar is unfolded and the pointer is over the item. The tooltip of a folded
    /// sidebar tells the label, as EasyUI's.
    pub fn tip(mut self, tip: impl Into<SharedString>) -> Self {
        self.tip = Some(tip.into());
        self
    }

    /// The links it opens to, instead of being a link itself.
    pub fn children(mut self, children: impl IntoIterator<Item = SidebarChild>) -> Self {
        self.children = children.into_iter().collect();
        self
    }
}

/// A group of [`SidebarItem`]s, with a title above them.
#[derive(Clone)]
pub struct SidebarSection {
    title: Option<SharedString>,
    items: Vec<SidebarItem>,
    pinned: bool,
    content: Option<SectionContent>,
}

impl SidebarSection {
    /// A group of `items` without a title.
    pub fn new(items: impl IntoIterator<Item = SidebarItem>) -> Self {
        Self {
            title: None,
            items: items.into_iter().collect(),
            pinned: false,
            content: None,
        }
    }

    /// The title above the items (a line when the sidebar is collapsed).
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Whether the section stays above the others while they scroll (the pages of a sidebar over a long list).
    /// Pinned sections are drawn first, in their own part, and the other sections scroll under them.
    pub fn pinned(mut self, pinned: bool) -> Self {
        self.pinned = pinned;
        self
    }

    /// What the caller draws under the items: rows of its own ([`SidebarRow`]), made from the [`SidebarLook`] of the
    /// frame, with the window and the app (to read what the caller keeps, and to keep the state of a row of its own
    /// by `window.use_keyed_state`). It is made each frame the sidebar is drawn.
    pub fn content(mut self, content: impl Fn(&SidebarLook, &mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.content = Some(Rc::new(content));
        self
    }
}

type Handler<T> = Rc<dyn Fn(&T, &mut Window, &mut App) + 'static>;
type Slot = Box<dyn FnOnce(bool) -> AnyElement + 'static>;
type FootSlot = Box<dyn FnOnce(&SidebarLook, &mut Window, &mut App) -> AnyElement + 'static>;
type Action = Rc<dyn Fn(&mut Window, &mut App) + 'static>;
type Setter = Rc<dyn Fn(bool, &mut Window, &mut App) + 'static>;

/// A side navigation that collapses to its icons (⌘B), and becomes a drawer below 768px.
///
/// ```no_run
/// use egpui::{IconName, Sidebar, SidebarItem, SidebarSection};
/// # fn view() -> impl gpui::IntoElement {
/// Sidebar::new("sidebar")
///     .sections([SidebarSection::new([
///         SidebarItem::new("home", "Home").icon(IconName::LayoutGrid),
///         SidebarItem::new("inbox", "Inbox").icon(IconName::Mail).badge(4),
///     ])])
///     .active_id("home")
///     .on_active_change(|id, _, _| println!("open {id}"))
/// # }
/// ```
#[derive(IntoElement)]
pub struct Sidebar {
    id: ElementId,
    sections: Vec<SidebarSection>,
    active_id: SharedString,
    on_active_change: Option<Handler<SharedString>>,
    header: Option<Slot>,
    footer: Option<FootSlot>,
    collapsed: Option<bool>,
    default_collapsed: bool,
    on_collapsed_change: Option<Handler<bool>>,
    mobile_open: Option<bool>,
    on_mobile_open_change: Option<Handler<bool>>,
    colors: Option<Edit<SidebarColors>>,
    metrics: Option<Edit<SidebarMetrics>>,
    selectors: Option<Edit<SidebarSelectors>>,
    animated: bool,
    hover_enabled: bool,
    width_follows: bool,
    scroll: Option<ScrollHandle>,
    tip_face: Option<TipFace>,
    toggle_icon: Option<IconFn>,
    chevron_icon: Option<ChevronFn>,
    style: StyleRefinement,
}

impl Sidebar {
    /// An empty sidebar. `id` tells it apart from the other elements of its parent.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            sections: Vec::new(),
            active_id: SharedString::default(),
            on_active_change: None,
            header: None,
            footer: None,
            collapsed: None,
            default_collapsed: false,
            on_collapsed_change: None,
            mobile_open: None,
            on_mobile_open_change: None,
            colors: None,
            metrics: None,
            selectors: None,
            animated: true,
            hover_enabled: true,
            width_follows: false,
            scroll: None,
            tip_face: None,
            toggle_icon: None,
            chevron_icon: None,
            style: StyleRefinement::default(),
        }
    }

    /// The groups of links.
    pub fn sections(mut self, sections: impl IntoIterator<Item = SidebarSection>) -> Self {
        self.sections = sections.into_iter().collect();
        self
    }

    /// The id of the current link (or of the current [`SidebarRow`]).
    pub fn active_id(mut self, id: impl Into<SharedString>) -> Self {
        self.active_id = id.into();
        self
    }

    /// Runs `handler` with the id of the link that was clicked.
    pub fn on_active_change(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_active_change = Some(Rc::new(handler));
        self
    }

    /// The element at the top, made from whether the sidebar is collapsed (EasyUI hides all but its first child
    /// then).
    pub fn header<E: IntoElement>(mut self, header: impl FnOnce(bool) -> E + 'static) -> Self {
        self.header = Some(Box::new(move |collapsed| header(collapsed).into_any_element()));
        self
    }

    /// The element at the bottom, above the collapse button, made from whether the sidebar is collapsed.
    pub fn footer<E: IntoElement>(mut self, footer: impl FnOnce(bool) -> E + 'static) -> Self {
        self.footer = Some(Box::new(move |look, _, _| footer(look.collapsed).into_any_element()));
        self
    }

    /// [`footer`](Self::footer) made from the [`SidebarLook`] of the frame (its colors, sizes, whether the labels show),
    /// with the window and the app (to read what the caller keeps, and to keep the state of a button of its own by
    /// `window.use_keyed_state`). The foot is not a part that rows ([`SidebarRow`]) glide in: a button there has
    /// the ground of its own.
    pub fn footer_with(
        mut self,
        footer: impl FnOnce(&SidebarLook, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        self.footer = Some(Box::new(footer));
        self
    }

    /// Whether the sidebar is collapsed to its icons, when the parent keeps it.
    pub fn collapsed(mut self, collapsed: bool) -> Self {
        self.collapsed = Some(collapsed);
        self
    }

    /// Whether the sidebar starts collapsed, when the parent does not keep it.
    pub fn default_collapsed(mut self, collapsed: bool) -> Self {
        self.default_collapsed = collapsed;
        self
    }

    /// Runs `handler` with whether the sidebar is to be collapsed.
    pub fn on_collapsed_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_collapsed_change = Some(Rc::new(handler));
        self
    }

    /// Whether the drawer of narrow windows is open, when the parent keeps it.
    pub fn mobile_open(mut self, open: bool) -> Self {
        self.mobile_open = Some(open);
        self
    }

    /// Runs `handler` with whether the drawer is to be open.
    pub fn on_mobile_open_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_mobile_open_change = Some(Rc::new(handler));
        self
    }

    /// Changes the colors of the sidebar.
    pub fn colors(mut self, edit: impl Fn(&mut SidebarColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// Changes the sizes and ways of the sidebar.
    pub fn metrics(mut self, edit: impl Fn(&mut SidebarMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }

    /// Names the sidebar's parts for a window test to find them by.
    pub fn selectors(mut self, edit: impl Fn(&mut SidebarSelectors) + 'static) -> Self {
        self.selectors = Some(Box::new(edit));
        self
    }

    /// Whether the sidebar moves (true, the default): the width, the drawer, the grounds, the labels, the tooltip, the shadow of the pinned part.
    /// Without it, they change in the frame they are asked to.
    pub fn animated(mut self, animated: bool) -> Self {
        self.animated = animated;
        self
    }

    /// Whether the ground under the pointer and the tooltips show (true, the default). While it is false, none of them
    /// shows, the ground of the open row stays at its row, and the text of a row is lit only if
    /// [`SidebarRow::lit`] says so: for a caller that drags a row of its own, as a lifted row has the pointer, which
    /// is not for the others. When it is true again, they go to the row the pointer is over.
    pub fn hover_enabled(mut self, enabled: bool) -> Self {
        self.hover_enabled = enabled;
        self
    }

    /// Whether the width follows [`SidebarMetrics::expanded_width`] at once and not by the spring: while the caller
    /// moves it by dragging the sidebar's edge (framer-motion's `{ duration: 0 }`).
    pub fn width_follows(mut self, follows: bool) -> Self {
        self.width_follows = follows;
        self
    }

    /// The [`ScrollHandle`] of the list that scrolls, which the caller keeps: to scroll a row into view, or to read how
    /// far it is scrolled.
    pub fn scroll_handle(mut self, handle: &ScrollHandle) -> Self {
        self.scroll = Some(handle.clone());
        self
    }

    /// The tooltip made by the caller, from what it tells: in place of EasyUI's. The sidebar places it 10px (see
    /// [`SidebarMetrics::tip_gap`]) at the right of the row, level with its middle, and moves it in and out.
    pub fn tip_face(mut self, face: impl Fn(&SharedString) -> AnyElement + 'static) -> Self {
        self.tip_face = Some(Rc::new(face));
        self
    }

    /// The icon of the collapse button, made by the caller from its size (18px) and its color: in place of
    /// [`IconName::PanelLeft`].
    pub fn toggle_icon(mut self, icon: impl Fn(Pixels, Hsla) -> AnyElement + 'static) -> Self {
        self.toggle_icon = Some(Rc::new(icon));
        self
    }

    /// The chevron of an item that has children, made by the caller from its size (14px), its color and how far it is
    /// turned in degrees (0 closed, 90 open): in place of [`IconName::ChevronRight`], which `egpui` turns itself.
    pub fn chevron_icon(mut self, icon: impl Fn(Pixels, Hsla, f32) -> AnyElement + 'static) -> Self {
        self.chevron_icon = Some(Rc::new(icon));
        self
    }
}

impl Styled for Sidebar {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// `outline-none focus-visible:ring-2 focus-visible:ring-neutral-400/50 dark:focus-visible:ring-neutral-600/60` on
/// a button, with `index.css`'s outline, which `outline-none` keeps.
fn focus_outline(
    element: gpui::Stateful<gpui::Div>,
    visible: bool,
    radius: Pixels,
    colors: &SidebarColors,
    metrics: &SidebarMetrics,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    let indicator = cx.theme().indicator_active;
    element.when(visible, |element| {
        element.children(options::focus_marks(radius, metrics, colors.ring, indicator))
    })
}

/// `selector`, or `selector` and `suffix` as one name, for `debug_selector`.
fn selector_name(selector: &Option<SharedString>, suffix: &str) -> Option<String> {
    selector.as_ref().map(|name| {
        if suffix.is_empty() {
            name.to_string()
        } else {
            format!("{name}{suffix}")
        }
    })
}

/// `motion` as it moves, or ending in the same frame without motion.
fn tween(animated: bool, tween: Tween) -> Tween {
    if animated { tween } else { NO_MOTION }
}

/// The opacity and the slide in from the left (px) of the tooltip at `progress` of the presence that `tip_tween` runs
/// as the tooltip comes (`entering`) or goes.
fn tip_look(metrics: &SidebarMetrics, entering: bool, progress: f32) -> (f32, f32) {
    match metrics.tip_slide {
        Some(slide) if entering => (
            metrics.tip.easing.apply(progress),
            motion::lerp(-4., 0., slide.apply(progress)),
        ),
        Some(_) => (1. - metrics.tip.easing.apply(1. - progress), 0.),
        None => (progress, if entering { motion::lerp(-4., 0., progress) } else { 0. }),
    }
}

/// OpenType `tnum`: every digit as wide as the others.
fn tabular_nums() -> gpui::FontFeatures {
    gpui::FontFeatures::new([(gpui::FontFeatureTag::expect_valid(*b"tnum"), 1)])
}

/// The sidebar's spring, or a transition ending in the same frame without motion.
fn spring(animated: bool) -> Transition {
    if animated { SPRING.into() } else { NO_MOTION.into() }
}

/// The width of the drawer in a window `viewport` wide.
fn drawer_width(viewport: Pixels, metrics: &SidebarMetrics) -> Pixels {
    px(metrics.drawer_width).min(viewport * metrics.drawer_share)
}

/// Whether the part that stays and the list scroll together as one: the list would have less than `list_min` of room
/// under the part that stays, in an area as tall as `area`, with the part that stays `fixed` tall.
fn scrolls_together(area: Option<f32>, fixed: Option<f32>, list_min: Option<f32>) -> bool {
    match (area, fixed, list_min) {
        (Some(area), Some(fixed), Some(list_min)) => area - fixed < list_min,
        _ => false,
    }
}

/// The shadows the part that stays casts on the list while it is scrolled under it, `shown` (0 to 1) of the way in.
fn scrolled_shadows(shown: f32, colors: &SidebarColors) -> Vec<gpui::BoxShadow> {
    [
        crate::theme::shadow(0., 8., 16., -12., colors.scroll_edge_shadow),
        crate::theme::shadow(0., 1., 0., 0., colors.scroll_edge_line),
    ]
    .into_iter()
    .map(|shadow| gpui::BoxShadow {
        color: shadow.color.opacity(shown),
        ..shadow
    })
    .collect()
}

struct Drag {
    origin: Pixels,
    dx: f32,
    active: bool,
    samples: Vec<(Instant, f32)>,
}

impl Drag {
    /// framer-motion's velocity of a pan: from the first point at least 0.1s before the last one.
    fn velocity(&self) -> f32 {
        let Some(&(last_at, last_x)) = self.samples.last() else {
            return 0.;
        };
        let from = self
            .samples
            .iter()
            .rev()
            .find(|(at, _)| last_at.duration_since(*at).as_secs_f32() > 0.1)
            .or(self.samples.first());
        match from {
            Some(&(at, x)) if at != last_at => (last_x - x) / last_at.duration_since(at).as_secs_f32(),
            _ => 0.,
        }
    }
}

/// How far the drawer moves for a pointer moved by `dx`: `dragConstraints` 0 with `dragElastic` 0.5 to the left.
fn elastic(dx: f32) -> f32 {
    dx.min(0.) * 0.5
}

struct State {
    collapsed: bool,
    mobile_open: bool,
    was_open: bool,
    drag: Option<Drag>,
    released: Option<(f32, Instant)>,
    exit_offset: f32,
}

impl RenderOnce for Sidebar {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let theme = cx.theme().clone();
        let mut colors = SidebarColors::of(theme.is_dark());
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        let mut metrics = SidebarMetrics::of();
        if let Some(edit) = &self.metrics {
            edit(&mut metrics);
        }
        let mut selectors = SidebarSelectors::default();
        if let Some(edit) = &self.selectors {
            edit(&mut selectors);
        }
        let (colors, metrics, selectors) = (Rc::new(colors), Rc::new(metrics), Rc::new(selectors));
        let animated = self.animated;
        let radius = metrics.radius.map_or(theme.rounded_lg(), px);
        let radius_small = metrics.radius_small.map_or(theme.rounded_md(), px);
        let rows = window
            .use_keyed_state(key(&id, "rows"), cx, |_, _| SidebarRows::default())
            .read(cx)
            .clone();
        rows.next_frame();
        let state = window.use_keyed_state(key(&id, "state"), cx, |_, _| State {
            collapsed: self.default_collapsed,
            mobile_open: false,
            was_open: false,
            drag: None,
            released: None,
            exit_offset: 0.,
        });
        let (collapsed, mobile_open) = {
            let state = state.read(cx);
            (
                self.collapsed.unwrap_or(state.collapsed),
                self.mobile_open.unwrap_or(state.mobile_open),
            )
        };
        let set_collapsed: Setter = {
            let (state, controlled, on_change) = (
                state.clone(),
                self.collapsed.is_some(),
                self.on_collapsed_change.clone(),
            );
            Rc::new(move |value, window, cx| {
                if !controlled {
                    state.update(cx, |state, cx| {
                        state.collapsed = value;
                        cx.notify();
                    });
                }
                if let Some(on_change) = &on_change {
                    on_change(&value, window, cx);
                }
            })
        };
        let set_mobile_open: Setter = {
            let (state, controlled, on_change) = (
                state.clone(),
                self.mobile_open.is_some(),
                self.on_mobile_open_change.clone(),
            );
            Rc::new(move |value, window, cx| {
                if !controlled {
                    state.update(cx, |state, cx| {
                        state.mobile_open = value;
                        cx.notify();
                    });
                }
                if let Some(on_change) = &on_change {
                    on_change(&value, window, cx);
                }
            })
        };
        let breakpoint = px(metrics.breakpoint);
        let md = window.viewport_size().width >= breakpoint;

        if metrics.window_keys {
            on_window_key(window, cx, key(&id, "keys"), {
                let (set_collapsed, set_mobile_open) = (set_collapsed.clone(), set_mobile_open.clone());
                move |keystroke, window, cx| {
                    let wide = window.viewport_size().width >= breakpoint;
                    let modifiers = &keystroke.modifiers;
                    if (modifiers.platform || modifiers.control) && keystroke.key.eq_ignore_ascii_case("b") {
                        if wide {
                            set_collapsed(!collapsed, window, cx);
                        } else {
                            set_mobile_open(!mobile_open, window, cx);
                        }
                    } else if keystroke.key == "escape" && mobile_open && !wide {
                        set_mobile_open(false, window, cx);
                    }
                }
            });
        }

        let content = Content {
            sections: Rc::new(std::mem::take(&mut self.sections)),
            active_id: self.active_id.clone(),
            on_active_change: self.on_active_change.clone(),
            colors: colors.clone(),
            metrics: metrics.clone(),
            selectors: selectors.clone(),
            radius,
            radius_small,
            animated,
            hover_enabled: self.hover_enabled,
            rows,
            scroll: self.scroll.clone(),
            tip_face: self.tip_face.clone(),
            toggle_icon: self.toggle_icon.clone(),
            chevron_icon: self.chevron_icon.clone(),
        };

        // The drawer of narrow windows, and its backdrop.
        let shown = mobile_open && !md;
        let drawer = motion::presence(window, cx, key(&id, "drawer"), mobile_open, spring(animated));
        let backdrop = motion::presence(
            window,
            cx,
            key(&id, "backdrop"),
            mobile_open,
            tween(animated, Tween::FRAMER_DEFAULT),
        );
        let drawer = (!md && (drawer.is_some() || backdrop.is_some())).then(|| {
            let now = cx.background_executor().now();
            let offset = state.update(cx, |state, _| {
                if shown && !state.was_open {
                    state.exit_offset = 0.;
                }
                state.was_open = shown;
                if let Some(drag) = &state.drag {
                    return if drag.active { elastic(drag.dx) } else { 0. };
                }
                if let Some((from, released)) = state.released {
                    let t = now.duration_since(released).as_secs_f32();
                    if t < SNAP_BACK.duration().as_secs_f32() {
                        return SNAP_BACK.at(from, 0., 0., t).0;
                    }
                    state.released = None;
                }
                state.exit_offset
            });
            if state.read(cx).released.is_some() {
                window.request_animation_frame();
            }
            let viewport = window.viewport_size();
            let width = drawer_width(viewport.width, &metrics);
            let x = -f32::from(width) * (1. - drawer.unwrap_or(0.)) + offset;
            let close = set_mobile_open.clone();
            let navigate: Action = {
                let close = set_mobile_open.clone();
                Rc::new(move |window, cx| close(false, window, cx))
            };
            let dragging = state.read(cx).drag.is_some();
            let drag_listeners = (metrics.drawer_drag && dragging).then(|| {
                let (state, close) = (state.clone(), set_mobile_open.clone());
                let moved = state.clone();
                let on_move = move |event: &MouseMoveEvent, _: &mut Window, cx: &mut App| {
                    moved.update(cx, |state, cx| {
                        if let Some(drag) = &mut state.drag {
                            let now = cx.background_executor().now();
                            drag.dx = f32::from(event.position.x - drag.origin);
                            drag.active |= drag.dx.abs() >= 3.;
                            drag.samples.push((now, drag.dx));
                            drag.samples
                                .retain(|(at, _)| now.duration_since(*at).as_secs_f32() < 0.25);
                            cx.notify();
                        }
                    });
                };
                let (released, close) = (state.clone(), close.clone());
                let on_up = move |_: &MouseUpEvent, window: &mut Window, cx: &mut App| {
                    let closing = released.update(cx, |state, cx| {
                        let drag = state.drag.take()?;
                        cx.notify();
                        if !drag.active {
                            return Some(false);
                        }
                        let offset = elastic(drag.dx);
                        if drag.dx < -80. || drag.velocity() < -400. {
                            state.exit_offset = offset;
                            Some(true)
                        } else {
                            state.released = Some((offset, cx.background_executor().now()));
                            Some(false)
                        }
                    });
                    if closing == Some(true) {
                        close(false, window, cx);
                    }
                };
                pointer::follow(on_move, on_up)
            });
            let panel = panel(
                &key(&id, "drawer-panel"),
                &content,
                PanelProps {
                    header: self.header.take(),
                    footer: self.footer.take().filter(|_| metrics.drawer_footer),
                    collapsed: false,
                    on_toggle: None,
                    show_toggle: false,
                    on_navigate: Some(navigate),
                },
                window,
                cx,
            );
            let start_drag = state.clone();
            let drag_enabled = metrics.drawer_drag;
            let close_on_press = metrics.drawer_closes_on_press;
            let close_on_down = set_mobile_open.clone();
            fixed(
                point(px(0.), px(0.)),
                div()
                    .relative()
                    .w(viewport.width)
                    .h(viewport.height)
                    .child(
                        div()
                            .id(key(&id, "backdrop"))
                            .when_some(selector_name(&selectors.backdrop, ""), |el, name| {
                                el.debug_selector(move || name)
                            })
                            .absolute()
                            .inset_0()
                            .bg(colors.scrim)
                            .opacity(backdrop.unwrap_or(0.).clamp(0., 1.))
                            .occlude()
                            .when(close_on_press, |backdrop| {
                                backdrop.on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                    close_on_down(false, window, cx)
                                })
                            })
                            .when(!close_on_press, |backdrop| {
                                backdrop.on_click(move |_, window, cx| close(false, window, cx))
                            }),
                    )
                    .child(
                        div()
                            .id(key(&id, "drawer"))
                            .when_some(selector_name(&selectors.drawer, ""), |el, name| {
                                el.debug_selector(move || name)
                            })
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(px(x))
                            .w(width)
                            .overflow_hidden()
                            .border_r_1()
                            .border_color(colors.border)
                            .bg(colors.background)
                            .shadow(vec![crate::theme::shadow(
                                0.,
                                25.,
                                50.,
                                -12.,
                                gpui::black().alpha(0.25),
                            )])
                            .occlude()
                            .when(drag_enabled, |drawer| {
                                drawer.on_mouse_down(MouseButton::Left, move |event, _, cx| {
                                    start_drag.update(cx, |state, cx| {
                                        state.drag = Some(Drag {
                                            origin: event.position.x,
                                            dx: 0.,
                                            active: false,
                                            samples: vec![(cx.background_executor().now(), 0.)],
                                        });
                                        state.released = None;
                                        cx.notify();
                                    });
                                })
                            })
                            .child(panel)
                            .children(drag_listeners),
                    ),
            )
        });

        if !md {
            return div().children(drawer).into_any_element();
        }

        let target_width = if collapsed {
            metrics.collapsed_width
        } else {
            metrics.expanded_width
        };
        // The motion is kept at where the width is, so that it moves on from there once the edge is let go.
        let moving = motion::animate(
            window,
            cx,
            key(&id, "width"),
            target_width,
            if self.width_follows {
                NO_MOTION.into()
            } else {
                spring(animated)
            },
        );
        let width = if self.width_follows { target_width } else { moving };
        let on_toggle: Action = Rc::new(move |window, cx| set_collapsed(!collapsed, window, cx));
        let panel = panel(
            &key(&id, "panel"),
            &content,
            PanelProps {
                header: self.header.take(),
                footer: self.footer.take(),
                collapsed,
                on_toggle: Some(on_toggle),
                show_toggle: metrics.collapse_button,
                on_navigate: None,
            },
            window,
            cx,
        );
        let mut aside = div()
            .when_some(selector_name(&selectors.root, ""), |el, name| {
                el.debug_selector(move || name)
            })
            .h_full()
            .w(px(width))
            .flex_none()
            .overflow_hidden()
            .border_r_1()
            .border_color(colors.border)
            .bg(colors.background)
            .child(panel);
        aside.style().refine(&self.style);
        aside.into_any_element()
    }
}

/// What both the sidebar and the drawer draw.
struct Content {
    sections: Rc<Vec<SidebarSection>>,
    active_id: SharedString,
    on_active_change: Option<Handler<SharedString>>,
    colors: Rc<SidebarColors>,
    metrics: Rc<SidebarMetrics>,
    selectors: Rc<SidebarSelectors>,
    radius: Pixels,
    radius_small: Pixels,
    animated: bool,
    hover_enabled: bool,
    rows: SidebarRows,
    scroll: Option<ScrollHandle>,
    tip_face: Option<TipFace>,
    toggle_icon: Option<IconFn>,
    chevron_icon: Option<ChevronFn>,
}

struct PanelProps {
    header: Option<Slot>,
    footer: Option<FootSlot>,
    collapsed: bool,
    on_toggle: Option<Action>,
    show_toggle: bool,
    on_navigate: Option<Action>,
}

#[derive(Clone)]
struct Tip {
    label: SharedString,
    x: Pixels,
    y: Pixels,
    /// Whether the sidebar was folded when it was made: it goes away as the sidebar folds or unfolds.
    collapsed: bool,
}

/// What the ground under the pointer is at: an item of the sidebar, by slot, or a [`SidebarRow`], by id.
#[derive(Clone, PartialEq)]
enum HoverTarget {
    Slot(usize),
    Row(SharedString),
}

struct PanelState {
    /// The item that had the focus in the last frame, for `onFocus`.
    focused: Option<usize>,
    hovered: Option<HoverTarget>,
    /// Where the ground under the pointer was last put in each part (top and height), for the part it left to fade
    /// out where it was.
    box_at: [Option<(f32, f32)>; 2],
    /// How many times a [`SidebarRow`] was come over that this state has taken in.
    rows_seq: u64,
    hovering: bool,
    tip: Option<Tip>,
    last_tip: Option<Tip>,
    open: HashSet<SharedString>,
}

impl PanelState {
    fn set_tip(&mut self, tip: Option<Tip>) {
        if tip.is_some() {
            self.last_tip = tip.clone();
        }
        self.tip = tip;
    }
}

fn part_index(part: SidebarPart) -> usize {
    match part {
        SidebarPart::Pinned => 0,
        SidebarPart::List => 1,
    }
}

// Slots: the items by their index among all items, their children after `CHILDREN`, the lists of children after
// `LISTS`, the scrolled content, the pinned content, the area both parts are in, the pinned part and the collapse
// button.
const CHILDREN: usize = 1 << 20;
const LISTS: usize = 2 << 20;
const CONTENT: usize = usize::MAX;
const TOGGLE: usize = usize::MAX - 1;
const PINNED_CONTENT: usize = usize::MAX - 2;
const AREA: usize = usize::MAX - 3;
const PINNED: usize = usize::MAX - 4;

/// The tooltip to the right of the element measured in `slot`, as EasyUI places it.
fn tip_at(
    measured: &Entity<Slots>,
    slot: usize,
    label: SharedString,
    gap: f32,
    collapsed: bool,
    cx: &App,
) -> Option<Tip> {
    let bounds = measured.read(cx).get(slot)?;
    Some(Tip {
        label,
        x: bounds.right() + px(gap),
        y: bounds.top() + bounds.size.height / 2.,
        collapsed,
    })
}

fn panel(id: &ElementId, content: &Content, props: PanelProps, window: &mut Window, cx: &mut App) -> AnyElement {
    let theme = cx.theme().clone();
    let colors = content.colors.clone();
    let metrics = content.metrics.clone();
    let selectors = content.selectors.clone();
    let (radius, animated) = (content.radius, content.animated);
    let collapsed = props.collapsed;
    let active_id = content.active_id.clone();
    let rows = content.rows.clone();
    let state = window.use_keyed_state(key(id, "state"), cx, |_, _| PanelState {
        focused: None,
        hovered: None,
        box_at: [None; 2],
        rows_seq: 0,
        hovering: false,
        tip: None,
        last_tip: None,
        open: content
            .sections
            .iter()
            .flat_map(|section| &section.items)
            .filter(|item| item.children.iter().any(|child| child.id == active_id))
            .map(|item| item.id.clone())
            .collect(),
    });
    let measured = use_slots(window, cx, key(id, "bounds"));
    let scroll = content.scroll.clone().unwrap_or_else(|| {
        window
            .use_keyed_state(key(id, "scroll"), cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone()
    });
    let pinned_exists = content.sections.iter().any(|section| section.pinned);
    let part_of = |section: &SidebarSection| {
        if section.pinned {
            SidebarPart::Pinned
        } else {
            SidebarPart::List
        }
    };
    let content_slot = |part: SidebarPart| match part {
        SidebarPart::Pinned => PINNED_CONTENT,
        SidebarPart::List => CONTENT,
    };
    // The part of each item by its slot, and the item that is open.
    let mut slot_parts = Vec::new();
    let mut active_slot = None;
    for section in content.sections.iter() {
        for item in &section.items {
            if item.children.is_empty() && item.id == active_id {
                active_slot = Some(slot_parts.len());
            }
            slot_parts.push(part_of(section));
        }
    }

    // While the hover is off, no ground or tooltip shows; when it is on again, they go to the row the pointer is over.
    let hover_on = content.hover_enabled;
    rows.set_hover_enabled(hover_on);
    if !hover_on && (state.read(cx).hovering || state.read(cx).tip.is_some()) {
        state.update(cx, |state, _| {
            state.hovering = false;
            state.hovered = None;
            state.set_tip(None);
        });
    }
    // The pointer came over a row the caller laid in: the ground under the pointer and the tooltip go to it.
    let (row_hovered, rows_seq) = rows.hovered();
    if hover_on && rows_seq != state.read(cx).rows_seq {
        let tip = rows.tip().and_then(|(row, label)| {
            let (_, bounds) = rows.laid(&row)?;
            Some(Tip {
                label,
                x: bounds.right() + px(metrics.tip_gap),
                y: bounds.center().y,
                collapsed,
            })
        });
        state.update(cx, |state, cx| {
            state.rows_seq = rows_seq;
            state.hovered = row_hovered.map(HoverTarget::Row);
            state.hovering = true;
            state.set_tip(tip);
            cx.notify();
        });
    }
    let (hovered, hovering, tip, last_tip, mut box_at) = {
        let state = state.read(cx);
        (
            state.hovered.clone(),
            state.hovering,
            state.tip.clone(),
            state.last_tip.clone(),
            state.box_at,
        )
    };

    let (hovered, hovering, tip) = (
        hovered.filter(|_| hover_on),
        hovering && hover_on,
        tip.filter(|_| hover_on),
    );
    rows.set_lit(match (&hovered, hovering) {
        (Some(HoverTarget::Row(row)), true) => Some(row.clone()),
        _ => None,
    });
    // Where the ground that glides to the open row is drawn at, from its place in the row.
    let owner = match active_slot {
        Some(slot) => Some(Owner::Slot(slot)),
        None => rows.laid(&active_id).map(|_| Owner::Row(active_id.clone())),
    };
    let owner_bounds = {
        let (measured, rows) = (measured.clone(), rows.clone());
        move |owner: &Owner, cx: &App| match owner {
            Owner::Slot(slot) => measured.read(cx).get(*slot),
            Owner::Row(row) => rows.laid(row).map(|(_, bounds)| bounds),
        }
    };
    let owner_part = |owner: &Owner| match owner {
        Owner::Slot(slot) => slot_parts.get(*slot).copied(),
        Owner::Row(row) => rows.laid(row).map(|(part, _)| part),
    };
    // The ground of the open row is drawn under the rows of its part, where it glides to its row from where it was
    // drawn: where it passes a row, that row's text and icon are over it.
    let active_ground = owner.and_then(|owner| {
        let offset = glide(
            window,
            cx,
            &key(id, "active"),
            owner.clone(),
            &owner_bounds,
            spring(animated),
        );
        let part = owner_part(&owner)?;
        let bounds = owner_bounds(&owner, cx)?;
        let content = measured.read(cx).get(content_slot(part))?;
        Some((
            part,
            gpui::Bounds {
                origin: bounds.origin + offset - content.origin,
                size: bounds.size,
            },
        ))
    });
    rows.set_active((active_slot.is_none() && rows.laid(&active_id).is_some()).then(|| active_id.clone()));

    // The ground under the pointer: where it is in the part of what is under the pointer.
    let hovered_at = hovered.and_then(|target| match target {
        HoverTarget::Slot(slot) => {
            let part = *slot_parts.get(slot)?;
            let bounds = measured.read(cx).relative(slot, content_slot(part))?;
            Some((part, bounds))
        }
        HoverTarget::Row(row) => {
            let (part, bounds) = rows.laid(&row)?;
            let content = measured.read(cx).get(content_slot(part))?;
            Some((
                part,
                gpui::Bounds {
                    origin: bounds.origin - content.origin,
                    size: bounds.size,
                },
            ))
        }
    });
    if let Some((part, bounds)) = hovered_at {
        let at = Some((f32::from(bounds.origin.y), f32::from(bounds.size.height)));
        if box_at[part_index(part)] != at {
            box_at[part_index(part)] = at;
            state.update(cx, |state, _| state.box_at = box_at);
        }
    }
    let hovered_part = hovered_at.map(|(part, _)| part);
    let hover_box = |part: SidebarPart, window: &mut Window, cx: &mut App| {
        let index = part_index(part);
        let (top, height) = box_at[index]?;
        let y = motion::animate(window, cx, key_n(id, "hover-y", index), top, spring(animated));
        let height = motion::animate(window, cx, key_n(id, "hover-h", index), height, spring(animated));
        let opacity = motion::animate(
            window,
            cx,
            key_n(id, "hover-o", index),
            if hovering && hovered_part == Some(part) { 1. } else { 0. },
            tween(animated, metrics.fade),
        );
        Some(
            div()
                .when_some(
                    selector_name(&selectors.hover, if index == 0 { "-pinned" } else { "-list" }),
                    |el, name| el.debug_selector(move || name),
                )
                .absolute()
                .left_2()
                .right_2()
                .top(px(y))
                .h(px(height))
                .rounded(radius)
                .bg(colors.hover_background)
                .opacity(opacity.clamp(0., 1.)),
        )
    };

    let labels = motion::animate(
        window,
        cx,
        key(id, "labels"),
        if collapsed { 0. } else { 1. },
        tween(animated, metrics.fade),
    );
    let look = |part: SidebarPart| SidebarLook {
        collapsed,
        labels: labels.clamp(0., 1.),
        part,
        animated,
        colors: colors.clone(),
        metrics: metrics.clone(),
        radius,
        rows: rows.clone(),
    };

    let list_div = |part: SidebarPart, window: &mut Window, cx: &mut App| {
        let slot = content_slot(part);
        let list = div()
            .relative()
            .flex()
            .flex_col()
            .gap_1()
            .child(slot_probe(&measured, slot))
            .children(hover_box(part, window, cx))
            .children(
                active_ground
                    .filter(|(ground_part, _)| *ground_part == part)
                    .map(|(_, bounds)| {
                        div()
                            .when_some(selector_name(&selectors.active, ""), |el, name| {
                                el.debug_selector(move || name)
                            })
                            .absolute()
                            .left(bounds.origin.x)
                            .top(bounds.origin.y)
                            .w(bounds.size.width)
                            .h(bounds.size.height)
                            .rounded(radius)
                            .bg(colors.active_background)
                    }),
            );
        if !pinned_exists {
            return list.p_2();
        }
        match part {
            SidebarPart::Pinned => list.px_2().pt_2().pb(px(metrics.pinned_padding_bottom)),
            SidebarPart::List => list.px_2().pt(px(metrics.list_padding_top)).pb_2(),
        }
    };
    let mut pinned_list = pinned_exists.then(|| list_div(SidebarPart::Pinned, window, cx));
    let mut list = list_div(SidebarPart::List, window, cx);
    let (mut slot, mut child_slot) = (0, CHILDREN);
    for (section_index, section) in content.sections.iter().enumerate() {
        let part = part_of(section);
        let mut group = div().flex().flex_col().gap_0p5();
        if let Some(title) = &section.title {
            group = group.child(if collapsed {
                // `my-2`, its margins collapsing with the sections' `space-y-1` and the items' `space-y-0.5`.
                div()
                    .mx_2p5()
                    .mt(px(if section_index == 0 { 8. } else { 4. }))
                    .mb(px(6.))
                    .h_px()
                    .bg(colors.border)
            } else {
                div()
                    .when_some(
                        selector_name(&selectors.title, &format!("-{section_index}")),
                        |el, name| el.debug_selector(move || name),
                    )
                    .truncate()
                    .px_2p5()
                    .pb_1()
                    .pt_4()
                    .tw_text_xs()
                    .text_color(colors.title)
                    .child(TruncatedText::new(title.clone()))
            });
        }
        for item in &section.items {
            group = group.child(render_item(
                id, content, &props, &state, &measured, item, slot, child_slot, window, cx,
            ));
            slot += 1;
            child_slot += item.children.len();
        }
        group = group.children(section.content.as_ref().map(|content| content(&look(part), window, cx)));
        if part == SidebarPart::Pinned {
            pinned_list = pinned_list.map(|pinned| pinned.child(group));
        } else {
            list = list.child(group);
        }
    }

    let on_leave = {
        let state = state.clone();
        move |hovered: &bool, _: &mut Window, cx: &mut App| {
            if !hovered {
                state.update(cx, |state, cx| {
                    state.hovering = false;
                    state.set_tip(None);
                    cx.notify();
                });
            }
        }
    };
    let nav = if let Some(pinned_list) = pinned_list {
        let together = scrolls_together(
            measured.read(cx).get(AREA).map(|area| f32::from(area.size.height)),
            measured
                .read(cx)
                .get(PINNED)
                .map(|pinned| f32::from(pinned.size.height)),
            metrics.list_min_height,
        );
        let scrolled = !together && -f32::from(scroll.offset().y) > SCROLLED;
        let edge = metrics
            .scroll_edge
            .then(|| scroll_edge(window, cx, id, scrolled, animated, &colors, &selectors));
        div()
            .id(key(id, "nav"))
            .when_some(selector_name(&selectors.area, ""), |el, name| {
                el.debug_selector(move || name)
            })
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .when(together, |area| area.track_scroll(&scroll).overflow_y_scroll())
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            .on_hover(on_leave)
            .child(slot_probe(&measured, AREA))
            .child(
                div()
                    .when_some(selector_name(&selectors.pinned, ""), |el, name| {
                        el.debug_selector(move || name)
                    })
                    .relative()
                    .flex_none()
                    .child(pinned_list)
                    .child(slot_probe(&measured, PINNED)),
            )
            .child(
                div()
                    .relative()
                    .when(!together, |wrap| wrap.flex_1().min_h_0())
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id(key(id, "list"))
                            .when_some(selector_name(&selectors.list, ""), |el, name| {
                                el.debug_selector(move || name)
                            })
                            .relative()
                            .when(!together, |list| {
                                list.flex_1().min_h_0().track_scroll(&scroll).overflow_y_scroll()
                            })
                            .child(list),
                    )
                    .children(edge),
            )
    } else {
        div()
            .id(key(id, "nav"))
            .when_some(selector_name(&selectors.list, ""), |el, name| {
                el.debug_selector(move || name)
            })
            .relative()
            .flex_1()
            .min_h_0()
            .track_scroll(&scroll)
            .overflow_y_scroll()
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            .on_hover(on_leave)
            .child(list)
    };

    let header = props.header.map(|header| {
        div()
            .when_some(selector_name(&selectors.header, ""), |el, name| {
                el.debug_selector(move || name)
            })
            .flex()
            .h(px(metrics.header_height))
            .flex_none()
            .items_center()
            .overflow_hidden()
            .map(|row| match metrics.header_padding_x {
                Some(padding) => row.px(px(padding)),
                None if collapsed => row.w(px(56.)).justify_center(),
                None => row.px_4(),
            })
            .child(header(collapsed))
    });

    let toggle = props.on_toggle.clone().filter(|_| props.show_toggle).map(|on_toggle| {
        let hover = Hover::new(window, cx, key(id, "toggle-hover"), metrics.color_fade);
        let label = motion::animate(
            window,
            cx,
            key(id, "toggle-label"),
            if collapsed { 0. } else { 1. },
            tween(animated, metrics.fade),
        );
        let color = hover.mix(colors.muted, colors.primary);
        let on_hover = hover.listener();
        let (state, measured) = (state.clone(), measured.clone());
        let focus = keyed_focus(window, cx, key(id, "toggle-focus"), true);
        let focus_visible = focus::is_focus_visible(&focus, window, cx);
        let gap = metrics.tip_gap;
        let toggle =
            div()
                .id(key(id, "toggle"))
                .when_some(selector_name(&selectors.toggle, ""), |el, name| {
                    el.debug_selector(move || name)
                })
                .track_focus(&focus)
                .relative()
                .flex()
                .h_9()
                .w_full()
                .items_center()
                .gap_3()
                .rounded(radius)
                .px_2p5()
                .tw_text_sm()
                .text_color(color)
                .bg(hover.mix(colors.hover_background.alpha(0.), colors.hover_background))
                .child(slot_probe(&measured, TOGGLE))
                .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
                .on_hover(move |hovered, window, cx| {
                    on_hover(hovered, window, cx);
                    let tip = (*hovered && collapsed)
                        .then(|| tip_at(&measured, TOGGLE, "Expand".into(), gap, collapsed, cx))
                        .flatten();
                    state.update(cx, |state, cx| {
                        state.set_tip(tip);
                        cx.notify();
                    });
                })
                .on_click(move |_, window, cx| on_toggle(window, cx))
                .child(
                    div().size_5().flex_none().flex().items_center().justify_center().child(
                        match &content.toggle_icon {
                            Some(icon) => icon(px(18.), color),
                            None => Icon::new(IconName::PanelLeft)
                                .size(px(18.))
                                .color(color)
                                .into_any_element(),
                        },
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .whitespace_nowrap()
                        .opacity(label.clamp(0., 1.))
                        .child("Collapse"),
                )
                .when(!collapsed, |toggle| {
                    toggle.child(
                        div()
                            .rounded(theme.rounded())
                            .border_1()
                            .border_color(colors.border)
                            .px_1()
                            .font_family(theme.font_sans.clone())
                            .text_size(px(10.))
                            .text_color(colors.faint)
                            .child("⌘B"),
                    )
                });
        focus_outline(toggle, focus_visible, radius, &colors, &metrics, cx)
    });
    let footer = props.footer.map(|footer| footer(&look(SidebarPart::List), window, cx));
    let footer = (footer.is_some() || toggle.is_some()).then(|| {
        div()
            .when_some(selector_name(&selectors.footer, ""), |el, name| {
                el.debug_selector(move || name)
            })
            .flex_none()
            .flex()
            .flex_col()
            .gap_1()
            .border_t_1()
            .border_color(colors.border)
            .p_2()
            .children(footer)
            .children(toggle)
    });

    let tip_shown = tip.as_ref().is_some_and(|tip| tip.collapsed == collapsed);
    // With its own curve for the slide, the progress goes straight and each of the two takes its curve from it.
    let tip_tween = match metrics.tip_slide {
        Some(_) => Tween::new(metrics.tip.duration, Easing::Linear),
        None => metrics.tip,
    };
    let tip = motion::presence(window, cx, key(id, "tip"), tip_shown, tween(animated, tip_tween)).and_then(|shown| {
        let tip = last_tip?;
        let (shown, offset) = tip_look(&metrics, tip_shown, shown);
        if let Some(face) = &content.tip_face {
            return Some(
                deferred(
                    anchored()
                        .position(point(tip.x, tip.y))
                        .anchor(Anchor::LeftCenter)
                        .child(
                            div()
                                .when_some(selector_name(&selectors.tip, ""), |el, name| {
                                    el.debug_selector(move || name)
                                })
                                .ml(px(offset))
                                .opacity(shown.clamp(0., 1.))
                                .child(face(&tip.label)),
                        ),
                )
                .into_any_element(),
            );
        }
        let (bg, text) = (colors.tip_background, colors.tip_text);
        // `-translate-y-1/2` of the 24px tall tooltip.
        Some(
            fixed(
                point(tip.x, tip.y - px(12.)),
                div()
                    .when_some(selector_name(&selectors.tip, ""), |el, name| {
                        el.debug_selector(move || name)
                    })
                    .ml(px(offset))
                    .opacity(shown.clamp(0., 1.))
                    .whitespace_nowrap()
                    .rounded(content.radius_small)
                    .bg(bg)
                    .px_2()
                    .py_1()
                    .tw_text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(text)
                    .tw_shadow_lg()
                    .child(tip.label),
            )
            .into_any_element(),
        )
    });

    div()
        .flex()
        .flex_col()
        .h_full()
        .children(header)
        .child(nav)
        .children(footer)
        .children(tip)
        .into_any_element()
}

/// The line and the shadow the part that stays casts on the list while some of it is scrolled under it: drawn over the
/// list's top, which that part ends at, as a box-shadow lies over what follows.
fn scroll_edge(
    window: &mut Window,
    cx: &mut App,
    id: &ElementId,
    scrolled: bool,
    animated: bool,
    colors: &SidebarColors,
    selectors: &SidebarSelectors,
) -> impl IntoElement + use<> {
    let target = f32::from(u8::from(scrolled));
    // Not animated, the shadow is at its target in the frame the list is scrolled.
    let shown = if animated {
        motion::animate(window, cx, key(id, "scroll-edge"), target, Tween::TAILWIND)
    } else {
        target
    };
    let shadows = scrolled_shadows(shown, colors);
    let name = selector_name(&selectors.scroll_edge, "");
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(SCROLLED_REACH))
        .overflow_hidden()
        // A box above the list, tall enough for its bottom edge alone to cast a shadow into it.
        .when(shown > 0., |edge| {
            edge.child(
                div()
                    .when_some(name, |el, name| el.debug_selector(move || name))
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(-SCROLLED_CASTER))
                    .h(px(SCROLLED_CASTER))
                    .shadow(shadows),
            )
        })
}

#[allow(clippy::too_many_arguments)]
fn render_item(
    id: &ElementId,
    content: &Content,
    props: &PanelProps,
    state: &Entity<PanelState>,
    measured: &Entity<Slots>,
    item: &SidebarItem,
    slot: usize,
    first_child_slot: usize,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let colors = &content.colors;
    let metrics = &content.metrics;
    let selectors = &content.selectors;
    let (radius, radius_small, animated) = (content.radius, content.radius_small, content.animated);
    let collapsed = props.collapsed;
    let active_id = &content.active_id;
    let has_children = !item.children.is_empty();
    let is_open = has_children && state.read(cx).open.contains(&item.id) && !collapsed;
    let child_active = item.children.iter().any(|child| &child.id == active_id);
    let is_active = !has_children && active_id == &item.id;

    let hover = Hover::new(window, cx, key_n(id, "item-hover", slot), metrics.color_fade);
    let activeness = motion::animate(
        window,
        cx,
        key_n(id, "item-active", slot),
        if is_active || child_active { 1. } else { 0. },
        tween(animated, metrics.color_fade),
    );
    let color = motion::mix_css(hover.mix(colors.muted, colors.primary), colors.primary, activeness);
    // A `<button>`: a tab stop. `onFocus` moves the hover background and the tooltip to it, as `onMouseEnter` does.
    // The tooltip of a folded sidebar tells the label, and that of an unfolded one what the item says it tells.
    let tip_text = if collapsed {
        Some(item.label.clone())
    } else {
        item.tip.clone()
    };
    let focus = keyed_focus(window, cx, key_n(id, "item-focus", slot), true);
    let focus_visible = focus::is_focus_visible(&focus, window, cx);
    let focused = focus.is_focused(window);
    let was_focused = state.read(cx).focused == Some(slot);
    if focused != was_focused {
        let tip = tip_text
            .clone()
            .filter(|_| focused)
            .and_then(|label| tip_at(measured, slot, label, metrics.tip_gap, collapsed, cx));
        state.update(cx, |state, cx| {
            if focused {
                state.focused = Some(slot);
                state.hovered = Some(HoverTarget::Slot(slot));
                state.hovering = true;
                state.set_tip(tip);
            } else {
                state.focused = None;
            }
            cx.notify();
        });
    }

    let label = motion::animate(
        window,
        cx,
        key_n(id, "label", slot),
        if collapsed { 0. } else { 1. },
        tween(animated, metrics.fade),
    );
    let badge = item.badge.clone().filter(|_| !collapsed).map(|badge| {
        let shown = motion::animate_from(window, cx, key_n(id, "badge", slot), 0., 1., Tween::FRAMER_DEFAULT);
        div()
            .relative()
            .rounded(radius_small)
            .bg(colors.badge_background)
            .px_1p5()
            .text_size(px(11.))
            .text_color(colors.badge_text)
            .when(metrics.tabular_nums, |badge| badge.font_features(tabular_nums()))
            .opacity(shown.clamp(0., 1.))
            .child(badge)
    });
    let chevron = (!collapsed && has_children).then(|| {
        let angle = motion::animate(
            window,
            cx,
            key_n(id, "chevron", slot),
            if is_open { 90. } else { 0. },
            tween(animated, CHEVRON),
        );
        div().relative().flex_none().child(match &content.chevron_icon {
            Some(icon) => icon(px(14.), colors.faint, angle),
            None => Icon::new(IconName::ChevronRight)
                .size(px(14.))
                .color(colors.faint)
                .rotate(gpui::Radians(angle.to_radians()))
                .into_any_element(),
        })
    });

    let on_hover = hover.listener();
    let button = div()
        .id(key_n(id, "item", slot))
        .when_some(selector_name(&selectors.item, &format!("-{}", item.id)), |el, name| {
            el.debug_selector(move || name)
        })
        .track_focus(&focus)
        .relative()
        .flex()
        .h_9()
        .w_full()
        .items_center()
        .gap_3()
        .rounded(radius)
        .px_2p5()
        .tw_text_sm()
        .text_color(color)
        .child(slot_probe(measured, slot))
        .child(
            div()
                .relative()
                .size_5()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .children(match &item.icon_with {
                    Some(icon) => Some(icon(px(18.), color)),
                    None => item
                        .icon
                        .map(|icon| Icon::new(icon).size(px(18.)).color(color).into_any_element()),
                }),
        )
        .child(
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .truncate()
                .opacity(label.clamp(0., 1.))
                .child(TruncatedText::new(item.label.clone())),
        )
        .children(badge)
        .children(chevron)
        .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
        .on_hover({
            let (state, measured, tip_text, tip_gap) =
                (state.clone(), measured.clone(), tip_text.clone(), metrics.tip_gap);
            move |hovered, window, cx| {
                on_hover(hovered, window, cx);
                if *hovered {
                    let tip = tip_text
                        .clone()
                        .and_then(|label| tip_at(&measured, slot, label, tip_gap, collapsed, cx));
                    state.update(cx, |state, cx| {
                        state.hovered = Some(HoverTarget::Slot(slot));
                        state.hovering = true;
                        state.set_tip(tip);
                        cx.notify();
                    });
                }
            }
        })
        .on_click({
            let (state, item_id) = (state.clone(), item.id.clone());
            let on_active_change = content.on_active_change.clone();
            let (on_toggle, on_navigate) = (props.on_toggle.clone(), props.on_navigate.clone());
            move |_: &ClickEvent, window, cx| {
                if !has_children {
                    if let Some(on_active_change) = &on_active_change {
                        on_active_change(&item_id, window, cx);
                    }
                    if let Some(on_navigate) = &on_navigate {
                        on_navigate(window, cx);
                    }
                } else if collapsed {
                    if let Some(on_toggle) = &on_toggle {
                        on_toggle(window, cx);
                    }
                    state.update(cx, |state, cx| {
                        state.open.insert(item_id.clone());
                        cx.notify();
                    });
                } else {
                    state.update(cx, |state, cx| {
                        if !state.open.remove(&item_id) {
                            state.open.insert(item_id.clone());
                        }
                        cx.notify();
                    });
                }
            }
        });

    // The children slide open to their height (`AnimatePresence initial={false}`).
    let list = has_children
        .then(|| {
            let shown = motion::animate(
                window,
                cx,
                key_n(id, "list", slot),
                if is_open { 1. } else { 0. },
                tween(animated, LIST),
            );
            (is_open || shown != 0.).then_some(shown)
        })
        .flatten()
        .map(|shown| {
            let mut children = div()
                .ml(px(19.))
                .flex()
                .flex_col()
                .gap_0p5()
                .border_l_1()
                .border_color(colors.border)
                .py_0p5()
                .pl_3();
            for (index, child) in item.children.iter().enumerate() {
                let child_slot = first_child_slot + index;
                let active = &child.id == active_id;
                let hover = Hover::new(window, cx, key_n(id, "child-hover", child_slot), metrics.color_fade);
                let activeness = motion::animate(
                    window,
                    cx,
                    key_n(id, "child-active", child_slot),
                    if active { 1. } else { 0. },
                    tween(animated, metrics.color_fade),
                );
                let color = motion::mix_css(hover.mix(colors.muted, colors.primary), colors.primary, activeness);
                let focus = keyed_focus(window, cx, key_n(id, "child-focus", child_slot), true);
                let focus_visible = focus::is_focus_visible(&focus, window, cx);
                let dot = active.then(|| {
                    let offset = slot_glide(window, cx, &key(id, "dot"), child_slot, measured, spring(animated));
                    div()
                        .absolute()
                        .left(px(-15.5) + offset.x)
                        .top(px(13.) + offset.y)
                        .size_1p5()
                        .rounded_full()
                        .bg(colors.primary)
                });
                let on_hover = hover.listener();
                let state = state.clone();
                let (on_active_change, on_navigate) = (content.on_active_change.clone(), props.on_navigate.clone());
                let child_id = child.id.clone();
                let button = div()
                    .id(key_n(id, "child", child_slot))
                    .when_some(
                        selector_name(&selectors.child, &format!("-{}", child.id)),
                        |el, name| el.debug_selector(move || name),
                    )
                    .track_focus(&focus)
                    .relative()
                    .flex()
                    .h_8()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .rounded(radius_small)
                    .px_2()
                    .text_size(px(13.))
                    .text_color(color)
                    .child(slot_probe(measured, child_slot))
                    .children(dot)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(TruncatedText::new(child.label.clone())),
                    )
                    .children(child.badge.clone().map(|badge| {
                        div()
                            .text_size(px(11.))
                            .text_color(colors.faint)
                            .when(metrics.tabular_nums, |badge| badge.font_features(tabular_nums()))
                            .child(badge)
                    }))
                    .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
                    .on_hover(move |hovered, window, cx| {
                        on_hover(hovered, window, cx);
                        if *hovered {
                            state.update(cx, |state, cx| {
                                state.hovering = false;
                                state.set_tip(None);
                                cx.notify();
                            });
                        }
                    })
                    .on_click(move |_, window, cx| {
                        if let Some(on_active_change) = &on_active_change {
                            on_active_change(&child_id, window, cx);
                        }
                        if let Some(on_navigate) = &on_navigate {
                            on_navigate(window, cx);
                        }
                    });
                children = children.child(focus_outline(button, focus_visible, radius_small, colors, metrics, cx));
            }
            let height = measured
                .read(cx)
                .get(LISTS + slot)
                .map_or(0., |list| f32::from(list.size.height));
            div()
                .overflow_hidden()
                .opacity(shown.clamp(0., 1.))
                .when(shown < 1., |list| list.h(px(height * shown.max(0.))))
                .child(
                    // `mt-0.5` as padding, so that the measured height has it.
                    div()
                        .relative()
                        .flex_none()
                        .pt_0p5()
                        .child(slot_probe(measured, LISTS + slot))
                        .child(children),
                )
        });

    div()
        .child(focus_outline(button, focus_visible, radius, colors, metrics, cx))
        .children(list)
}

/// The colors of a [`SidebarTrigger`], as [`SidebarTrigger::colors`] changes them. They start as EasyUI's.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct SidebarTriggerColors {
    /// The icon.
    pub muted: Hsla,
    /// The icon under the pointer.
    pub primary: Hsla,
    /// The ground under the pointer.
    pub hover_background: Hsla,
}

/// The button that opens the drawer of a [`Sidebar`]; only shown below 768px.
#[derive(IntoElement)]
pub struct SidebarTrigger {
    id: ElementId,
    on_click: Option<Handler<ClickEvent>>,
    colors: Option<Edit<SidebarTriggerColors>>,
    breakpoint: f32,
    color_fade: Tween,
    icon: Option<IconFn>,
    selector: Option<SharedString>,
    style: StyleRefinement,
}

impl SidebarTrigger {
    /// The button. `id` tells it apart from the other elements of its parent.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            on_click: None,
            colors: None,
            breakpoint: 768.,
            color_fade: Tween::TAILWIND,
            icon: None,
            selector: None,
            style: StyleRefinement::default(),
        }
    }

    /// Changes the colors of the button.
    pub fn colors(mut self, edit: impl Fn(&mut SidebarTriggerColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// The window width, in px, from which the button is hidden: the same as [`SidebarMetrics::breakpoint`].
    pub fn breakpoint(mut self, breakpoint: f32) -> Self {
        self.breakpoint = breakpoint;
        self
    }

    /// How the icon and the ground change as the pointer comes and goes.
    pub fn color_fade(mut self, fade: Tween) -> Self {
        self.color_fade = fade;
        self
    }

    /// The icon made by the caller, from its size (18px) and its color: in place of [`IconName::PanelLeft`].
    pub fn icon(mut self, icon: impl Fn(Pixels, Hsla) -> AnyElement + 'static) -> Self {
        self.icon = Some(Rc::new(icon));
        self
    }

    /// Names the button for a window test to find it by.
    pub fn selector(mut self, name: impl Into<SharedString>) -> Self {
        self.selector = Some(name.into());
        self
    }

    /// Runs `handler` when the button is clicked (to open the drawer).
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl Styled for SidebarTrigger {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SidebarTrigger {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if window.viewport_size().width >= px(self.breakpoint) {
            return div().hidden().into_any_element();
        }
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let hover = Hover::new(window, cx, key(&self.id, "hover"), self.color_fade);
        let (muted, primary, hover_bg) = if dark {
            (hsla(NEUTRAL_400), hsla(0xffffff), hsla(NEUTRAL_800))
        } else {
            (hsla(NEUTRAL_500), hsla(NEUTRAL_900), hsla(NEUTRAL_100))
        };
        let mut colors = SidebarTriggerColors {
            muted,
            primary,
            hover_background: hover_bg,
        };
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        let (muted, primary, hover_bg) = (colors.muted, colors.primary, colors.hover_background);
        let color = hover.mix(muted, primary);
        let on_click = self.on_click.clone();
        // A `<button>` with no focus class: `index.css`'s outline.
        let focus = keyed_focus(window, cx, key(&self.id, "focus"), true);
        let focus_visible = focus::is_focus_visible(&focus, window, cx);
        let mut button = div()
            .id(self.id.clone())
            .when_some(self.selector.clone(), |el, name| {
                el.debug_selector(move || name.to_string())
            })
            .track_focus(&focus)
            .relative()
            .flex()
            .size_9()
            .items_center()
            .justify_center()
            .rounded(theme.rounded_lg())
            .bg(hover.mix(hover_bg.alpha(0.), hover_bg))
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            .on_hover(hover.listener())
            .on_click(move |event, window, cx| {
                if let Some(on_click) = &on_click {
                    on_click(event, window, cx);
                }
            })
            .child(match &self.icon {
                Some(icon) => icon(px(18.), color),
                None => Icon::new(IconName::PanelLeft)
                    .size(px(18.))
                    .color(color)
                    .into_any_element(),
            });
        button.style().refine(&self.style);
        let radius = button
            .style()
            .corner_radii
            .top_left
            .and_then(|radius| match radius {
                gpui::AbsoluteLength::Pixels(radius) => Some(radius),
                gpui::AbsoluteLength::Rems(_) => None,
            })
            .unwrap_or(theme.rounded_lg());
        button
            .when(focus_visible, |button| {
                button.child(focus::focus_visible(radius, theme.indicator_active))
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::time::Duration;

    use gpui::{Bounds, Modifiers, TestAppContext, VisualTestContext, size};

    use super::*;

    #[test]
    fn velocity_spans_the_last_tenth_of_a_second() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let drag = Drag {
            origin: px(0.),
            dx: -60.,
            active: true,
            samples: vec![(at(0), 0.), (at(50), -10.), (at(160), -40.), (at(200), -60.)],
        };
        // From the point at 50ms, the last one more than 0.1s before the end: -50px in 0.15s.
        assert!((drag.velocity() + 50. / 0.15).abs() < 0.01);
        assert_eq!(elastic(-60.), -30.);
        assert_eq!(elastic(40.), 0.);
    }

    // The drawer is as wide as the metric says, and at most its share of the window.
    #[test]
    fn the_drawer_is_as_wide_as_the_metric_within_its_share_of_the_window() {
        let mut metrics = SidebarMetrics::of();
        assert_eq!(drawer_width(px(1000.), &metrics), px(272.));
        assert_eq!(drawer_width(px(300.), &metrics), px(255.));
        metrics.drawer_width = 400.;
        metrics.drawer_share = 0.5;
        assert_eq!(drawer_width(px(1000.), &metrics), px(400.));
        assert_eq!(drawer_width(px(600.), &metrics), px(300.));
    }

    // The part that stays and the list scroll as one once the list has less than its least room under the part
    // that stays, and not before the parts are measured or when the least room is not set.
    #[test]
    fn the_parts_scroll_together_when_the_list_has_too_little_room() {
        assert!(!scrolls_together(Some(400.), Some(200.), Some(144.)));
        assert!(scrolls_together(Some(300.), Some(200.), Some(144.)));
        assert!(!scrolls_together(Some(344.), Some(200.), Some(144.)));
        assert!(!scrolls_together(None, Some(200.), Some(144.)));
        assert!(!scrolls_together(Some(300.), None, Some(144.)));
        assert!(!scrolls_together(Some(100.), Some(200.), None));
    }

    // The shadow of the part that stays: the line over the shadow, each as clear as the part shown.
    #[test]
    fn the_shadow_the_pinned_part_casts_comes_in_with_its_opacity() {
        let colors = SidebarColors::of(true);
        let half = scrolled_shadows(0.5, &colors);
        assert_eq!(half.len(), 2);
        assert_eq!((half[0].offset.y, half[0].blur_radius), (px(8.), px(8.)));
        assert_eq!(half[1].offset.y, px(1.));
        assert!((half[0].color.a - colors.scroll_edge_shadow.a * 0.5).abs() < 1e-6);
        assert!((half[1].color.a - colors.scroll_edge_line.a * 0.5).abs() < 1e-6);
        assert_eq!(scrolled_shadows(0., &colors)[0].color.a, 0.);
    }

    #[derive(Default)]
    struct Told {
        clicked: RefCell<Vec<String>>,
        keys: RefCell<Vec<String>>,
        active_changed: RefCell<Vec<String>>,
        collapsed_changed: Cell<usize>,
        focus: RefCell<Option<gpui::FocusHandle>>,
        mobile: RefCell<Vec<bool>>,
        /// The color the text of row 8 is drawn in.
        color: Cell<Option<Hsla>>,
        /// Whether row 3 takes its tooltip away as it is pressed.
        tip_hides: Cell<bool>,
        /// Whether row 8 is lit by the caller.
        lit_8: Cell<bool>,
    }

    fn sidebar(told: &Rc<Told>, active: &'static str, rows: usize) -> Sidebar {
        let (clicked, keys, changed, collapsed) = (told.clone(), told.clone(), told.clone(), told.clone());
        Sidebar::new("sb")
            .sections([
                SidebarSection::new([
                    SidebarItem::new("home", "Home").icon(IconName::House),
                    SidebarItem::new("inbox", "Inbox").icon(IconName::Inbox).badge(4),
                ])
                .pinned(true),
                SidebarSection::new([]).title("list").content(move |look, _, _| {
                    let (clicked, keys) = (clicked.clone(), keys.clone());
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .children((0..rows).map(|n| {
                            let (clicked, keys, told_color) = (clicked.clone(), keys.clone(), clicked.clone());
                            let focus = clicked.focus.borrow().clone().filter(|_| n == 2);
                            SidebarRow::new(look, format!("row-{n}"))
                                .when_some(focus, |row, focus| row.focus_handle(&focus))
                                .tip((n == 3).then(|| "tip 3".to_string()))
                                .tip_hides_on_press(told_color.tip_hides.get())
                                .lit(n == 8 && told_color.lit_8.get())
                                .selector(format!("row-{n}"))
                                .focusable(false)
                                .on_click(move |_, _, _| clicked.clicked.borrow_mut().push(format!("row-{n}")))
                                .on_key_down(move |event, _, _| {
                                    keys.keys.borrow_mut().push(event.keystroke.key.clone())
                                })
                                .content({
                                    let told = told_color.clone();
                                    move |color| {
                                        if n == 8 {
                                            told.color.set(Some(color));
                                        }
                                        div().size_0()
                                    }
                                })
                                .child(format!("Row {n}"))
                        }))
                        .into_any_element()
                }),
            ])
            .active_id(active)
            .on_active_change(move |id, _, _| changed.active_changed.borrow_mut().push(id.to_string()))
            .on_collapsed_change(move |_, _, _| collapsed.collapsed_changed.set(collapsed.collapsed_changed.get() + 1))
            .selectors(|s| {
                s.root = Some("root".into());
                s.pinned = Some("pinned".into());
                s.area = Some("area".into());
                s.list = Some("list".into());
                s.item = Some("item".into());
                s.hover = Some("hover".into());
                s.active = Some("active".into());
                s.scroll_edge = Some("edge".into());
                s.drawer = Some("drawer".into());
                s.tip = Some("tip".into());
            })
    }

    /// A window with a sidebar of two pinned items and a list of `rows` rows, 600px tall at the top left. `edit`
    /// changes the sidebar; `scroll` is the list's.
    fn window(
        cx: &mut TestAppContext,
        told: &Rc<Told>,
        active: &'static str,
        rows: usize,
        edit: impl Fn(Sidebar) -> Sidebar + 'static,
    ) -> VisualTestContext {
        let told = told.clone();
        let (_, mut cx) = cx.add_window_view(move |_, _| crate::focus::Holder {
            draw: Rc::new(move || {
                div()
                    .h(px(600.))
                    .flex()
                    .child(edit(sidebar(&told, active, rows)))
                    .into_any_element()
            }),
            keys: Default::default(),
        });
        settle(&mut cx);
        cx
    }

    fn settle(cx: &mut VisualTestContext) {
        cx.run_until_parked_with_frame();
        for _ in 0..3 {
            cx.update(|window, _| window.refresh());
            cx.run_until_parked_with_frame();
        }
    }

    /// Draws, moves the clock of the test on by `millis` (the motions go by it), then draws.
    fn wait(cx: &mut VisualTestContext, millis: u64) {
        settle(cx);
        cx.background_executor().advance_clock(Duration::from_millis(millis));
        settle(cx);
    }

    fn bounds(cx: &mut VisualTestContext, name: &'static str) -> Bounds<Pixels> {
        cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is drawn"))
    }

    fn over(cx: &mut VisualTestContext, name: &'static str) {
        let at = bounds(cx, name).center();
        cx.simulate_mouse_move(at, None, Modifiers::none());
        settle(cx);
    }

    // The pinned part is drawn first and stays; the list is under it, and each has the ground of its own.
    #[gpui::test]
    fn the_pinned_part_is_above_the_list_and_the_ground_under_the_pointer_goes_to_each_part(cx: &mut TestAppContext) {
        let told = Rc::new(Told::default());
        let mut cx = window(cx, &told, "home", 4, |sidebar| sidebar);
        let cx = &mut cx;
        let (pinned, list) = (bounds(cx, "pinned"), bounds(cx, "list"));
        let area = bounds(cx, "area");
        assert!(area.contains(&pinned.origin) && area.contains(&list.origin));
        assert!(pinned.bottom() <= list.top(), "{pinned:?} over {list:?}");
        assert!(bounds(cx, "item-home").bottom() <= pinned.bottom());
        assert!(bounds(cx, "row-0").top() >= list.top());

        // Over a row of the list: the ground is in the list, level with the row.
        over(cx, "row-2");
        let row = bounds(cx, "row-2");
        let ground = bounds(cx, "hover-list");
        assert_eq!(ground.origin.y, row.origin.y);
        assert_eq!(ground.size.height, row.size.height);
        assert_eq!(ground.size.width, row.size.width);
        assert!(
            cx.debug_bounds("hover-pinned").is_none(),
            "none for the pinned part yet"
        );

        // Over an item of the pinned part: it goes there, and the list's stays where it was to fade.
        over(cx, "item-inbox");
        let item = bounds(cx, "item-inbox");
        let ground = bounds(cx, "hover-pinned");
        assert_eq!(ground.origin.y, item.origin.y);
        assert_eq!(ground.size.height, item.size.height);
        assert_eq!(bounds(cx, "hover-list").origin.y, row.origin.y);
    }

    // The ground of the open row is drawn in it, level with it; an item that is open has the ground too.
    #[gpui::test]
    fn the_ground_of_the_open_row_is_the_rows(cx: &mut TestAppContext) {
        let told = Rc::new(Told::default());
        let mut cx = window(cx, &told, "row-1", 4, |sidebar| sidebar);
        let cx = &mut cx;
        assert_eq!(bounds(cx, "active"), bounds(cx, "row-1"));
    }

    #[gpui::test]
    fn the_ground_of_the_open_item_is_the_items(cx: &mut TestAppContext) {
        let told = Rc::new(Told::default());
        let mut cx = window(cx, &told, "inbox", 4, |sidebar| sidebar);
        let cx = &mut cx;
        assert_eq!(bounds(cx, "active"), bounds(cx, "item-inbox"));
    }

    // A row the caller lays in is clicked as any element, and its focus and keys are the caller's: with no focus of its
    // own it is no tab stop, and the keys of the handle it is given reach its handler.
    #[gpui::test]
    fn a_row_takes_the_clicks_and_the_keys_the_caller_gives_it(cx: &mut TestAppContext) {
        let told = Rc::new(Told::default());
        let mut cx = window(cx, &told, "home", 4, |sidebar| sidebar);
        let cx = &mut cx;
        let at = bounds(cx, "row-2").center();
        cx.simulate_click(at, Modifiers::none());
        assert_eq!(*told.clicked.borrow(), ["row-2"]);

        let handle = cx.update(|_, cx| cx.focus_handle());
        *told.focus.borrow_mut() = Some(handle.clone());
        settle(cx);
        cx.update(|window, cx| window.focus(&handle, cx));
        cx.simulate_keystrokes("enter down");
        assert_eq!(*told.keys.borrow(), ["enter", "down"]);
        // Nothing of the sidebar took the keys: the row moves no focus and opens nothing itself.
        assert!(told.active_changed.borrow().is_empty());
    }

    // While the list is scrolled under the pinned part, a shadow falls on it; at the top, none.
    #[gpui::test]
    fn the_pinned_part_casts_a_shadow_once_the_list_is_scrolled(cx: &mut TestAppContext) {
        let told = Rc::new(Told::default());
        let scroll = ScrollHandle::new();
        let mut cx = window(cx, &told, "home", 40, {
            let scroll = scroll.clone();
            move |sidebar| {
                sidebar.scroll_handle(&scroll).metrics(|m| {
                    m.scroll_edge = true;
                    m.list_min_height = Some(100.);
                })
            }
        });
        let cx = &mut cx;
        assert!(cx.debug_bounds("edge").is_none());
        scroll.set_offset(point(px(0.), px(-60.)));
        // The shadow is eased in over 150ms.
        wait(cx, 800);
        let edge = bounds(cx, "edge");
        let list = bounds(cx, "list");
        assert_eq!(edge.origin.x, list.origin.x);
        assert_eq!(edge.size.width, list.size.width);
        assert_eq!(edge.bottom(), list.top());
        scroll.set_offset(point(px(0.), px(0.)));
        wait(cx, 800);
        assert!(cx.debug_bounds("edge").is_none());
    }

    // The shadow comes in over 150ms; with `animated(false)` it is there in the frame the list is scrolled, and gone in
    // the frame it is not.
    #[gpui::test]
    fn the_shadow_the_pinned_part_casts_is_at_once_when_the_sidebar_does_not_move(cx: &mut TestAppContext) {
        for animated in [true, false] {
            let told = Rc::new(Told::default());
            let scroll = ScrollHandle::new();
            let mut cx = window(cx, &told, "home", 40, {
                let scroll = scroll.clone();
                move |sidebar| {
                    sidebar.animated(animated).scroll_handle(&scroll).metrics(|m| {
                        m.scroll_edge = true;
                        m.list_min_height = Some(100.);
                    })
                }
            });
            let cx = &mut cx;
            settle(cx);
            scroll.set_offset(point(px(0.), px(-60.)));
            // No time has gone by on the test's clock.
            settle(cx);
            assert_eq!(
                cx.debug_bounds("edge").is_some(),
                !animated,
                "scrolled, animated: {animated}"
            );
            wait(cx, 800);
            assert!(cx.debug_bounds("edge").is_some());
            scroll.set_offset(point(px(0.), px(0.)));
            settle(cx);
            assert_eq!(
                cx.debug_bounds("edge").is_none(),
                !animated,
                "back, animated: {animated}"
            );
        }
    }

    // With too little room for the list, the pinned part and the list scroll as one by the caller's handle.
    #[gpui::test]
    fn with_too_little_room_the_pinned_part_scrolls_with_the_list(cx: &mut TestAppContext) {
        let told = Rc::new(Told::default());
        let scroll = ScrollHandle::new();
        let mut cx = window(cx, &told, "home", 40, {
            let scroll = scroll.clone();
            move |sidebar| {
                sidebar
                    .scroll_handle(&scroll)
                    .metrics(|m| m.list_min_height = Some(10_000.))
            }
        });
        let cx = &mut cx;
        let top = bounds(cx, "pinned").origin.y;
        scroll.set_offset(point(px(0.), px(-50.)));
        settle(cx);
        assert_eq!(bounds(cx, "pinned").origin.y, top - px(50.));
    }

    // With room, the pinned part stays and the list scrolls under it.
    #[gpui::test]
    fn with_room_the_pinned_part_stays_while_the_list_scrolls(cx: &mut TestAppContext) {
        let told = Rc::new(Told::default());
        let scroll = ScrollHandle::new();
        let mut cx = window(cx, &told, "home", 40, {
            let scroll = scroll.clone();
            move |sidebar| {
                sidebar
                    .scroll_handle(&scroll)
                    .metrics(|m| m.list_min_height = Some(100.))
            }
        });
        let cx = &mut cx;
        let top = bounds(cx, "pinned").origin.y;
        scroll.set_offset(point(px(0.), px(-50.)));
        settle(cx);
        assert_eq!(bounds(cx, "pinned").origin.y, top);
    }

    // The width follows the metric at once while the caller drags the edge, and by the spring otherwise.
    #[gpui::test]
    fn the_width_follows_the_metric_at_once_while_it_is_dragged(cx: &mut TestAppContext) {
        let told = Rc::new(Told::default());
        let width = Rc::new(Cell::new(248.));
        let follows = Rc::new(Cell::new(true));
        let mut cx = window(cx, &told, "home", 2, {
            let (width, follows) = (width.clone(), follows.clone());
            move |sidebar| {
                let width = width.get();
                sidebar
                    .width_follows(follows.get())
                    .metrics(move |m| m.expanded_width = width)
            }
        });
        let cx = &mut cx;
        assert_eq!(bounds(cx, "root").size.width, px(248.));
        width.set(300.);
        settle(cx);
        assert_eq!(bounds(cx, "root").size.width, px(300.));
        // Not dragged: the spring takes it there over time, so it is not there in the next frame.
        follows.set(false);
        width.set(200.);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked_with_frame();
        assert!(bounds(cx, "root").size.width > px(200.));
    }

    // The keys of the window fold the sidebar unless the metric turns them off.
    #[gpui::test]
    fn the_window_keys_fold_the_sidebar_unless_they_are_turned_off(cx: &mut TestAppContext) {
        let told = Rc::new(Told::default());
        let mut cx = window(cx, &told, "home", 2, |sidebar| sidebar);
        let cx = &mut cx;
        cx.simulate_keystrokes("cmd-b");
        assert_eq!(told.collapsed_changed.get(), 1);
    }

    #[gpui::test]
    fn the_window_keys_can_be_turned_off(cx: &mut TestAppContext) {
        let told = Rc::new(Told::default());
        let mut cx = window(cx, &told, "home", 2, |sidebar| {
            sidebar.metrics(|m| m.window_keys = false)
        });
        let cx = &mut cx;
        cx.simulate_keystrokes("cmd-b");
        assert_eq!(told.collapsed_changed.get(), 0);
    }

    // The collapse button is in the foot unless the metric takes it away.
    #[gpui::test]
    fn the_collapse_button_is_in_the_foot_unless_the_metric_takes_it_away(cx: &mut TestAppContext) {
        let told = Rc::new(Told::default());
        let mut cx = window(cx, &told, "home", 2, |sidebar| {
            sidebar.selectors(|s| s.toggle = Some("toggle".into()))
        });
        let cx = &mut cx;
        assert!(cx.debug_bounds("toggle").is_some());
    }

    #[gpui::test]
    fn the_collapse_button_can_be_taken_away(cx: &mut TestAppContext) {
        let told = Rc::new(Told::default());
        let mut cx = window(cx, &told, "home", 2, |sidebar| {
            sidebar
                .selectors(|s| s.toggle = Some("toggle".into()))
                .metrics(|m| m.collapse_button = false)
        });
        let cx = &mut cx;
        assert!(cx.debug_bounds("toggle").is_none());
    }

    // A narrow window shows the drawer, as wide as the metric says.
    #[gpui::test]
    fn a_narrow_window_shows_the_drawer_as_wide_as_the_metric_says(cx: &mut TestAppContext) {
        let told = Rc::new(Told::default());
        let mut cx = window(cx, &told, "home", 2, |sidebar| sidebar.mobile_open(true));
        let cx = &mut cx;
        cx.simulate_resize(size(px(500.), px(600.)));
        wait(cx, 800);
        assert_eq!(bounds(cx, "drawer").size.width, px(272.));
    }

    #[gpui::test]
    fn the_drawer_is_as_wide_as_the_metric(cx: &mut TestAppContext) {
        let told = Rc::new(Told::default());
        let mut cx = window(cx, &told, "home", 2, |sidebar| {
            sidebar.mobile_open(true).metrics(|m| m.drawer_width = 400.)
        });
        let cx = &mut cx;
        cx.simulate_resize(size(px(500.), px(600.)));
        wait(cx, 800);
        assert_eq!(bounds(cx, "drawer").size.width, px(400.));
    }

    // The tooltip is the caller's face, at the right of the row it tells of, level with its middle; a row that tells
    // nothing has none.
    #[gpui::test]
    fn the_tooltip_is_the_callers_face_beside_the_row(cx: &mut TestAppContext) {
        let told = Rc::new(Told::default());
        let mut cx = window(cx, &told, "home", 4, |sidebar| {
            sidebar.tip_face(|label| div().w(px(40.)).h(px(20.)).child(label.clone()).into_any_element())
        });
        let cx = &mut cx;
        over(cx, "row-1");
        assert!(cx.debug_bounds("tip").is_none());
        over(cx, "row-3");
        wait(cx, 800);
        let (row, tip) = (bounds(cx, "row-3"), bounds(cx, "tip"));
        assert_eq!(tip.origin.x, row.right() + px(10.));
        assert_eq!(tip.center().y, row.center().y);
        assert_eq!(tip.size, size(px(40.), px(20.)));
        // Gone with the pointer.
        cx.simulate_mouse_move(point(px(900.), px(300.)), None, Modifiers::none());
        wait(cx, 800);
        assert!(cx.debug_bounds("tip").is_none());
    }

    // Where two rows overlap, only the one drawn over the other takes the pointer: its click, its press, and the ground
    // that glides to it.
    #[gpui::test]
    fn where_rows_overlap_only_the_one_on_top_takes_the_pointer(cx: &mut TestAppContext) {
        let told = Rc::new(Told::default());
        let mut cx = window(cx, &told, "home", 2, {
            let told = told.clone();
            move |sidebar| {
                let told = told.clone();
                sidebar.sections([SidebarSection::new([]).content(move |look, _, _| {
                    let (a, b, c) = (told.clone(), told.clone(), told.clone());
                    div()
                        .child(
                            SidebarRow::new(look, "under")
                                .selector("under")
                                .focusable(false)
                                .on_click(move |_, _, _| a.clicked.borrow_mut().push("under".into()))
                                .on_mouse_down(MouseButton::Right, move |_, _, _| {
                                    b.keys.borrow_mut().push("under-press".into())
                                })
                                .child("Under"),
                        )
                        // 18px up, over the lower half of the row above.
                        .child(
                            div().mt(px(-18.)).child(
                                SidebarRow::new(look, "over")
                                    .selector("over")
                                    .focusable(false)
                                    .on_click(move |_, _, _| c.clicked.borrow_mut().push("over".into()))
                                    .child("Over"),
                            ),
                        )
                        .into_any_element()
                })])
            }
        });
        let cx = &mut cx;
        let (under, over_row) = (bounds(cx, "under"), bounds(cx, "over"));
        assert!(over_row.top() < under.bottom(), "they overlap");
        // In both, near the bottom of the row under.
        let at = point(under.center().x, under.bottom() - px(4.));
        cx.simulate_mouse_move(at, None, Modifiers::none());
        settle(cx);
        let ground = bounds(cx, "hover-list");
        assert_eq!(ground.origin.y, over_row.origin.y, "the ground is the row on top's");
        cx.simulate_click(at, Modifiers::none());
        cx.simulate_event(gpui::MouseDownEvent {
            position: at,
            modifiers: Modifiers::none(),
            button: MouseButton::Right,
            click_count: 1,
            first_mouse: false,
        });
        assert_eq!(*told.clicked.borrow(), ["over"]);
        assert!(told.keys.borrow().is_empty(), "the press is not the row under's");
        // Above the row on top, only the row under is there.
        let at = point(under.center().x, under.top() + px(4.));
        cx.simulate_mouse_move(at, None, Modifiers::none());
        // The ground glides there by the spring.
        wait(cx, 1000);
        assert_eq!(bounds(cx, "hover-list").origin.y, under.origin.y);
    }

    // The tooltip with its own curve for the slide: the opacity goes along the tip's easing, the slide along the other
    // one, and leaving only fades.
    #[test]
    fn the_tooltip_slides_along_a_curve_of_its_own_when_it_is_given_one() {
        let mut metrics = SidebarMetrics::of();
        // By default, one curve (the presence's progress) for both.
        assert_eq!(tip_look(&metrics, true, 0.5), (0.5, -2.));
        assert_eq!(tip_look(&metrics, false, 0.5), (0.5, 0.));
        metrics.tip = Tween::new(0.12, Easing::EASE_OUT);
        metrics.tip_slide = Some(Easing::EASE_IN_OUT);
        let (opacity, offset) = tip_look(&metrics, true, 0.25);
        assert_eq!(opacity, Easing::EASE_OUT.apply(0.25));
        assert_eq!(offset, -4. * (1. - Easing::EASE_IN_OUT.apply(0.25)));
        assert!(opacity > 0.25 && offset < -3., "the opacity is ahead of the slide");
        assert_eq!(tip_look(&metrics, true, 1.), (1., 0.));
        // Leaving: `1 - easeOut(t)` of the time that went, with no slide.
        let (opacity, offset) = tip_look(&metrics, false, 0.75);
        assert_eq!(opacity, 1. - Easing::EASE_OUT.apply(0.25));
        assert_eq!(offset, 0.);
        assert_eq!(tip_look(&metrics, false, 0.).0, 0.);
    }

    // The badges' digits are as wide as each other by OpenType's `tnum`.
    #[test]
    fn the_badges_digits_are_of_the_tnum_feature() {
        assert_eq!(
            tabular_nums().tag_value_list(),
            [(gpui::FontFeatureTag::expect_valid(*b"tnum"), 1)]
        );
    }

    // The backdrop of the drawer closes it as the press lands when the metric says so, and otherwise once the press
    // is let go over it.
    #[gpui::test]
    fn the_backdrop_closes_the_drawer_as_it_is_pressed_if_the_metric_says_so(cx: &mut TestAppContext) {
        for on_press in [false, true] {
            let told = Rc::new(Told::default());
            let mut cx = window(cx, &told, "home", 2, {
                let told = told.clone();
                move |sidebar| {
                    let told = told.clone();
                    sidebar
                        .mobile_open(true)
                        .on_mobile_open_change(move |open, _, _| told.mobile.borrow_mut().push(*open))
                        .metrics(move |m| m.drawer_closes_on_press = on_press)
                        .selectors(|s| {
                            s.backdrop = Some("backdrop".into());
                            s.drawer = Some("drawer".into());
                        })
                }
            });
            let cx = &mut cx;
            cx.simulate_resize(size(px(500.), px(600.)));
            wait(cx, 800);
            let at = point(px(450.), px(300.));
            assert!(!bounds(cx, "drawer").contains(&at));
            cx.simulate_event(gpui::MouseDownEvent {
                position: at,
                modifiers: Modifiers::none(),
                button: MouseButton::Left,
                click_count: 1,
                first_mouse: false,
            });
            settle(cx);
            assert_eq!(
                told.mobile.borrow().len(),
                usize::from(on_press),
                "on press: {on_press}"
            );
            cx.simulate_event(gpui::MouseUpEvent {
                position: at,
                modifiers: Modifiers::none(),
                button: MouseButton::Left,
                click_count: 1,
            });
            settle(cx);
            // Once pressed, closed once: the click after the press does not close it again.
            assert_eq!(*told.mobile.borrow(), [false; 1], "on press: {on_press}");
        }
    }

    // The drawer's spring moves the part of it in the window, 0 to 1. framer-motion would take it over px (finer
    // thresholds of rest for a move of 5 or more), but it comes to rest at the same step, 50ms, for every width the
    // drawer can have, so the part and the px are the same motion.
    #[test]
    fn the_drawers_spring_comes_to_rest_at_the_same_time_over_its_part_and_over_its_px() {
        let by_part = SPRING.settle_time(0., 1., 0.);
        for width in (180..=360).step_by(4) {
            assert_eq!(SPRING.settle_time(0., width as f32, 0.), by_part, "{width}");
        }
    }

    // What the caller draws in a section and in the foot is made with the window and the app: from state the caller
    // keeps in the app, and from state of its own in the window; the foot also gets the look of the frame.
    #[gpui::test]
    fn the_content_and_the_foot_are_made_with_the_window_and_the_app(cx: &mut TestAppContext) {
        struct Mine(&'static str);
        impl gpui::Global for Mine {}
        let told = Rc::new(Told::default());
        cx.update(|cx| cx.set_global(Mine("hello")));
        let mut cx = window(cx, &told, "home", 2, |sidebar| {
            sidebar
                .sections([SidebarSection::new([]).content(|_, window, cx| {
                    let word = cx.global::<Mine>().0;
                    let frames = window.use_keyed_state("mine-frames", cx, |_, _| 0usize);
                    frames.update(cx, |frames, _| *frames += 1);
                    div()
                        .id("mine")
                        .debug_selector(|| "mine".into())
                        .child(word)
                        .into_any_element()
                })])
                .footer_with(|look, window, cx| {
                    let word = cx.global::<Mine>().0;
                    let _ = window.use_keyed_state("mine-foot", cx, |_, _| 0usize);
                    div()
                        .debug_selector(|| "mine-foot".into())
                        .w(px(if look.collapsed { 10. } else { 30. }))
                        .h(px(10.))
                        .child(word)
                        .into_any_element()
                })
        });
        let cx = &mut cx;
        settle(cx);
        assert_eq!(bounds(cx, "mine-foot").size.width, px(30.));
        assert!(cx.debug_bounds("mine").is_some());
    }

    // The names of the rows and items the hover tests look for.
    fn name(prefix: &str, n: usize) -> &'static str {
        Box::leak(format!("{prefix}{n}").into_boxed_str())
    }

    // The row or item whose bounds hold `at`, of the `count` named `prefix` and a number.
    fn under(cx: &mut VisualTestContext, prefix: &str, count: usize, at: gpui::Point<Pixels>) -> Option<usize> {
        (0..count).find(|n| {
            cx.debug_bounds(name(prefix, *n))
                .is_some_and(|bounds| bounds.contains(&at))
        })
    }

    // The ground under the pointer is at the row or item the pointer is over, also once the list scrolls under a pointer
    // that does not move, and after a key is pressed: as a browser's `:hover`.
    #[gpui::test]
    fn the_ground_goes_to_what_comes_under_a_still_pointer_and_stays_as_a_key_is_pressed(cx: &mut TestAppContext) {
        for items in [false, true] {
            let told = Rc::new(Told::default());
            let scroll = ScrollHandle::new();
            let mut cx = window(cx, &told, "home", 30, {
                let scroll = scroll.clone();
                move |sidebar| {
                    let sidebar = sidebar
                        .scroll_handle(&scroll)
                        .metrics(|m| m.list_min_height = Some(100.));
                    if !items {
                        return sidebar;
                    }
                    sidebar.sections([
                        SidebarSection::new([SidebarItem::new("home", "Home").icon(IconName::House)]).pinned(true),
                        SidebarSection::new(
                            (0..30)
                                .map(|n| SidebarItem::new(format!("n{n}"), format!("Item {n}")).icon(IconName::Inbox))
                                .collect::<Vec<_>>(),
                        ),
                    ])
                }
            });
            let cx = &mut cx;
            let prefix = if items { "item-n" } else { "row-" };
            settle(cx);
            let muted = told.color.get().filter(|_| !items).unwrap_or_default();
            let at = bounds(cx, name(prefix, 5)).center();
            cx.simulate_mouse_move(at, None, Modifiers::none());
            wait(cx, 1000);
            assert_eq!(
                bounds(cx, "hover-list").origin.y,
                bounds(cx, name(prefix, 5)).origin.y,
                "items: {items}"
            );
            // The list scrolls three rows under the pointer, which stays.
            let row = bounds(cx, name(prefix, 6)).origin.y - bounds(cx, name(prefix, 5)).origin.y;
            scroll.set_offset(point(px(0.), -row * 3.));
            wait(cx, 1000);
            let now = under(cx, prefix, 30, at).expect("a row is under the pointer");
            assert_eq!(now, 8, "items: {items}");
            assert_eq!(
                bounds(cx, "hover-list").origin.y,
                bounds(cx, name(prefix, now)).origin.y,
                "items: {items}"
            );
            if !items {
                let lit = told.color.get().expect("row 8 is drawn");
                assert_ne!(lit, muted, "the text of the row under the pointer is lit");
            }
            // A key does not take the ground away, nor the text its light.
            cx.simulate_event(gpui::KeyDownEvent {
                keystroke: gpui::Keystroke::parse("shift").unwrap(),
                is_held: false,
                prefer_character_input: false,
            });
            wait(cx, 1000);
            assert_eq!(
                bounds(cx, "hover-list").origin.y,
                bounds(cx, name(prefix, now)).origin.y,
                "key, items: {items}"
            );
            if !items {
                assert_ne!(told.color.get().unwrap(), muted, "the text stays lit");
            }
        }
    }

    // What marks a row the keyboard brought the focus to: the ring and the outline by default; a thin ring inside the
    // row alone, or none, as the metrics say.
    #[test]
    fn the_marks_of_the_focus_are_as_the_metrics_say() {
        let mut metrics = SidebarMetrics::of();
        let marks = |metrics: &SidebarMetrics| options::focus_marks(px(10.), metrics, gpui::red(), gpui::blue()).len();
        assert_eq!(marks(&metrics), 2);
        metrics.ring_width = 1.;
        metrics.ring_inset = true;
        metrics.focus_indicator = false;
        assert_eq!(marks(&metrics), 1);
        metrics.ring_width = 0.;
        assert_eq!(marks(&metrics), 0);
    }

    // A row that takes its tooltip away as it is pressed shows none until the pointer has left it and come back; one
    // that does not keeps it.
    #[gpui::test]
    fn a_pressed_row_shows_no_tooltip_until_the_pointer_has_come_back_if_it_says_so(cx: &mut TestAppContext) {
        for hides in [false, true] {
            let told = Rc::new(Told::default());
            told.tip_hides.set(hides);
            let mut cx = window(cx, &told, "home", 4, |sidebar| {
                sidebar.tip_face(|label| div().w(px(40.)).h(px(20.)).child(label.clone()).into_any_element())
            });
            let cx = &mut cx;
            over(cx, "row-3");
            wait(cx, 800);
            assert!(cx.debug_bounds("tip").is_some(), "shown, hides: {hides}");
            let at = bounds(cx, "row-3").center();
            cx.simulate_event(gpui::MouseDownEvent {
                position: at,
                modifiers: Modifiers::none(),
                button: MouseButton::Left,
                click_count: 1,
                first_mouse: false,
            });
            wait(cx, 800);
            assert_eq!(cx.debug_bounds("tip").is_none(), hides, "pressed, hides: {hides}");
            cx.simulate_event(gpui::MouseUpEvent {
                position: at,
                modifiers: Modifiers::none(),
                button: MouseButton::Left,
                click_count: 1,
            });
            wait(cx, 800);
            assert_eq!(cx.debug_bounds("tip").is_none(), hides, "let go, hides: {hides}");
            // Out of the row, and back.
            over(cx, "row-1");
            over(cx, "row-3");
            wait(cx, 800);
            assert!(cx.debug_bounds("tip").is_some(), "back, hides: {hides}");
        }
    }

    // While the hover is off, no ground or tooltip shows and no row is lit by the pointer, only one the caller lights;
    // when it is on, they go to the row the pointer is over.
    #[gpui::test]
    fn no_ground_nor_tooltip_shows_while_the_hover_is_off(cx: &mut TestAppContext) {
        let told = Rc::new(Told::default());
        let off = Rc::new(Cell::new(false));
        let mut cx = window(cx, &told, "home", 12, {
            let off = off.clone();
            move |sidebar| {
                sidebar
                    .hover_enabled(!off.get())
                    .tip_face(|label| div().w(px(40.)).h(px(20.)).child(label.clone()).into_any_element())
            }
        });
        let cx = &mut cx;
        settle(cx);
        let muted = told.color.get().expect("row 8 is drawn");
        let at = bounds(cx, "row-8").center();
        cx.simulate_mouse_move(at, None, Modifiers::none());
        wait(cx, 1000);
        let lit = told.color.get().unwrap();
        assert_ne!(lit, muted, "the pointer lights the row under it");
        let at = bounds(cx, "row-3").center();
        cx.simulate_mouse_move(at, None, Modifiers::none());
        wait(cx, 1000);
        assert!(cx.debug_bounds("tip").is_some());
        // Off: the tooltip goes, and the text of the row goes out, over row 3 as under the pointer.
        off.set(true);
        wait(cx, 1000);
        assert!(cx.debug_bounds("tip").is_none());
        assert_eq!(told.color.get().unwrap(), muted);
        let at = bounds(cx, "row-8").center();
        cx.simulate_mouse_move(at, None, Modifiers::none());
        wait(cx, 1000);
        assert_eq!(told.color.get().unwrap(), muted, "not lit by the pointer");
        let at = bounds(cx, "row-3").center();
        cx.simulate_mouse_move(at, None, Modifiers::none());
        wait(cx, 1000);
        assert!(cx.debug_bounds("tip").is_none(), "no tooltip");
        // The caller lights a row.
        told.lit_8.set(true);
        wait(cx, 1000);
        assert_eq!(told.color.get().unwrap(), lit, "lit by the caller");
        told.lit_8.set(false);
        // On: the tooltip is at the row the pointer is over.
        off.set(false);
        wait(cx, 1000);
        assert!(cx.debug_bounds("tip").is_some(), "the tooltip comes back to row 3");
        assert_eq!(told.color.get().unwrap(), muted);
    }
}
