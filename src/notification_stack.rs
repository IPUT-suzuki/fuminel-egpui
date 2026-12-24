//! EasyUI's Notification Stack (<https://easyui.site/components/notification-stack>): notifications stacked as cards,
//! each behind the one before it, that expand into a list; a card dragged right far enough is dismissed.
//!
//! The stack keeps its notifications: it starts from [`NotificationStack::initial_notifications`], and its header
//! adds a sample one ("+ Simulate") and expands or stacks the cards.
//!
//! # EasyUI との違い
//!
//! - A card's `scale` (smaller for each card behind, 0.95 entering and 0.9 leaving) is drawn by narrowing and
//!   shortening the card about its middle without shrinking its content, which the card clips: GPUI cannot scale a
//!   `div` and its text.
//! - A card let go without being dismissed stays where it was dropped, inside its 0 to 100px, with no momentum
//!   (framer-motion's `dragMomentum`) after it.
//! - The stack is as wide as `max-w-sm` (384px) lets it, also while the cards are stacked; on easyui.site it is then
//!   as wide as its header.
//!
//! A page that keeps its notifications itself (Gasho's home) gives them with [`NotificationStack::notifications`]
//! and hears of a card read or opened by [`NotificationStack::on_dismiss`] and [`NotificationStack::on_select`];
//! [`NotificationStack::colors`], [`metrics`](NotificationStack::metrics), [`labels`](NotificationStack::labels) and
//! [`selectors`](NotificationStack::selectors) change how it looks and is named, and start as EasyUI's.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use web_time::{Instant, SystemTime, UNIX_EPOCH};

use gpui::{
    AnyElement, App, ClickEvent, CursorStyle, ElementId, Entity, FocusHandle, FontWeight, Hsla, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Pixels, Point, Refineable, RenderOnce, SharedString, StyleRefinement,
    Styled, Window, div, prelude::*, px, relative, rgb,
};

use crate::focus::{is_focus_visible, keyed_focus};
use crate::icon::{Icon, IconName};
use crate::layout;
use crate::motion::Tween;
use crate::motion::{self, Spring};
use crate::overlay::{Ring, SpringValue, child_id, focus_rings};
use crate::tailwind::TailwindText;
use crate::theme::{ActiveTheme, Theme};
use {crate::pointer, crate::tailwind::TailwindShadow};

/// The kind of a [`NotificationItem`] (EasyUI's `type`): the icon at its left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum NotificationKind {
    /// A white check in a circle.
    Success,
    /// A light gray "i" (also the icon of a notification with no kind).
    Info,
    /// A gray "!" in a circle.
    Warning,
}

/// A notification of a [`NotificationStack`].
#[derive(Clone, Debug, PartialEq)]
pub struct NotificationItem {
    /// Tells it apart from the others.
    pub id: SharedString,
    /// The heading.
    pub title: SharedString,
    /// The text under the heading.
    pub description: SharedString,
    /// Its icon.
    pub kind: Option<NotificationKind>,
    /// When it came ("2m ago"), next to the heading.
    pub time: Option<SharedString>,
}

impl NotificationItem {
    /// A notification with no kind and no time.
    pub fn new(
        id: impl Into<SharedString>,
        title: impl Into<SharedString>,
        description: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            description: description.into(),
            kind: None,
            time: None,
        }
    }

    /// Its icon.
    pub fn kind(mut self, kind: NotificationKind) -> Self {
        self.kind = Some(kind);
        self
    }

    /// When it came.
    pub fn time(mut self, time: impl Into<SharedString>) -> Self {
        self.time = Some(time.into());
        self
    }
}

/// EasyUI's three sample notifications, the default of [`NotificationStack::initial_notifications`].
pub fn sample_notifications() -> Vec<NotificationItem> {
    vec![
        NotificationItem::new(
            "1",
            "Deployment Successful",
            "Production build v2.4.0 deployed to edge nodes.",
        )
        .kind(NotificationKind::Success)
        .time("Just now"),
        NotificationItem::new(
            "2",
            "Component Synced",
            "magnetic-button synced from EasyUI GitHub registry.",
        )
        .kind(NotificationKind::Info)
        .time("2m ago"),
        NotificationItem::new("3", "API Limit Warning", "85% of monthly request quota utilized.")
            .kind(NotificationKind::Warning)
            .time("10m ago"),
    ]
}

/// How the cards lie while stacked, and how tall the list is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum StackLayout {
    /// EasyUI's: each card behind is narrower and shorter by its `scale`, about its middle, and the list is as tall
    /// as [`NotificationStackMetrics::list_min_height`].
    #[default]
    EasyUI,
    /// Each card behind is narrower only, and as tall as the first card, cut there; the list is as tall as the first
    /// card and the cards' offsets behind it.
    FirstCard,
}

/// The colors of a [`NotificationStack`], as [`NotificationStack::colors`] changes them. They start as EasyUI's.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct NotificationStackColors {
    /// The ground of a card, and of the empty list's box.
    pub card_background: Hsla,
    /// The border of a card, and of the empty list's box.
    pub card_border: Hsla,
    /// The border of a card under the pointer.
    pub card_border_hover: Hsla,
    /// The heading of a card.
    pub title: Hsla,
    /// The time next to it.
    pub time: Hsla,
    /// The text under the heading.
    pub description: Hsla,
    /// The icon of a [`NotificationKind::Success`] notification.
    pub success_icon: Hsla,
    /// The icon of a [`NotificationKind::Info`] notification, and of one with no kind.
    pub info_icon: Hsla,
    /// The icon of a [`NotificationKind::Warning`] notification.
    pub warning_icon: Hsla,
    /// The × of a card.
    pub dismiss: Hsla,
    /// The × of a card under the pointer.
    pub dismiss_hover: Hsla,
    /// The title of the list ("Notifications (3)").
    pub heading: Hsla,
    /// The bell before it.
    pub heading_icon: Hsla,
    /// The "Expand" or "Stack" button, and the "Mark all read" one.
    pub action: Hsla,
    /// The same under the pointer.
    pub action_hover: Hsla,
    /// The "+ Simulate" button.
    pub simulate: Hsla,
    /// The same under the pointer.
    pub simulate_hover: Hsla,
    /// The text of the empty list's box.
    pub empty: Hsla,
    /// The ring (or border, with [`NotificationStackMetrics::focus_as_border`]) of what a key has the focus on.
    pub focus_ring: Hsla,
}

impl NotificationStackColors {
    fn of(theme: &Theme) -> Self {
        Self {
            card_background: theme.surface,
            card_border: theme.border,
            card_border_hover: theme.border_hover,
            title: theme.text_primary,
            time: theme.text_subtle,
            description: theme.text_secondary,
            success_icon: hex(0xffffff),
            info_icon: hex(0xececec),
            warning_icon: theme.text_secondary,
            dismiss: theme.text_subtle,
            dismiss_hover: theme.text_primary,
            heading: theme.text_secondary,
            heading_icon: theme.text_subtle,
            action: theme.text_subtle,
            action_hover: theme.text_secondary,
            simulate: theme.text_primary,
            simulate_hover: hex(0xffffff),
            empty: theme.text_subtle,
            focus_ring: theme.indicator_active,
        }
    }
}

/// The sizes and ways of a [`NotificationStack`], as [`NotificationStack::metrics`] changes them. They start as
/// EasyUI's.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct NotificationStackMetrics {
    /// The widest the stack goes, in px. `None` leaves it as wide as its parent.
    pub max_width: Option<f32>,
    /// How tall the list of cards is at the least, in px (`min-h-[140px]`); while stacked, with
    /// [`StackLayout::EasyUI`], also how tall it is.
    pub list_min_height: f32,
    /// How the cards behind lie while stacked.
    pub stack_layout: StackLayout,
    /// The space between the cards spread one under another, in px. `None` is EasyUI's: each card 74px lower for each
    /// before it, on top of its place in the list.
    pub spread_gap: Option<f32>,
    /// How far a card is dragged to the right with the pointer following it freely, in px (`dragConstraints`).
    pub drag_limit: f32,
    /// How far a card follows the pointer past its constraints, as a part of that distance (`dragElastic`).
    pub drag_elastic: f32,
    /// How far to the right the pointer goes, from where it was pressed, to dismiss the card, in px.
    pub dismiss_distance: f32,
    /// How far the pointer goes before a press becomes a drag, in px (framer-motion's `distanceThreshold`); 0 makes
    /// it one at once.
    pub drag_distance: f32,
    /// Whether a card let go is thrown on by the speed of the pointer, and one pressed stops where it is (framer-motion's
    /// `dragMomentum`). By default it stays where it was let go, inside its constraints.
    pub drag_throw: bool,
    /// The space between a card's icon and its text, in px.
    pub icon_gap: f32,
    /// The line height of the text under the heading, as a multiple of its size. `None` leaves it as the parents give
    /// it.
    pub description_line_height: Option<f32>,
    /// How many lines the text under the heading takes at the most, cut with an ellipsis. `None` takes all it needs.
    pub description_lines: Option<usize>,
    /// Whether the heading of a card stays on one line, cut with an ellipsis, with the time after it at its own width.
    pub title_ellipsis: bool,
    /// Whether the buttons of the heading and the cards are boxes of a 1px border that takes the color of the focus
    /// ring while a key has the focus, in place of a ring drawn outside them.
    pub focus_as_border: bool,
    /// The space between the buttons at the right of the heading, in px.
    pub actions_gap: f32,
    /// The "Expand" or "Stack" button shows from this many notifications (0: always).
    pub toggle_from: usize,
}

impl NotificationStackMetrics {
    fn of() -> Self {
        Self {
            max_width: Some(384.),
            list_min_height: 140.,
            stack_layout: StackLayout::EasyUI,
            spread_gap: None,
            drag_limit: DRAG_MAX,
            drag_elastic: ELASTIC,
            dismiss_distance: DISMISS_OFFSET,
            drag_distance: 0.,
            drag_throw: false,
            icon_gap: 10.,
            description_line_height: Some(1.375),
            description_lines: None,
            title_ellipsis: false,
            focus_as_border: false,
            actions_gap: 8.,
            toggle_from: 0,
        }
    }
}

/// The words of a [`NotificationStack`], as [`NotificationStack::labels`] changes them. They start as EasyUI's.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct NotificationStackLabels {
    /// The title of the list, before the count.
    pub heading: SharedString,
    /// What comes before the count, and after it.
    pub count_brackets: (SharedString, SharedString),
    /// The button that adds a sample notification, if [`NotificationStack::simulate`] shows it.
    pub simulate: SharedString,
    /// The button that spreads the cards.
    pub expand: SharedString,
    /// The button that stacks them again.
    pub stack: SharedString,
    /// The button that dismisses every notification, if [`NotificationStack::on_dismiss_all`] shows it.
    pub read_all: SharedString,
    /// What the box of an empty list says.
    pub empty: SharedString,
}

impl NotificationStackLabels {
    fn of() -> Self {
        Self {
            heading: "Notifications".into(),
            count_brackets: (" (".into(), ")".into()),
            simulate: "+ Simulate".into(),
            expand: "Expand".into(),
            stack: "Stack".into(),
            read_all: "Mark all read".into(),
            empty: "No pending notifications".into(),
        }
    }
}

/// The names a window test finds the parts of a [`NotificationStack`] by (GPUI's `debug_selector`), as
/// [`NotificationStack::selectors`] sets them. None has a name by default.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct NotificationStackSelectors {
    /// The stack itself.
    pub root: Option<SharedString>,
    /// The "Mark all read" button.
    pub read_all: Option<SharedString>,
    /// The "Expand" or "Stack" button.
    pub toggle: Option<SharedString>,
    /// The empty list's box.
    pub empty: Option<SharedString>,
    /// A card: its name is this, then its id.
    pub card: Option<SharedString>,
    /// The × of a card: its name is this, then its id.
    pub dismiss: Option<SharedString>,
}

/// The places Tab stops at in a [`NotificationStack`], in the order Tab goes through them, for a page that moves the
/// focus into the stack from outside (Shift+Tab from the first tile under it goes to the last stop). Make one, give it
/// to [`NotificationStack::stops`], and keep it with the page: the stack fills it at each frame.
#[derive(Clone, Default)]
pub struct NotificationFocus {
    stops: Rc<std::cell::RefCell<Vec<FocusHandle>>>,
}

impl NotificationFocus {
    /// A set with no stops, until a stack that has it is drawn.
    pub fn new() -> Self {
        Self::default()
    }

    /// Moves the focus to the first stop, as a key does (a ring shows on it): the "Mark all read", "+ Simulate" or
    /// "Expand" button, or the first card. Tells whether there was a stop to move it to; with none (no stack drawn, or
    /// one with no buttons and no cards showing) it does nothing.
    pub fn focus_first(&self, window: &mut Window, cx: &mut App) -> bool {
        self.focus_at(window, cx, |stops| stops.first())
    }

    /// Moves the focus to the last stop, as a key does: the × of the last card showing, or the last button when there
    /// is no card. Tells whether there was a stop to move it to.
    pub fn focus_last(&self, window: &mut Window, cx: &mut App) -> bool {
        self.focus_at(window, cx, |stops| stops.last())
    }

    /// How many stops there are now.
    pub fn len(&self) -> usize {
        self.stops.borrow().len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.stops.borrow().is_empty()
    }

    fn focus_at(
        &self,
        window: &mut Window,
        cx: &mut App,
        pick: impl FnOnce(&[FocusHandle]) -> Option<&FocusHandle>,
    ) -> bool {
        let handle = pick(&self.stops.borrow()).cloned();
        match handle {
            Some(handle) => {
                crate::focus::focus_from_key(&handle, window, cx);
                true
            }
            None => false,
        }
    }
}

type Edit<T> = Box<dyn Fn(&mut T)>;
type IdHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App) + 'static>;
type Handler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;
type KindIcon = Rc<dyn Fn(NotificationKind, Pixels, Hsla) -> AnyElement + 'static>;

/// `element` named `prefix` and `id`, if there is a `prefix`.
fn named<T: InteractiveElement>(element: T, prefix: &Option<SharedString>, id: &str) -> T {
    match prefix {
        Some(prefix) => {
            let name = format!("{prefix}{id}");
            element.debug_selector(move || name.clone())
        }
        None => element,
    }
}

/// A stack of notification cards. See the [module](self).
///
/// ```no_run
/// use egpui::NotificationStack;
/// # fn view() -> impl gpui::IntoElement {
/// NotificationStack::new("notifications").max_visible(3)
/// # }
/// ```
#[derive(IntoElement)]
pub struct NotificationStack {
    id: ElementId,
    initial_notifications: Vec<NotificationItem>,
    controlled: bool,
    max_visible: usize,
    simulate: bool,
    on_dismiss: Option<IdHandler>,
    on_select: Option<IdHandler>,
    on_dismiss_all: Option<Handler>,
    stops: Option<NotificationFocus>,
    kind_icon: Option<KindIcon>,
    colors: Option<Edit<NotificationStackColors>>,
    metrics: Option<Edit<NotificationStackMetrics>>,
    labels: Option<Edit<NotificationStackLabels>>,
    selectors: Option<Edit<NotificationStackSelectors>>,
    style: StyleRefinement,
}

impl NotificationStack {
    /// A stack of EasyUI's sample notifications. `id` tells it apart from the other elements of its parent.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            initial_notifications: sample_notifications(),
            controlled: false,
            max_visible: 3,
            simulate: true,
            on_dismiss: None,
            on_select: None,
            on_dismiss_all: None,
            stops: None,
            kind_icon: None,
            colors: None,
            metrics: None,
            labels: None,
            selectors: None,
            style: StyleRefinement::default(),
        }
    }

    /// The notifications, which the page keeps: the stack shows these at each frame, and a card dismissed is not
    /// taken out of them but told to [`NotificationStack::on_dismiss`], which takes it out of what it passes next.
    /// A card that is no longer listed leaves. In place of [`NotificationStack::initial_notifications`].
    pub fn notifications(mut self, notifications: Vec<NotificationItem>) -> Self {
        self.initial_notifications = notifications;
        self.controlled = true;
        self
    }

    /// Whether the heading has "+ Simulate", which adds a sample notification (it has by default).
    pub fn simulate(mut self, simulate: bool) -> Self {
        self.simulate = simulate;
        self
    }

    /// Runs, with the id, when a card is dismissed: by its ×, or by dragging it far enough to the right.
    pub fn on_dismiss(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(handler));
        self
    }

    /// Runs, with the id, when a card is clicked (not dragged) or reached with Tab and pressed with Enter or Space. A
    /// card with it is a tab stop, before its ×.
    pub fn on_select(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    /// Adds a "Mark all read" button to the heading, while there are notifications, that runs `handler`. In a
    /// [controlled](NotificationStack::notifications) stack the handler dismisses them.
    pub fn on_dismiss_all(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss_all = Some(Rc::new(handler));
        self
    }

    /// Fills `stops` with the places Tab stops at in this stack, at each frame, so that the page can move the focus to the
    /// first or the last of them.
    pub fn stops(mut self, stops: &NotificationFocus) -> Self {
        self.stops = Some(stops.clone());
        self
    }

    /// The icon at the left of a card, in place of the sheets': `icon(kind, size, color)` draws the one of `kind` (a
    /// notification with no kind has [`NotificationKind::Info`]'s), `size` wide and high, in the color of
    /// [`NotificationStackColors::success_icon`], `info_icon` or `warning_icon`. A card's icon is not shrunk when it is
    /// pressed, so there is no scale to give. For an icon of another version of the sheets, whose lines are not
    /// `egpui`'s.
    pub fn kind_icon(mut self, icon: impl Fn(NotificationKind, Pixels, Hsla) -> AnyElement + 'static) -> Self {
        self.kind_icon = Some(Rc::new(icon));
        self
    }

    /// Changes the theme's colors of the stack.
    pub fn colors(mut self, edit: impl Fn(&mut NotificationStackColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// Changes the sizes and ways of the stack.
    pub fn metrics(mut self, edit: impl Fn(&mut NotificationStackMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }

    /// Changes the words of the stack.
    pub fn labels(mut self, edit: impl Fn(&mut NotificationStackLabels) + 'static) -> Self {
        self.labels = Some(Box::new(edit));
        self
    }

    /// Names the stack's parts for a window test to find them by.
    pub fn selectors(mut self, edit: impl Fn(&mut NotificationStackSelectors) + 'static) -> Self {
        self.selectors = Some(Box::new(edit));
        self
    }

    /// The notifications the stack starts with (read the first frame it is drawn).
    pub fn initial_notifications(mut self, notifications: Vec<NotificationItem>) -> Self {
        self.initial_notifications = notifications;
        self
    }

    /// How many cards show while stacked (3).
    pub fn max_visible(mut self, max_visible: usize) -> Self {
        self.max_visible = max_visible;
        self
    }
}

impl Styled for NotificationStack {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

// `motionTransitions.springResponsive`
const SPRING: Spring = Spring::RESPONSIVE;
// framer-motion's `dragElastic` default, past `dragConstraints={{ left: 0, right: 100 }}`.
const ELASTIC: f32 = 0.5;
const DRAG_MAX: f32 = 100.;
// Dragged right past this, a card is dismissed.
const DISMISS_OFFSET: f32 = 60.;
// The bounce back inside the constraints (`bounceStiffness`/`bounceDamping` with `dragElastic`).
const BOUNCE: Spring = Spring::new(200., 40., 1.);
// The height of a card before it is measured.
const CARD_HEIGHT: f32 = 63.;
// How much lower each card behind lies while stacked.
const STACK_OFFSET: f32 = 12.;
// How far the pointer goes between a press and its release for the click to be a drag's end and not a click.
const CLICK_SLOP: f32 = 3.;
// framer-motion measures the speed a drag is let go at over the pointer's last 100ms (`getVelocity(history, 0.1)`).
const VELOCITY_SPAN: std::time::Duration = std::time::Duration::from_millis(100);

/// A card drawn last frame, or leaving.
#[derive(Clone)]
struct Drawn {
    item: NotificationItem,
    /// Where the card was going, from the top of the list.
    y: f32,
    order: usize,
}

struct StackState {
    items: Vec<NotificationItem>,
    expanded: bool,
    /// The cards drawn the frame before, by id.
    drawn: Vec<Drawn>,
    /// The cards no longer listed or shown, leaving.
    leaving: Vec<Drawn>,
    x: HashMap<SharedString, SpringValue>,
    heights: HashMap<SharedString, f32>,
    width: f32,
    drag: Option<Drag>,
}

/// A press on a card, followed while the button is held.
struct Drag {
    id: SharedString,
    start: Point<Pixels>,
    from: f32,
    offset: f32,
    /// The pointer went far enough from the press for it to be a drag, which it stays until let go.
    started: bool,
    /// Where across the pointer was, and when: pressed, then at each move of the drag.
    trail: Vec<(Instant, f32)>,
}

impl Drag {
    /// How fast the pointer went across when it last moved, a second, as framer-motion measures it: from the last
    /// place back to the first more than 100ms before it, or to the press. A press held long before it moved is
    /// passed over for the first move.
    fn velocity(&self) -> f32 {
        let Some(&(last_at, last_x)) = self.trail.last() else {
            return 0.;
        };
        let mut back = self
            .trail
            .iter()
            .rposition(|&(at, _)| last_at.duration_since(at) > VELOCITY_SPAN)
            .unwrap_or(0);
        if back == 0 && self.trail.len() > 2 && last_at.duration_since(self.trail[0].0) > 2 * VELOCITY_SPAN {
            back = 1;
        }
        let (at, x) = self.trail[back];
        let secs = last_at.duration_since(at).as_secs_f32();
        if secs == 0. { 0. } else { (last_x - x) / secs }
    }
}

/// The card's `x` for a drag that would put it at `x`: free from 0 to `limit`, `elastic` as far past them.
fn elastic(x: f32, limit: f32, elastic: f32) -> f32 {
    if x < 0. {
        x * elastic
    } else if x > limit {
        limit + (x - limit) * elastic
    } else {
        x
    }
}

/// Where each card goes: `y` and `scale` of the card at `index` of `heights`' cards. Spread, `spread_gap` is the
/// space between the cards (`None`: EasyUI's 74px more for each card before it).
fn target(index: usize, heights: &[f32], expanded: bool, spread_gap: Option<f32>) -> (f32, f32) {
    if expanded {
        // Expanded, the cards are in the list's flow and moved down 74px more for each before them.
        let flow: f32 = heights[..index].iter().sum();
        (flow + index as f32 * spread_gap.unwrap_or(74.), 1.)
    } else {
        (index as f32 * STACK_OFFSET, 1. - index as f32 * 0.04)
    }
}

fn hex(color: u32) -> Hsla {
    rgb(color).into()
}

/// The icon of a card: the one `custom` draws, or the sheets'.
fn kind_icon(
    kind: Option<NotificationKind>,
    colors: &NotificationStackColors,
    custom: Option<&KindIcon>,
) -> AnyElement {
    let kind = kind.unwrap_or(NotificationKind::Info);
    let (name, color) = match kind {
        NotificationKind::Success => (IconName::CircleCheck, colors.success_icon),
        NotificationKind::Warning => (IconName::CircleAlert, colors.warning_icon),
        _ => (IconName::Info, colors.info_icon),
    };
    match custom {
        Some(icon) => icon(kind, px(16.), color),
        None => Icon::new(name).color(color).into_any_element(),
    }
}

/// A notification "+ Simulate" adds.
fn simulated() -> NotificationItem {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|time| time.as_nanos())
        .unwrap_or_default();
    let (kind, title) = match nanos / 1000 % 3 {
        0 => (NotificationKind::Success, "Cache Invalidation Done"),
        1 => (NotificationKind::Info, "New Webhook Triggered"),
        _ => (NotificationKind::Warning, "High Memory Usage"),
    };
    NotificationItem::new(
        SharedString::from(nanos.to_string()),
        title,
        "Triggered by automated pipeline workflow #841.",
    )
    .kind(kind)
    .time("Just now")
}

/// What the stack looks like and does, as the page gave it.
struct Look {
    colors: NotificationStackColors,
    metrics: NotificationStackMetrics,
    labels: NotificationStackLabels,
    selectors: NotificationStackSelectors,
    controlled: bool,
    on_dismiss: Option<IdHandler>,
}

/// Dismisses the card `id`: out of the stack's own list unless the page keeps it, and told to the page.
fn dismiss(state: &Entity<StackState>, look: &Look, id: &SharedString, window: &mut Window, cx: &mut App) {
    if !look.controlled {
        state.update(cx, |state, cx| {
            state.items.retain(|item| &item.id != id);
            cx.notify();
        });
    }
    if let Some(on_dismiss) = &look.on_dismiss {
        on_dismiss(id, window, cx);
    }
}

impl RenderOnce for NotificationStack {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let theme = cx.theme().clone();
        let mut colors = NotificationStackColors::of(&theme);
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        let mut metrics = NotificationStackMetrics::of();
        if let Some(edit) = &self.metrics {
            edit(&mut metrics);
        }
        let mut labels = NotificationStackLabels::of();
        if let Some(edit) = &self.labels {
            edit(&mut labels);
        }
        let mut selectors = NotificationStackSelectors::default();
        if let Some(edit) = &self.selectors {
            edit(&mut selectors);
        }
        let look = Rc::new(Look {
            colors,
            metrics,
            labels,
            selectors,
            controlled: self.controlled,
            on_dismiss: self.on_dismiss.clone(),
        });
        let (colors, metrics, labels, selectors) = (&look.colors, &look.metrics, &look.labels, &look.selectors);
        let on_select = self.on_select.clone();
        let on_dismiss_all = self.on_dismiss_all.clone();
        let kind_custom = self.kind_icon.clone();
        let initial = self.initial_notifications;
        let state = window.use_keyed_state(child_id(&id, "state"), cx, |_, _| StackState {
            items: initial.clone(),
            expanded: false,
            drawn: Vec::new(),
            leaving: Vec::new(),
            x: HashMap::new(),
            heights: HashMap::new(),
            width: 384.,
            drag: None,
        });
        if look.controlled {
            state.update(cx, |state, _| {
                if state.items != initial {
                    state.items = initial;
                }
            });
        }

        // The cards shown now; those drawn before but not shown now start leaving.
        let (shown, expanded, count, width) = state.update(cx, |state, _| {
            let shown_count = if state.expanded {
                state.items.len()
            } else {
                state.items.len().min(self.max_visible)
            };
            let shown: Vec<NotificationItem> = state.items[..shown_count].to_vec();
            let gone: Vec<Drawn> = state
                .drawn
                .iter()
                .filter(|drawn| !shown.iter().any(|item| item.id == drawn.item.id))
                .filter(|drawn| !state.leaving.iter().any(|leaving| leaving.item.id == drawn.item.id))
                .cloned()
                .collect();
            for drawn in &gone {
                state
                    .x
                    .entry(drawn.item.id.clone())
                    .or_insert_with(|| SpringValue::new(0.))
                    .spring_to(80., SPRING);
            }
            state.leaving.extend(gone);
            state
                .leaving
                .retain(|leaving| !shown.iter().any(|item| item.id == leaving.item.id));
            (shown, state.expanded, state.items.len(), state.width)
        });

        let heights: Vec<f32> = {
            let state = state.read(cx);
            shown
                .iter()
                .map(|item| state.heights.get(&item.id).copied().unwrap_or(CARD_HEIGHT))
                .collect()
        };

        // Each card, with where it is now: (item, y, scale, opacity, order, leaving).
        let mut cards = Vec::new();
        let mut drawn = Vec::new();
        for (index, item) in shown.iter().enumerate() {
            let key =
                |name: &'static str| ElementId::NamedChild(Arc::new(child_id(&id, "card")), item.id.clone()).pipe(name);
            let (target_y, target_scale) = target(index, &heights, expanded, metrics.spread_gap);
            // Where the card's own layout puts it (the top of the list while stacked): a card is moved there with
            // `layout`, by the same spring as its `y`, so the two move as one, from where it was to where it goes.
            let flow: f32 = if expanded { heights[..index].iter().sum() } else { 0. };
            let opacity = motion::presence(window, cx, key("presence"), true, SPRING).unwrap_or(0.);
            let y = motion::animate_from(window, cx, key("y"), flow - 20., target_y, SPRING);
            let scale = motion::animate_from(window, cx, key("scale"), 0.95, target_scale, SPRING);
            let order = count - index;
            drawn.push(Drawn {
                item: item.clone(),
                y: target_y,
                order,
            });
            cards.push((item.clone(), y, scale, opacity, order, false));
        }
        let leaving: Vec<Drawn> = state.read(cx).leaving.clone();
        let mut left = Vec::new();
        for leaving_card in leaving {
            let item = &leaving_card.item;
            let key =
                |name: &'static str| ElementId::NamedChild(Arc::new(child_id(&id, "card")), item.id.clone()).pipe(name);
            let Some(opacity) = motion::presence(window, cx, key("presence"), false, SPRING) else {
                left.push(item.id.clone());
                continue;
            };
            // The motions of `y` keep going; `scale` and `x` move to where it leaves to.
            let y = motion::animate(window, cx, key("y"), leaving_card.y, SPRING);
            let scale = motion::animate(window, cx, key("scale"), 0.9, SPRING);
            cards.push((item.clone(), y, scale, opacity, leaving_card.order, true));
        }

        let mut moving = false;
        let pressed = state.read(cx).drag.is_some();
        let dragging = state
            .read(cx)
            .drag
            .as_ref()
            .filter(|drag| drag.started)
            .map(|drag| drag.id.clone());
        let card_x: HashMap<SharedString, f32> = state.update(cx, |state, _| {
            state.leaving.retain(|leaving| !left.contains(&leaving.item.id));
            for id in &left {
                state.x.remove(id);
                state.heights.remove(id);
            }
            state.drawn = drawn;
            cards
                .iter()
                .map(|(item, ..)| {
                    let x = match &state.drag {
                        Some(drag) if drag.id == item.id && drag.started => {
                            elastic(drag.from + drag.offset, metrics.drag_limit, metrics.drag_elastic)
                        }
                        _ => {
                            let (x, still) = state.x.get(&item.id).map(SpringValue::value).unwrap_or((0., false));
                            moving |= still;
                            x
                        }
                    };
                    (item.id.clone(), x)
                })
                .collect()
        });
        if moving {
            window.request_animation_frame();
        }

        // The first card is drawn over the second, and so on; a leaving card stays at its place among them.
        cards.sort_by_key(|card| card.4);
        let flow_height: f32 = heights.iter().sum();
        let first_height = heights.first().copied().unwrap_or(CARD_HEIGHT);

        let natural_heights = state.read(cx).heights.clone();
        let card_elements: Vec<_> = cards
            .into_iter()
            .map(|(item, y, scale, opacity, order, leaving)| {
                let natural = natural_heights.get(&item.id).copied().unwrap_or(CARD_HEIGHT);
                let x = card_x.get(&item.id).copied().unwrap_or(0.);
                let inset_x = (1. - scale) * width / 2.;
                // A card behind the first is, in the first card's layout, as tall as the first and cut there.
                let first_card = metrics.stack_layout == StackLayout::FirstCard;
                let behind = !leaving && !expanded && count - order > 0;
                let (inset_y, card_height) = if first_card {
                    (0., if behind { first_height } else { natural })
                } else {
                    ((1. - scale) * natural / 2., natural * scale)
                };
                let grabbed = dragging.as_ref() == Some(&item.id);
                let item_id = item.id.clone();
                let card_key = ElementId::NamedChild(Arc::new(child_id(&id, "card")), item.id.clone());

                let measure = {
                    let item_id = item.id.clone();
                    // Drawn with the height it had before: draw again with this one.
                    layout::write_bounds(&state, move |state, bounds| {
                        let height = f32::from(bounds.size.height) + 2.;
                        state.heights.insert(item_id, height) != Some(height)
                    })
                };

                let dismiss_group = SharedString::from(format!("notification-stack-dismiss-{}", item.id));
                let dismiss_focus = keyed_focus(window, cx, card_key.clone().pipe("dismiss-focus"), true);
                let dismiss_visible = !leaving && is_focus_visible(&dismiss_focus, window, cx);
                let select_focus = keyed_focus(window, cx, card_key.clone().pipe("select-focus"), true);
                let select_visible = !leaving && on_select.is_some() && is_focus_visible(&select_focus, window, cx);
                let ring = |visible: bool, radius: Pixels| -> Vec<gpui::Div> {
                    if metrics.focus_as_border {
                        Vec::new()
                    } else {
                        focus_rings(visible, radius, 0., &[Ring::page(&theme).color(colors.focus_ring)])
                    }
                };
                let dismiss_button = {
                    let state = state.clone();
                    let look = look.clone();
                    let item_id = item.id.clone();
                    let button = div()
                        .id("dismiss")
                        .group(dismiss_group.clone())
                        .flex_none()
                        .map(|button| {
                            if metrics.focus_as_border {
                                button
                                    .p(px(1.))
                                    .rounded(px(4.))
                                    .border_1()
                                    .border_color(if dismiss_visible {
                                        colors.focus_ring
                                    } else {
                                        gpui::transparent_black()
                                    })
                            } else {
                                button.p_0p5().rounded(theme.rounded())
                            }
                        })
                        .cursor_pointer()
                        .on_click(move |_, window, cx| {
                            dismiss(&state, &look, &item_id, window, cx);
                            // The card under it is not clicked.
                            cx.stop_propagation();
                        })
                        .child(
                            Icon::new(IconName::X)
                                .size(px(14.))
                                .color(colors.dismiss)
                                .group_hover_color(dismiss_group, colors.dismiss_hover),
                        )
                        .children(ring(dismiss_visible, theme.rounded()));
                    named(button, &selectors.dismiss, &item.id)
                };

                let title = div()
                    .min_w_0()
                    .tw_text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.title)
                    .when(metrics.title_ellipsis, |title| title.flex_1().truncate())
                    .child(item.title.clone());
                let time = item.time.clone().map(|time| {
                    div()
                        .when(metrics.title_ellipsis, |time| time.flex_none())
                        .when(!metrics.title_ellipsis, |time| time.min_w_0())
                        .text_size(px(10.))
                        .text_color(colors.time)
                        .child(time)
                });
                let description = div()
                    .mt_0p5()
                    .text_size(px(11.))
                    .when_some(metrics.description_line_height, |text, height| {
                        text.line_height(relative(height))
                    })
                    .text_color(colors.description)
                    .when_some(metrics.description_lines, |text, lines| text.line_clamp(lines))
                    .child(item.description.clone());

                let content = div()
                    .absolute()
                    .left(px(-inset_x))
                    .top(px(-inset_y))
                    .w(px(width - 2.))
                    .p(px(14.))
                    .child(measure)
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .justify_between()
                            .gap_2()
                            // GPUI's text is as wide as its unwrapped line at the smallest: with `min_w_0` the
                            // boxes shrink and the text wraps, as in a browser.
                            .child(
                                div()
                                    .min_w_0()
                                    .when(metrics.title_ellipsis, |group| group.flex_1())
                                    .flex()
                                    .items_start()
                                    .gap(px(metrics.icon_gap))
                                    .child(div().mt_0p5().flex_none().child(kind_icon(
                                        item.kind,
                                        colors,
                                        kind_custom.as_ref(),
                                    )))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .when(metrics.title_ellipsis, |text| text.flex_1())
                                            .child(div().flex().items_center().gap_2().child(title).children(time))
                                            .child(description),
                                    ),
                            )
                            .child(dismiss_button),
                    );

                let start_drag = {
                    let state = state.clone();
                    let throw = metrics.drag_throw;
                    let started = metrics.drag_distance <= 0.;
                    move |event: &gpui::MouseDownEvent, _: &mut Window, cx: &mut App| {
                        state.update(cx, |state, cx| {
                            let from = state.x.get(&item_id).map(|x| x.value().0).unwrap_or(0.);
                            if throw {
                                // A card pressed stops where it is.
                                state
                                    .x
                                    .entry(item_id.clone())
                                    .or_insert_with(|| SpringValue::new(0.))
                                    .set(from);
                            }
                            state.drag = Some(Drag {
                                id: item_id.clone(),
                                start: event.position,
                                from,
                                offset: 0.,
                                started,
                                trail: vec![(Instant::now(), f32::from(event.position.x))],
                            });
                            cx.notify();
                        })
                    }
                };

                let card = div()
                    .id(card_key)
                    .absolute()
                    .top(px(y + inset_y))
                    .left(px(inset_x + x))
                    .w(px(width * scale))
                    .h(px(card_height))
                    .opacity(opacity.clamp(0., 1.))
                    .overflow_hidden()
                    .rounded(theme.rounded_xl())
                    .border_1()
                    .border_color(if select_visible {
                        colors.focus_ring
                    } else {
                        colors.card_border
                    })
                    .hover(|style| style.border_color(colors.card_border_hover))
                    .bg(colors.card_background)
                    .tw_shadow_md()
                    .cursor(if grabbed {
                        CursorStyle::ClosedHand
                    } else {
                        CursorStyle::OpenHand
                    })
                    // Where cards overlap, the one drawn over the others takes the pointer, as the topmost element does in a
                    // browser: the hover (the border), the press and the click are its alone.
                    .when(!leaving, |card| card.occlude())
                    .when(!leaving, |card| card.on_mouse_down(MouseButton::Left, start_drag))
                    .when(!leaving, |card| match &on_select {
                        Some(on_select) => {
                            let on_select = on_select.clone();
                            let id = item.id.clone();
                            card.on_click(move |event, window, cx| {
                                // The click that ends a drag opens nothing.
                                if let ClickEvent::Mouse(click) = event {
                                    let (dx, dy) = (
                                        f32::from(click.up.position.x - click.down.position.x),
                                        f32::from(click.up.position.y - click.down.position.y),
                                    );
                                    if dx.hypot(dy) >= CLICK_SLOP {
                                        return;
                                    }
                                }
                                on_select(&id, window, cx)
                            })
                        }
                        None => card,
                    })
                    .child(content);
                named(card, &selectors.card, &item.id)
            })
            .collect();

        let drag_tracker = pressed.then(|| {
            let moved = state.clone();
            let released = state.clone();
            let distance = metrics.drag_distance;
            pointer::follow(
                move |event, _, cx| {
                    moved.update(cx, |state, cx| {
                        if let Some(drag) = &mut state.drag {
                            drag.offset = f32::from(event.position.x - drag.start.x);
                            let (dx, dy) = (drag.offset, f32::from(event.position.y - drag.start.y));
                            drag.started |= dx.hypot(dy) >= distance;
                            if drag.started {
                                drag.trail.push((Instant::now(), f32::from(event.position.x)));
                            }
                            cx.notify();
                        }
                    })
                },
                {
                    let look = look.clone();
                    move |event, window, cx| {
                        let metrics = &look.metrics;
                        let mut dismissed = None;
                        released.update(cx, |state, cx| {
                            let Some(drag) = state.drag.take() else { return };
                            let offset = if drag.started {
                                f32::from(event.position.x - drag.start.x)
                            } else {
                                0.
                            };
                            let x = elastic(drag.from + offset, metrics.drag_limit, metrics.drag_elastic);
                            let dismissing = drag.started && offset > metrics.dismiss_distance;
                            let velocity = if drag.started { drag.velocity() } else { 0. };
                            let value = state.x.entry(drag.id.clone()).or_insert_with(|| SpringValue::new(0.));
                            value.set(x);
                            if metrics.drag_throw {
                                value.throw(velocity, 0., metrics.drag_limit);
                            } else if dismissing && !look.controlled {
                                // It leaves.
                            } else if x > metrics.drag_limit {
                                value.spring_to(metrics.drag_limit, BOUNCE);
                            } else if x < 0. {
                                value.spring_to(0., BOUNCE);
                            }
                            if dismissing {
                                dismissed = Some(drag.id.clone());
                            }
                            cx.notify();
                        });
                        if let Some(id) = dismissed {
                            dismiss(&released, &look, &id, window, cx);
                        }
                    }
                },
            )
        });

        let measure_width = layout::write_bounds(&state, |state, bounds| {
            layout::set(&mut state.width, f32::from(bounds.size.width))
        });

        let empty = (count == 0).then(|| {
            let opacity = motion::animate_from(window, cx, child_id(&id, "empty"), 0., 1., Tween::FRAMER_DEFAULT);
            let empty = div()
                .opacity(opacity)
                .p_6()
                .rounded(theme.rounded_xl())
                .border_1()
                .border_color(colors.card_border)
                .bg(colors.card_background)
                .flex()
                .justify_center()
                .tw_text_xs()
                .text_color(colors.empty)
                .child(labels.empty.clone());
            named(empty, &selectors.empty, "")
        });

        // The dismiss buttons take Tab in the cards' order, the first card's first, as in EasyUI's DOM (a card with
        // `on_select` before its ×). The cards are drawn the other way round (the first over the second), so each
        // stop's focus is held by an empty element drawn here, before them, which clicks for Enter and Space.
        let mut card_stops = Vec::new();
        let mut stops = Vec::new();
        for item in &shown {
            let card_key = ElementId::NamedChild(Arc::new(child_id(&id, "card")), item.id.clone());
            if let Some(on_select) = &on_select {
                let focus = keyed_focus(window, cx, card_key.clone().pipe("select-focus"), true);
                let on_select = on_select.clone();
                let item_id = item.id.clone();
                stops.push(
                    div()
                        .id(card_key.clone().pipe("select-stop"))
                        .absolute()
                        .size_0()
                        .track_focus(&focus)
                        .on_click(move |_, window, cx| on_select(&item_id, window, cx)),
                );
                card_stops.push(focus);
            }
            let focus = keyed_focus(window, cx, card_key.clone().pipe("dismiss-focus"), true);
            let state = state.clone();
            let look = look.clone();
            let item_id = item.id.clone();
            stops.push(
                div()
                    .id(card_key.pipe("dismiss-stop"))
                    .absolute()
                    .size_0()
                    .track_focus(&focus)
                    .on_click(move |_, window, cx| dismiss(&state, &look, &item_id, window, cx)),
            );
            card_stops.push(focus);
        }

        let simulate_focus = keyed_focus(window, cx, child_id(&id, "simulate-focus"), true);
        let expand_focus = keyed_focus(window, cx, child_id(&id, "expand-focus"), true);
        let read_all_focus = keyed_focus(window, cx, child_id(&id, "read-all-focus"), true);
        if let Some(registry) = &self.stops {
            // The buttons of the heading, then the cards, as the tab order goes through them.
            let mut all = Vec::new();
            if self.simulate {
                all.push(simulate_focus.clone());
            }
            if on_dismiss_all.is_some() && count > 0 {
                all.push(read_all_focus.clone());
            }
            if count >= metrics.toggle_from {
                all.push(expand_focus.clone());
            }
            all.extend(card_stops);
            *registry.stops.borrow_mut() = all;
        }
        let header = header(
            &id,
            &state,
            count,
            expanded,
            &theme,
            &look,
            self.simulate,
            on_dismiss_all,
            [
                (simulate_focus.clone(), is_focus_visible(&simulate_focus, window, cx)),
                (expand_focus.clone(), is_focus_visible(&expand_focus, window, cx)),
                (read_all_focus.clone(), is_focus_visible(&read_all_focus, window, cx)),
            ],
        );
        let list_height = if expanded {
            let gaps = shown.len().saturating_sub(1) as f32;
            match metrics.spread_gap {
                Some(gap) => flow_height + gap * gaps,
                None => flow_height,
            }
            .max(metrics.list_min_height)
        } else {
            match metrics.stack_layout {
                StackLayout::EasyUI => metrics.list_min_height,
                StackLayout::FirstCard => first_height + shown.len().saturating_sub(1) as f32 * STACK_OFFSET,
            }
        };

        let mut root = div()
            .flex()
            .flex_col()
            .gap_3()
            .when_some(metrics.max_width, |root, max| root.max_w(px(max)))
            .w_full()
            .child(header)
            .child(
                div()
                    .relative()
                    .min_h(px(metrics.list_min_height))
                    .when(count > 0, |list| list.h(px(list_height)))
                    .child(measure_width)
                    .children(empty)
                    .children(stops)
                    .children(card_elements)
                    .children(drag_tracker),
            );
        root.style().refine(&self.style);
        match &selectors.root {
            Some(name) => {
                let name = name.to_string();
                root.debug_selector(move || name.clone())
            }
            None => root,
        }
    }
}

/// The row over the cards: their count, "+ Simulate", "Mark all read" and "Expand" or "Stack".
#[allow(clippy::too_many_arguments)]
fn header(
    id: &ElementId,
    state: &Entity<StackState>,
    count: usize,
    expanded: bool,
    theme: &Theme,
    look: &Rc<Look>,
    simulate_shown: bool,
    on_dismiss_all: Option<Handler>,
    [
        (simulate_focus, simulate_visible),
        (expand_focus, expand_visible),
        (read_all_focus, read_all_visible),
    ]: [(FocusHandle, bool); 3],
) -> impl IntoElement {
    let (colors, metrics, labels, selectors) = (&look.colors, &look.metrics, &look.labels, &look.selectors);
    // A button of the heading: 11px text; with `focus_as_border`, a box with a 1px border that takes the ring's color.
    let button = |name: &'static str, focus: &FocusHandle, visible: bool| {
        let button = div()
            .id(child_id(id, name))
            .track_focus(focus)
            .text_size(px(11.))
            .cursor_pointer();
        if metrics.focus_as_border {
            button.px_1().rounded(px(4.)).border_1().border_color(if visible {
                colors.focus_ring
            } else {
                gpui::transparent_black()
            })
        } else {
            button
        }
    };
    let ring = |visible: bool| -> Vec<gpui::Div> {
        if metrics.focus_as_border {
            Vec::new()
        } else {
            focus_rings(visible, px(0.), 0., &[Ring::page(theme).color(colors.focus_ring)])
        }
    };
    let simulate = simulate_shown.then(|| {
        let state = state.clone();
        button("simulate", &simulate_focus, simulate_visible)
            .font_weight(FontWeight::MEDIUM)
            .text_color(colors.simulate)
            .hover(|style| style.text_color(colors.simulate_hover))
            .on_click(move |_, _, cx| {
                state.update(cx, |state, cx| {
                    state.items.insert(0, simulated());
                    cx.notify();
                })
            })
            .child(labels.simulate.clone())
            .children(ring(simulate_visible))
    });
    let read_all = on_dismiss_all.filter(|_| count > 0).map(|on_dismiss_all| {
        let read_all = button("read-all", &read_all_focus, read_all_visible)
            .text_color(colors.action)
            .hover(|style| style.text_color(colors.action_hover))
            .on_click(move |_, window, cx| on_dismiss_all(window, cx))
            .child(labels.read_all.clone())
            .children(ring(read_all_visible));
        named(read_all, &selectors.read_all, "")
    });
    let toggle = (count >= metrics.toggle_from).then(|| {
        let state = state.clone();
        let toggle = button("expand", &expand_focus, expand_visible)
            .text_color(colors.action)
            .hover(|style| style.text_color(colors.action_hover))
            .on_click(move |_, _, cx| {
                state.update(cx, |state, cx| {
                    state.expanded = !state.expanded;
                    cx.notify();
                })
            })
            .child(if expanded {
                labels.stack.clone()
            } else {
                labels.expand.clone()
            })
            .children(ring(expand_visible));
        named(toggle, &selectors.toggle, "")
    });
    div()
        .flex()
        .items_center()
        .justify_between()
        .px_1()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .tw_text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.heading)
                .child(Icon::new(IconName::Bell).size(px(14.)).color(colors.heading_icon))
                .child(format!(
                    "{}{}{}{}",
                    labels.heading, labels.count_brackets.0, count, labels.count_brackets.1
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(metrics.actions_gap))
                .children(simulate)
                .children(read_all)
                .children(toggle),
        )
}

trait Pipe {
    fn pipe(self, name: &'static str) -> ElementId;
}

impl Pipe for ElementId {
    fn pipe(self, name: &'static str) -> ElementId {
        ElementId::NamedChild(Arc::new(self), name.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point};
    use std::cell::{Cell, RefCell};

    // Expanded cards are moved down 74px more for each card before them, on top of their place in the list.
    #[test]
    fn cards_stack_and_expand_where_easyui_puts_them() {
        let heights = [63., 63., 80.];
        assert_eq!(target(2, &heights, false, None), (24., 1. - 2. * 0.04));
        assert_eq!(target(0, &heights, true, None), (0., 1.));
        assert_eq!(target(2, &heights, true, None), (63. + 63. + 148., 1.));
    }

    #[test]
    fn a_drag_follows_freely_inside_its_constraints_and_half_as_far_past_them() {
        assert_eq!(elastic(50., 100., 0.5), 50.);
        assert_eq!(elastic(-20., 100., 0.5), -10.);
        assert_eq!(elastic(140., 100., 0.5), 120.);
    }

    #[test]
    fn spread_cards_lie_a_gap_apart_when_the_gap_is_given() {
        let heights = [63., 63., 80.];
        assert_eq!(target(0, &heights, true, Some(8.)), (0., 1.));
        assert_eq!(target(2, &heights, true, Some(8.)), (63. + 63. + 16., 1.));
    }

    #[test]
    fn what_the_gallery_page_shows_is_easyuis_own_look() {
        let metrics = NotificationStackMetrics::of();
        assert_eq!(metrics.drag_distance, 0.);
        assert!(!metrics.drag_throw);
        assert_eq!(metrics.drag_elastic, 0.5);
        assert_eq!(metrics.spread_gap, None);
        assert_eq!(metrics.stack_layout, StackLayout::EasyUI);
    }

    /// What a page's handlers were told.
    #[derive(Default)]
    struct Told {
        dismissed: RefCell<Vec<String>>,
        selected: RefCell<Vec<String>>,
        all: Cell<usize>,
    }

    /// A window with a stack of three notifications the page keeps (the first of three lines of text, the others of
    /// one), 384px wide at the top left. `edit` changes the stack.
    fn stack_window(
        cx: &mut TestAppContext,
        told: &Rc<Told>,
        edit: impl Fn(NotificationStack) -> NotificationStack + 'static,
    ) -> VisualTestContext {
        let told = told.clone();
        let (_, mut cx) = cx.add_window_view(move |_, _| crate::focus::Holder {
            draw: Rc::new(move || {
                let items = vec![
                    NotificationItem::new(
                        "a",
                        "First",
                        "Three lines of text, one after the other, and a third one.\nTwo.\nThree.",
                    ),
                    NotificationItem::new("b", "Second", "One.").kind(NotificationKind::Warning),
                    NotificationItem::new("c", "Third", "One.").kind(NotificationKind::Success),
                ];
                let (dismissed, selected, all) = (told.clone(), told.clone(), told.clone());
                let stack = NotificationStack::new("stack")
                    .notifications(items)
                    .simulate(false)
                    .on_dismiss(move |id, _, _| dismissed.dismissed.borrow_mut().push(id.to_string()))
                    .on_select(move |id, _, _| selected.selected.borrow_mut().push(id.to_string()))
                    .on_dismiss_all(move |_, _| all.all.set(all.all.get() + 1))
                    .selectors(|s| {
                        s.root = Some("stack".into());
                        s.read_all = Some("read-all".into());
                        s.toggle = Some("toggle".into());
                        s.card = Some("card-".into());
                        s.dismiss = Some("x-".into());
                    });
                div().w(px(384.)).child(edit(stack)).into_any_element()
            }),
            keys: Default::default(),
        });
        cx.run_until_parked_with_frame();
        for _ in 0..3 {
            cx.update(|window, _| window.refresh());
            cx.run_until_parked_with_frame();
        }
        cx
    }

    fn center(cx: &mut VisualTestContext, name: &'static str) -> gpui::Point<gpui::Pixels> {
        cx.debug_bounds(name)
            .unwrap_or_else(|| panic!("{name} is drawn"))
            .center()
    }

    // The page keeps its notifications: a card dismissed is told to the page, and stays until the page drops it.
    #[gpui::test]
    fn a_dismissed_card_is_told_to_the_page_that_keeps_the_notifications(cx: &mut TestAppContext) {
        let told = Rc::new(Told::default());
        let mut cx = stack_window(cx, &told, |stack| stack);
        let cx = &mut cx;
        let at = center(cx, "x-a");
        cx.simulate_click(at, Modifiers::none());
        assert_eq!(*told.dismissed.borrow(), ["a"]);
        // The × is not a click on the card under it.
        assert!(told.selected.borrow().is_empty());
        assert!(cx.debug_bounds("card-a").is_some());
        // "Mark all read" and the buttons the metrics hide.
        let at = center(cx, "read-all");
        cx.simulate_click(at, Modifiers::none());
        assert_eq!(told.all.get(), 1);
    }

    // A card clicked is opened, and one dragged is not.
    #[gpui::test]
    fn a_card_is_selected_by_a_click_and_not_by_the_end_of_a_drag(cx: &mut TestAppContext) {
        let told = Rc::new(Told::default());
        let mut cx = stack_window(cx, &told, |stack| stack.metrics(|m| m.drag_distance = 3.));
        let cx = &mut cx;
        // Below the × and the text of the first card, which is over the others.
        let card = cx.debug_bounds("card-a").expect("drawn");
        let from = point(card.left() + px(40.), card.bottom() - px(6.));
        cx.simulate_click(from, Modifiers::none());
        assert_eq!(*told.selected.borrow(), ["a"]);
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(from + point(px(10.), px(0.)), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(from + point(px(10.), px(0.)), MouseButton::Left, Modifiers::none());
        cx.run_until_parked_with_frame();
        assert_eq!(*told.selected.borrow(), ["a"]);
        assert!(told.dismissed.borrow().is_empty());
    }

    // The distance that makes a press a drag, and the one that reads the card.
    #[gpui::test]
    fn a_card_dragged_far_enough_to_the_right_is_dismissed_and_one_dragged_less_is_not(cx: &mut TestAppContext) {
        // A card let go stays where it was, so each drag is in a window of its own.
        for (by, dismissed) in [(50., 0), (80., 1)] {
            let told = Rc::new(Told::default());
            let mut cx = stack_window(cx, &told, |stack| stack.metrics(|m| m.drag_distance = 3.));
            let cx = &mut cx;
            let card = cx.debug_bounds("card-a").expect("drawn");
            let from = point(card.left() + px(40.), card.bottom() - px(6.));
            cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
            // The window is drawn between the events: the stack follows the pointer from the frame after the press.
            cx.update(|window, _| window.refresh());
            cx.run_until_parked_with_frame();
            cx.simulate_mouse_move(from + point(px(by), px(0.)), MouseButton::Left, Modifiers::none());
            cx.update(|window, _| window.refresh());
            cx.run_until_parked_with_frame();
            cx.simulate_mouse_up(from + point(px(by), px(0.)), MouseButton::Left, Modifiers::none());
            cx.run_until_parked_with_frame();
            assert_eq!(told.dismissed.borrow().len(), dismissed, "dragged {by}px");
            if dismissed == 1 {
                assert_eq!(*told.dismissed.borrow(), ["a"]);
            }
        }
    }

    // Where the cards overlap, only the one drawn over the others takes the press: the drag, the click and the hover are
    // its alone, as the topmost element's in a browser.
    #[gpui::test]
    fn only_the_card_over_the_others_takes_the_press_where_they_overlap(cx: &mut TestAppContext) {
        for layout in [StackLayout::EasyUI, StackLayout::FirstCard] {
            // A card let go stays where it was, so each drag is in a window of its own.
            for (by, dismissed) in [(60., 0), (70., 1)] {
                let told = Rc::new(Told::default());
                let mut cx = stack_window(cx, &told, move |stack| {
                    stack.metrics(move |m| {
                        m.stack_layout = layout;
                        m.drag_distance = 3.;
                    })
                });
                let cx = &mut cx;
                // The middle of the first card, which the second and the third are behind, as tall as it or not.
                let card = cx.debug_bounds("card-a").expect("drawn");
                let from = point(card.left() + px(40.), card.top() + card.size.height / 2.);
                cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
                cx.update(|window, _| window.refresh());
                cx.run_until_parked_with_frame();
                cx.simulate_mouse_move(from + point(px(by), px(0.)), MouseButton::Left, Modifiers::none());
                cx.update(|window, _| window.refresh());
                cx.run_until_parked_with_frame();
                cx.simulate_mouse_up(from + point(px(by), px(0.)), MouseButton::Left, Modifiers::none());
                cx.run_until_parked_with_frame();
                // 60px is not more than the 60px that dismisses, as framer-motion's `offset.x > 60`.
                assert_eq!(told.dismissed.borrow().len(), dismissed, "{layout:?} dragged {by}px");
                if dismissed == 1 {
                    assert_eq!(*told.dismissed.borrow(), ["a"], "{layout:?}");
                }
            }
            let told = Rc::new(Told::default());
            let mut cx = stack_window(cx, &told, move |stack| stack.metrics(move |m| m.stack_layout = layout));
            let cx = &mut cx;
            let card = cx.debug_bounds("card-a").expect("drawn");
            cx.simulate_click(
                point(card.left() + px(40.), card.top() + card.size.height / 2.),
                Modifiers::none(),
            );
            assert_eq!(*told.selected.borrow(), ["a"], "{layout:?}");
        }
    }

    // Behind the first card, each is as tall as the first in its layout, and shorter by its scale in EasyUI's.
    #[gpui::test]
    fn the_cards_behind_the_first_are_as_tall_as_it_only_in_the_first_cards_layout(cx: &mut TestAppContext) {
        for (layout, as_tall) in [(StackLayout::EasyUI, false), (StackLayout::FirstCard, true)] {
            let told = Rc::new(Told::default());
            let mut cx = stack_window(cx, &told, move |stack| stack.metrics(move |m| m.stack_layout = layout));
            let cx = &mut cx;
            let first = cx.debug_bounds("card-a").expect("drawn").size.height;
            let second = cx.debug_bounds("card-b").expect("drawn").size.height;
            assert_eq!(second == first, as_tall, "{layout:?}: {first:?} and {second:?}");
        }
    }

    // The words, and the button that spreads the cards from the number of them.
    #[gpui::test]
    fn the_buttons_show_by_the_words_and_numbers_they_are_given(cx: &mut TestAppContext) {
        let told = Rc::new(Told::default());
        let mut cx = stack_window(cx, &told, |stack| {
            stack
                .labels(|l| l.read_all = "Read".into())
                .metrics(|m| m.toggle_from = 4)
        });
        let cx = &mut cx;
        assert!(cx.debug_bounds("toggle").is_none());
        assert!(cx.debug_bounds("read-all").is_some());
        let told = Rc::new(Told::default());
        let mut cx = stack_window(cx, &told, |stack| stack.metrics(|m| m.toggle_from = 2));
        let cx = &mut cx;
        assert!(cx.debug_bounds("toggle").is_some());
    }

    // framer-motion's speed of a drag let go: from the last place back to the first more than 100ms before it.
    #[test]
    fn the_speed_a_card_is_let_go_at_is_measured_over_the_last_100ms() {
        let start = Instant::now();
        let at = |ms: u64| start + std::time::Duration::from_millis(ms);
        let drag = |trail: Vec<(Instant, f32)>| Drag {
            id: "a".into(),
            start: point(px(0.), px(0.)),
            from: 0.,
            offset: 0.,
            started: true,
            trail,
        };
        // Still: no speed.
        assert_eq!(drag(vec![(at(0), 10.)]).velocity(), 0.);
        // 100px over 200ms, the last 50px of it in the last 100ms: measured from the move more than 100ms before.
        let trail = vec![(at(0), 0.), (at(50), 20.), (at(100), 50.), (at(200), 100.)];
        assert!((drag(trail).velocity() - (100. - 20.) / 0.15).abs() < 1.);
    }

    // A page moves the focus to the first or the last place Tab stops at in the stack, which are the ones Tab goes
    // through, in its order.
    #[gpui::test]
    fn the_first_and_the_last_stop_are_the_ends_of_the_tab_order(cx: &mut TestAppContext) {
        let told = Rc::new(Told::default());
        let stops = NotificationFocus::new();
        // Not drawn yet: nothing to move the focus to.
        assert!(stops.is_empty());
        let mut cx = stack_window(cx, &told, {
            let stops = stops.clone();
            move |stack| stack.stops(&stops)
        });
        let cx = &mut cx;
        // The "Mark all read" and the expand buttons, then a select and a dismiss stop for each of the three cards.
        assert_eq!(stops.len(), 2 + 3 * 2);
        let handles = stops.stops.borrow().clone();
        assert!(cx.update(|window, cx| stops.focus_first(window, cx)));
        for (at, handle) in handles.iter().enumerate() {
            assert!(cx.update(|window, _| handle.is_focused(window)), "stop {at}");
            cx.update(|window, cx| window.focus_next(cx));
        }
        assert!(cx.update(|window, cx| stops.focus_last(window, cx)));
        assert!(cx.update(|window, _| handles.last().unwrap().is_focused(window)));
        cx.update(|window, cx| window.focus_prev(cx));
        assert!(cx.update(|window, _| handles[handles.len() - 2].is_focused(window)));
        // A ring shows on it, as on one a key moved the focus to.
        assert!(cx.update(|window, cx| {
            stops.focus_last(window, cx);
            crate::focus::is_focus_visible(handles.last().unwrap(), window, cx)
        }));
    }

    // A stack with nothing to show has no stop: the page is told, and keeps the focus.
    #[gpui::test]
    fn a_stack_with_no_stop_leaves_the_focus_where_it_is(cx: &mut TestAppContext) {
        let stops = NotificationFocus::new();
        let (_, mut cx) = cx.add_window_view({
            let stops = stops.clone();
            move |_, _| crate::focus::Holder {
                draw: Rc::new(move || {
                    NotificationStack::new("empty")
                        .notifications(Vec::new())
                        .simulate(false)
                        .metrics(|m| m.toggle_from = 1)
                        .stops(&stops)
                        .into_any_element()
                }),
                keys: Default::default(),
            }
        });
        let cx = &mut cx;
        cx.run_until_parked_with_frame();
        let other = cx.update(|_, cx| cx.focus_handle());
        cx.update(|window, cx| window.focus(&other, cx));
        assert!(stops.is_empty());
        assert!(!cx.update(|window, cx| stops.focus_first(window, cx)));
        assert!(!cx.update(|window, cx| stops.focus_last(window, cx)));
        assert!(cx.update(|window, _| other.is_focused(window)));
    }

    // The icon the page draws is the one of each card, with the kind, the size and the color the sheets' would have.
    #[gpui::test]
    fn the_icon_of_the_page_is_drawn_for_each_kind(cx: &mut TestAppContext) {
        let told = Rc::new(Told::default());
        let given = Rc::new(RefCell::new(Vec::<(NotificationKind, f32, Hsla)>::new()));
        let mut cx = stack_window(cx, &told, {
            let given = given.clone();
            move |stack| {
                let given = given.clone();
                stack.kind_icon(move |kind, size, color| {
                    given.borrow_mut().push((kind, f32::from(size), color));
                    let name = match kind {
                        NotificationKind::Success => "icon-success",
                        NotificationKind::Warning => "icon-warning",
                        _ => "icon-info",
                    };
                    div().size(size).debug_selector(|| name.to_owned()).into_any_element()
                })
            }
        });
        let cx = &mut cx;
        // The stack has a success, a warning and an info (the first, with the kind of none).
        for name in ["icon-success", "icon-warning", "icon-info"] {
            let bounds = cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is drawn"));
            assert_eq!(f32::from(bounds.size.width), 16., "{name}");
            assert_eq!(f32::from(bounds.size.height), 16., "{name}");
        }
        let given = given.borrow();
        let colors = NotificationStackColors::of(&Theme::dark());
        for (kind, color) in [
            (NotificationKind::Success, colors.success_icon),
            (NotificationKind::Warning, colors.warning_icon),
            (NotificationKind::Info, colors.info_icon),
        ] {
            assert!(
                given.contains(&(kind, 16., color)),
                "{kind:?} with its color and the size of the sheets'"
            );
        }
    }

    fn top_of(cx: &mut VisualTestContext, name: &'static str) -> f32 {
        f32::from(
            cx.debug_bounds(name)
                .unwrap_or_else(|| panic!("{name} is drawn"))
                .origin
                .y,
        )
    }

    fn draw_again(cx: &mut VisualTestContext) {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked_with_frame();
    }

    // Expanded, a card goes from where it was to its place in the list with the spring, in all of the way (framer-motion's
    // `layout` moves the box with the same spring as the `y`): it does not jump to the place of the list's flow at once.
    #[gpui::test]
    fn the_cards_spread_from_where_they_were_with_the_spring(cx: &mut TestAppContext) {
        let told = Rc::new(Told::default());
        let mut cx = stack_window(cx, &told, |stack| stack);
        let cx = &mut cx;
        let stacked = top_of(cx, "card-c");
        let toggle = center(cx, "toggle");
        cx.simulate_click(toggle, Modifiers::default());
        draw_again(cx);
        let at_first = top_of(cx, "card-c");
        assert!(
            at_first - stacked < 10.,
            "the third card has not gone far ({stacked} to {at_first}) in the first frame"
        );
        cx.background_executor()
            .advance_clock(std::time::Duration::from_millis(1500));
        draw_again(cx);
        let spread = top_of(cx, "card-c");
        assert!(
            spread - stacked > 60.,
            "and it comes to its place ({stacked} to {spread})"
        );
        // It takes its time: more than 100ms to open, as a spring of 320, 24 and 0.7 does.
        let toggle = center(cx, "toggle");
        cx.simulate_click(toggle, Modifiers::default());
        draw_again(cx);
        cx.background_executor()
            .advance_clock(std::time::Duration::from_millis(100));
        draw_again(cx);
        assert!(
            top_of(cx, "card-c") - stacked > 10.,
            "still on its way back after 100ms"
        );
    }
}
