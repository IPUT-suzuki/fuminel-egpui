//! EasyUI's Activity Feed (<https://easyui.site/components/activity-feed>): a stream of telemetry events with a search,
//! filters by type with their counts, a simulated live stream that inserts events at the top, trace ids to copy, and
//! JSON payloads that open below their event.
//!
//! It is a view, as its search field is a [`TextInput`]:
//!
//! ```no_run
//! use egpui::activity_feed::{ActivityActor, ActivityEvent, ActivityEventStatus, ActivityEventType};
//! use egpui::ActivityFeed;
//! use gpui::{Context, Entity, Window, prelude::*};
//!
//! struct Page {
//!     feed: Entity<ActivityFeed>,
//! }
//!
//! impl Page {
//!     fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
//!         let feed = cx.new(|cx| {
//!             ActivityFeed::new(window, cx).events([ActivityEvent::new(
//!                 "evt-1",
//!                 ActivityEventType::Deploy,
//!                 ActivityEventStatus::Success,
//!                 "Edge Lambda function deployed",
//!                 "2 mins ago",
//!             )
//!             .actor(ActivityActor::new("DeployBot"))
//!             .payload([("version", "2.4.0".into()), ("sha", "8f3b2a".into())])])
//!         });
//!         Self { feed }
//!     }
//! }
//! # impl Render for Page {
//! #     fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { self.feed.clone() }
//! # }
//! ```
//!
//! # EasyUI との違い
//!
//! - `payload` (`Record<string, any>`) is a list of keys and [`PayloadValue`]s, which the inspector prints as
//!   `JSON.stringify(payload, null, 2)` does.
//! - `events` is [`ActivityFeed::events`] at first, and [`ActivityFeed::set_events`] later (EasyUI's effect that copies
//!   new `events` into its state).
//! - An event's `scale` (0.98 to 1 as it comes in, to 0.95 as it goes) is left out: GPUI cannot scale an element and
//!   its text. It fades and moves 8px down as it comes in, and fades as it goes.
//! - The other events move to their new places with the list's changes as framer-motion's `layout` moves them (with
//!   `springSnappy`): by their position only.
//! - The page's `letter-spacing: -0.011em` is left out (GPUI has none): the buttons are 1 to 2px wider.
//! - `className` and the `<div>`'s other attributes (`...props`, `role="region"`, `aria-label`) are left out.

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use web_time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{
    Animation, AnimationExt, App, ClipboardItem, Context, Div, ElementId, Entity, FocusHandle, FontWeight, Hsla,
    IntoElement, MouseButton, ParentElement, Radians, Render, ScrollHandle, SharedString, Stateful, Styled,
    Subscription, Task, Window, div, prelude::*, px, rgb,
};

use crate::canvas_2d;
use crate::focus::{self, keyed_focus};
use crate::icon::{Icon, IconName};
use crate::layout::auto_height;
use crate::layout_motion::layout_motion;
use crate::motion::Tween;
use crate::motion::{self, Easing, Spring};
use crate::overlay::{self};
use crate::pointer::Pointer;
use crate::scrollbar::{self, Scrollbar};
use crate::tailwind::TailwindText;
use crate::tailwind::{AMBER_400, BREAKPOINT_SM, EMERALD_400, EMERALD_500, ROSE_400, SKY_400, WHITE};
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::ActiveTheme;
use crate::truncate::TruncatedText;

/// What an event is about: its icon, and the filter it falls under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ActivityEventType {
    /// `'deploy'`: a white rocket.
    Deploy,
    /// `'security'`: an amber shield.
    Security,
    /// `'api'`: a sky-blue bolt.
    Api,
    /// `'system'`: an emerald server.
    System,
    /// `'error'`: a rose triangle (no filter of its own: under "All" only).
    Error,
}

/// How an event went: the color of the dot after its title.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ActivityEventStatus {
    /// `'success'`: emerald.
    Success,
    /// `'warning'`: amber.
    Warning,
    /// `'error'`: rose.
    Error,
    /// `'info'`: sky blue.
    Info,
}

/// Who did what an event records.
#[derive(Clone, Debug, PartialEq)]
pub struct ActivityActor {
    /// The name, shown after the event's time.
    pub name: SharedString,
    /// The avatar's URL (EasyUI takes it and does not show it).
    pub avatar: Option<SharedString>,
    /// The email (EasyUI takes it and does not show it).
    pub email: Option<SharedString>,
}

impl ActivityActor {
    /// An actor named `name`.
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self {
            name: name.into(),
            avatar: None,
            email: None,
        }
    }

    /// The avatar's URL.
    pub fn avatar(mut self, avatar: impl Into<SharedString>) -> Self {
        self.avatar = Some(avatar.into());
        self
    }

    /// The email.
    pub fn email(mut self, email: impl Into<SharedString>) -> Self {
        self.email = Some(email.into());
        self
    }
}

/// A value of an event's payload: what JSON holds.
#[derive(Clone, Debug, PartialEq)]
pub enum PayloadValue {
    /// `null`
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A number.
    Number(f64),
    /// A string.
    String(SharedString),
    /// An array.
    Array(Vec<PayloadValue>),
    /// An object: its keys and values, in order.
    Object(Vec<(SharedString, PayloadValue)>),
}

impl From<bool> for PayloadValue {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<f64> for PayloadValue {
    fn from(value: f64) -> Self {
        Self::Number(value)
    }
}

impl From<i32> for PayloadValue {
    fn from(value: i32) -> Self {
        Self::Number(value.into())
    }
}

impl From<&'static str> for PayloadValue {
    fn from(value: &'static str) -> Self {
        Self::String(value.into())
    }
}

impl From<String> for PayloadValue {
    fn from(value: String) -> Self {
        Self::String(value.into())
    }
}

impl From<SharedString> for PayloadValue {
    fn from(value: SharedString) -> Self {
        Self::String(value)
    }
}

impl<T: Into<PayloadValue>, const N: usize> From<[T; N]> for PayloadValue {
    fn from(values: [T; N]) -> Self {
        Self::Array(values.into_iter().map(Into::into).collect())
    }
}

impl From<Vec<PayloadValue>> for PayloadValue {
    fn from(values: Vec<PayloadValue>) -> Self {
        Self::Array(values)
    }
}

/// An event of the feed.
#[derive(Clone, Debug, PartialEq)]
pub struct ActivityEvent {
    /// What tells it apart from the other events.
    pub id: SharedString,
    /// What it is about.
    pub event_type: ActivityEventType,
    /// How it went.
    pub status: ActivityEventStatus,
    /// The title.
    pub title: SharedString,
    /// When, as shown (`'2 mins ago'`).
    pub timestamp: SharedString,
    /// When, in ISO 8601 (EasyUI takes it and does not show it).
    pub iso_timestamp: Option<SharedString>,
    /// A line below the title.
    pub description: Option<SharedString>,
    /// Who did it.
    pub actor: Option<ActivityActor>,
    /// The trace id, which a button shows and copies.
    pub trace_id: Option<SharedString>,
    /// How long it took (`'380ms'`).
    pub duration: Option<SharedString>,
    /// The data it carried, which the inspector shows as JSON.
    pub payload: Option<Vec<(SharedString, PayloadValue)>>,
}

impl ActivityEvent {
    /// An event with nothing more than these.
    pub fn new(
        id: impl Into<SharedString>,
        event_type: ActivityEventType,
        status: ActivityEventStatus,
        title: impl Into<SharedString>,
        timestamp: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            event_type,
            status,
            title: title.into(),
            timestamp: timestamp.into(),
            iso_timestamp: None,
            description: None,
            actor: None,
            trace_id: None,
            duration: None,
            payload: None,
        }
    }

    /// When, in ISO 8601.
    pub fn iso_timestamp(mut self, timestamp: impl Into<SharedString>) -> Self {
        self.iso_timestamp = Some(timestamp.into());
        self
    }

    /// A line below the title.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Who did it.
    pub fn actor(mut self, actor: ActivityActor) -> Self {
        self.actor = Some(actor);
        self
    }

    /// The trace id.
    pub fn trace_id(mut self, trace_id: impl Into<SharedString>) -> Self {
        self.trace_id = Some(trace_id.into());
        self
    }

    /// How long it took.
    pub fn duration(mut self, duration: impl Into<SharedString>) -> Self {
        self.duration = Some(duration.into());
        self
    }

    /// The data it carried: keys and values, in order.
    pub fn payload(mut self, payload: impl IntoIterator<Item = (impl Into<SharedString>, PayloadValue)>) -> Self {
        self.payload = Some(payload.into_iter().map(|(key, value)| (key.into(), value)).collect());
        self
    }

    /// Whether the search `query` finds it: in its title, description, trace id or actor's name, case aside.
    fn matches(&self, query: &str) -> bool {
        let query = query.to_lowercase();
        std::iter::once(Some(&self.title))
            .chain([
                self.description.as_ref(),
                self.trace_id.as_ref(),
                self.actor.as_ref().map(|actor| &actor.name),
            ])
            .flatten()
            .any(|text| text.to_lowercase().contains(&query))
    }
}

/// `JSON.stringify(value, null, 2)`.
fn to_json(payload: &[(SharedString, PayloadValue)]) -> String {
    let mut out = String::new();
    write_json(&PayloadValue::Object(payload.to_vec()), 0, &mut out);
    out
}

fn write_json(value: &PayloadValue, indent: usize, out: &mut String) {
    let pad = |out: &mut String, indent: usize| out.extend(std::iter::repeat_n(' ', indent));
    match value {
        PayloadValue::Null => out.push_str("null"),
        PayloadValue::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
        PayloadValue::Number(value) => out.push_str(&js_number(*value)),
        PayloadValue::String(text) => write_json_string(text, out),
        PayloadValue::Array(values) if values.is_empty() => out.push_str("[]"),
        PayloadValue::Object(entries) if entries.is_empty() => out.push_str("{}"),
        PayloadValue::Array(values) => {
            out.push_str("[\n");
            for (index, value) in values.iter().enumerate() {
                pad(out, indent + 2);
                write_json(value, indent + 2, out);
                out.push_str(if index + 1 < values.len() { ",\n" } else { "\n" });
            }
            pad(out, indent);
            out.push(']');
        }
        PayloadValue::Object(entries) => {
            out.push_str("{\n");
            for (index, (key, value)) in entries.iter().enumerate() {
                pad(out, indent + 2);
                write_json_string(key, out);
                out.push_str(": ");
                write_json(value, indent + 2, out);
                out.push_str(if index + 1 < entries.len() { ",\n" } else { "\n" });
            }
            pad(out, indent);
            out.push('}');
        }
    }
}

fn write_json_string(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// A number as JSON prints it: `null` for what is not finite, and no `.0` on whole numbers.
fn js_number(value: f64) -> String {
    if !value.is_finite() {
        "null".into()
    } else if value == 0. {
        "0".into()
    } else {
        format!("{value}")
    }
}

/// One of the events the live stream makes up every 3.5 seconds.
fn live_event() -> ActivityEvent {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    let id = format!("live-{millis}-{}", canvas_2d::random_base36(4));
    let trace = || format!("trc_{}", canvas_2d::random_base36(6));
    let types = [
        ActivityEventType::Deploy,
        ActivityEventType::Api,
        ActivityEventType::Security,
        ActivityEventType::System,
    ];
    let event_type = types[((canvas_2d::random() * types.len() as f32) as usize).min(types.len() - 1)];
    match event_type {
        ActivityEventType::Deploy => ActivityEvent::new(
            id,
            event_type,
            ActivityEventStatus::Success,
            "Cloudflare Worker deployed",
            "Just now",
        )
        .description("Production branch merged into main. SSL cert auto-renewed.")
        .duration("412ms")
        .trace_id(trace())
        .actor(ActivityActor::new("Bot Pipeline").email("ci@easyui.dev"))
        .payload([
            ("commit", "7a29e1f".into()),
            ("region", "iad1".into()),
            ("buildTimeMs", 1420.into()),
        ]),
        ActivityEventType::Api => ActivityEvent::new(
            id,
            event_type,
            ActivityEventStatus::Success,
            "POST /v1/auth/session 200 OK",
            "Just now",
        )
        .description("JWT token rotation completed for client.")
        .duration("18ms")
        .trace_id(trace())
        .actor(ActivityActor::new("User session"))
        .payload([
            ("method", "POST".into()),
            ("status", 200.into()),
            ("ip", "192.168.1.1".into()),
        ]),
        _ => {
            let security = event_type == ActivityEventType::Security;
            ActivityEvent::new(
                id,
                event_type,
                if security {
                    ActivityEventStatus::Warning
                } else {
                    ActivityEventStatus::Info
                },
                if security {
                    "Rate limit throttle triggered"
                } else {
                    "Cache purged across edge"
                },
                "Just now",
            )
            .description(if security {
                "IP exceeded 100 req/s bucket window."
            } else {
                "Global CDN stale cache invalidated."
            })
            .duration("4ms")
            .trace_id(trace())
            .payload([
                ("action", "throttle".into()),
                ("limit", 100.into()),
                ("window", "60s".into()),
            ])
        }
    }
}

/// An event drawn in the list: one that the filters show, or one leaving.
struct Row {
    event: ActivityEvent,
    shown: bool,
}

type ReplayHandler = Rc<dyn Fn(&ActivityEvent, &mut Window, &mut App) + 'static>;

/// A stream of telemetry events. See the [module](self).
pub struct ActivityFeed {
    events: Vec<ActivityEvent>,
    enable_live_simulation: bool,
    enable_filters: bool,
    enable_search: bool,
    max_entries: usize,
    on_event_replay: Option<ReplayHandler>,
    selected: Option<ActivityEventType>,
    search: Entity<TextInput>,
    /// The live stream's timer, while it streams.
    live: Option<Task<()>>,
    expanded: HashSet<SharedString>,
    copied: Option<SharedString>,
    /// The events drawn, with those leaving where they were (`AnimatePresence`).
    rows: Vec<Row>,
    /// Whether the list's `AnimatePresence` is mounted: it is not while no event passes the filters.
    presence_mounted: bool,
    /// The events there when it mounted, which do not come in (`initial={false}`).
    initial: HashSet<SharedString>,
    presence_generation: u64,
    /// Counts the changes of the rows, for their layout animation.
    layout_generation: u64,
    /// The list's scroll, which its scrollbar shows.
    scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl ActivityFeed {
    /// A feed with no events.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Tab goes on to the root's `focus::tab`, which shows the next stop's outline as a key moved the focus.
        let search = cx.new(|cx| {
            TextInput::new(window, cx)
                .placeholder("Search audit trace...")
                .placeholder_color(rgb(0x6b6b6b))
                .tab_navigation(false)
        });
        let subscriptions = vec![cx.subscribe(&search, |_, _, event: &TextInputEvent, cx| {
            if *event == TextInputEvent::Change {
                cx.notify();
            }
        })];
        Self {
            events: Vec::new(),
            enable_live_simulation: true,
            enable_filters: true,
            enable_search: true,
            max_entries: 20,
            on_event_replay: None,
            selected: None,
            search,
            live: None,
            expanded: HashSet::new(),
            copied: None,
            rows: Vec::new(),
            presence_mounted: false,
            initial: HashSet::new(),
            presence_generation: 0,
            layout_generation: 0,
            scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }

    /// The events, newest first.
    pub fn events(mut self, events: impl IntoIterator<Item = ActivityEvent>) -> Self {
        self.events = events.into_iter().collect();
        self
    }

    /// Replaces the events, the live ones too.
    pub fn set_events(&mut self, events: impl IntoIterator<Item = ActivityEvent>, cx: &mut Context<Self>) {
        self.events = events.into_iter().collect();
        cx.notify();
    }

    /// Whether the button that starts and stops the live stream shows (`true`).
    pub fn enable_live_simulation(mut self, enable: bool) -> Self {
        self.enable_live_simulation = enable;
        self
    }

    /// Whether the filters by type show (`true`).
    pub fn enable_filters(mut self, enable: bool) -> Self {
        self.enable_filters = enable;
        self
    }

    /// Whether the search field shows (`true`).
    pub fn enable_search(mut self, enable: bool) -> Self {
        self.enable_search = enable;
        self
    }

    /// How many events the live stream keeps (20): a new one pushes the oldest out.
    pub fn max_entries(mut self, max: usize) -> Self {
        self.max_entries = max;
        self
    }

    /// Shows a replay button on each event, which runs `handler` with it.
    pub fn on_event_replay(mut self, handler: impl Fn(&ActivityEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_event_replay = Some(Rc::new(handler));
        self
    }

    fn toggle_live(&mut self, cx: &mut Context<Self>) {
        if self.live.take().is_none() {
            self.live = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(3500)).await;
                    let added = this.update(cx, |this, cx| {
                        let keep = this.max_entries.saturating_sub(1);
                        this.events.truncate(keep);
                        this.events.insert(0, live_event());
                        cx.notify();
                    });
                    if added.is_err() {
                        break;
                    }
                }
            }));
        }
        cx.notify();
    }

    fn copy(&mut self, text: SharedString, cx: &mut Context<Self>) {
        cx.write_clipboard(
            gpui::ClipboardKind::Standard,
            ClipboardItem::new_string(text.to_string()),
        );
        self.copied = Some(text);
        cx.notify();
        // Each copy clears what is shown as copied 2 seconds later, whatever was copied since.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            this.update(cx, |this, cx| {
                this.copied = None;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn filtered(&self, cx: &App) -> Vec<ActivityEvent> {
        let query = self.search.read(cx).value();
        let blank = query.trim().is_empty();
        self.events
            .iter()
            .filter(|event| self.selected.is_none_or(|selected| event.event_type == selected))
            .filter(|event| blank || event.matches(query))
            .cloned()
            .collect()
    }

    /// Puts the events that pass the filters in the rows, keeping those that leave where they were.
    fn sync_rows(&mut self, filtered: Vec<ActivityEvent>) {
        if filtered.is_empty() {
            // The list's `AnimatePresence` unmounts: what was leaving goes at once.
            self.rows.clear();
            self.presence_mounted = false;
            return;
        }
        let before: Vec<SharedString> = self.rows.iter().map(|row| row.event.id.clone()).collect();
        if !self.presence_mounted {
            self.presence_mounted = true;
            self.presence_generation += 1;
            self.initial = filtered.iter().map(|event| event.id.clone()).collect();
            self.rows.clear();
        }
        let mut rows: Vec<Row> = filtered.into_iter().map(|event| Row { event, shown: true }).collect();
        for (index, row) in self.rows.drain(..).enumerate() {
            if !rows.iter().any(|shown| shown.event.id == row.event.id) {
                let at = index.min(rows.len());
                rows.insert(
                    at,
                    Row {
                        event: row.event,
                        shown: false,
                    },
                );
            }
        }
        if rows.iter().map(|row| &row.event.id).ne(before.iter()) {
            self.layout_generation += 1;
        }
        self.rows = rows;
    }
}

/// The focus of the `<button>` `id`: a tab stop, and whether it shows the page's `:focus-visible` outline.
fn button_focus(window: &mut Window, cx: &mut App, id: &ElementId) -> (FocusHandle, bool) {
    let focus = keyed_focus(window, cx, overlay::child_id(id, "focus"), true);
    let shown = focus::is_focus_visible(&focus, window, cx);
    (focus, shown)
}

/// How far the pointer over the element `id` has turned it to its hover look: 0 to 1, along `transition`, or at once.
fn hover(window: &mut Window, cx: &mut App, id: &ElementId, transition: Option<motion::Tween>) -> (Pointer, f32) {
    let pointer = Pointer::of(window, cx, id);
    let target = if pointer.hovered { 1. } else { 0. };
    let amount = match transition {
        Some(transition) => motion::animate(window, cx, overlay::child_id(id, "hover"), target, transition),
        None => target,
    };
    (pointer, amount)
}

fn hsla(color: u32) -> Hsla {
    rgb(color).into()
}

fn type_icon(event_type: ActivityEventType) -> Icon {
    let (name, color) = match event_type {
        ActivityEventType::Deploy => (IconName::Rocket, WHITE),
        ActivityEventType::Security => (IconName::Shield, AMBER_400),
        ActivityEventType::Api => (IconName::Zap, SKY_400),
        ActivityEventType::System => (IconName::Server, EMERALD_400),
        ActivityEventType::Error => (IconName::TriangleAlert, ROSE_400),
    };
    Icon::new(name).size(px(14.)).color(rgb(color))
}

fn status_color(status: ActivityEventStatus) -> u32 {
    match status {
        ActivityEventStatus::Success => EMERALD_400,
        ActivityEventStatus::Warning => AMBER_400,
        ActivityEventStatus::Error => ROSE_400,
        ActivityEventStatus::Info => SKY_400,
    }
}

/// The filters: the type each shows, and its label.
const CATEGORIES: [(Option<ActivityEventType>, &str); 5] = [
    (None, "All"),
    (Some(ActivityEventType::Deploy), "Deploy"),
    (Some(ActivityEventType::Security), "Security"),
    (Some(ActivityEventType::Api), "API"),
    (Some(ActivityEventType::System), "System"),
];

impl ActivityFeed {
    fn search_field(&self, window: &mut Window, cx: &mut Context<Self>, sm: bool) -> impl IntoElement {
        let theme = cx.theme().clone();
        let focused = self.search.read(cx).is_focused(window);
        let radius = theme.rounded_lg();
        let input = self.search.clone();
        div()
            .relative()
            .map(|field| if sm { field.w(px(224.)) } else { field.flex_1() })
            .child(
                div()
                    .w_full()
                    .h(px(30.))
                    .pl_9()
                    .pr_3()
                    .flex()
                    .items_center()
                    .rounded(radius)
                    .bg(theme.surface_raised)
                    .border_1()
                    .border_color(theme.border)
                    .tw_text_xs()
                    .text_color(theme.text_primary)
                    .cursor_text()
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        input.update(cx, |input, cx| input.focus(window, cx))
                    })
                    .child(div().flex_1().min_w_0().child(self.search.clone())),
            )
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
            .when(focused, |field| {
                field.child(focus::outline(radius, 1., 0., hsla(WHITE)))
            })
    }

    fn live_button(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = ElementId::from(("activity-feed-live", cx.entity_id().as_u64() as usize));
        let streaming = self.live.is_some();
        let (pointer, hovered) = hover(window, cx, &id, Some(Tween::tailwind(0.15)));
        let (focus, focus_shown) = button_focus(window, cx, &id);
        let on = motion::animate(
            window,
            cx,
            overlay::child_id(&id, "on"),
            if streaming { 1. } else { 0. },
            Tween::tailwind(0.15),
        );
        let emerald = hsla(EMERALD_500);
        let text = motion::mix_css(
            motion::mix_css(theme.text_subtle, hsla(WHITE), hovered),
            hsla(EMERALD_400),
            on,
        );
        let icon = if streaming {
            // `animate-pulse`: to half opacity and back every 2 seconds.
            div()
                .flex_none()
                .size(px(14.))
                .with_animation(
                    overlay::child_id(&id, "pulse"),
                    Animation::new(Duration::from_secs(2)).repeat(),
                    |icon, t| {
                        icon.opacity(motion::keyframes(
                            &[1., 0.5, 1.],
                            t,
                            Easing::CubicBezier(0.4, 0., 0.6, 1.),
                        ))
                        .child(Icon::new(IconName::Radio).size(px(14.)).color(rgb(EMERALD_400)))
                    },
                )
                .into_any_element()
        } else {
            Icon::new(IconName::Radio)
                .size(px(14.))
                .color(theme.text_subtle)
                .into_any_element()
        };
        pointer
            .track(div().id(id))
            .track_focus(&focus)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap_2()
            .px_3()
            .py(px(6.))
            .rounded(theme.rounded_lg())
            .tw_text_xs()
            .font_family(theme.font_mono.clone())
            .border_1()
            .border_color(motion::mix_css(theme.border, emerald.opacity(0.3), on))
            .bg(motion::mix_css(theme.surface_raised, emerald.opacity(0.1), on))
            .text_color(text)
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| this.toggle_live(cx)))
            .child(icon)
            .child(if streaming {
                "Live Stream Active"
            } else {
                "Start Live Stream"
            })
            .when(focus_shown, |button| {
                button.child(focus::outline_with_border(
                    theme.rounded_lg(),
                    1.,
                    2.,
                    2.,
                    theme.indicator_active,
                ))
            })
    }

    fn filters(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let entity = cx.entity_id().as_u64() as usize;
        let count = |category: Option<ActivityEventType>| {
            self.events
                .iter()
                .filter(|event| category.is_none_or(|category| event.event_type == category))
                .count()
        };
        let tabs: Vec<_> = CATEGORIES
            .into_iter()
            .enumerate()
            .map(|(index, (category, label))| {
                let id = ElementId::NamedChild(
                    Arc::new(("activity-feed-filter", entity).into()),
                    format!("{index}").into(),
                );
                let selected = self.selected == category;
                let (pointer, hovered) = hover(window, cx, &id, Some(Tween::tailwind(0.15)));
                let (focus, focus_shown) = button_focus(window, cx, &id);
                let on = motion::animate(
                    window,
                    cx,
                    overlay::child_id(&id, "selected"),
                    if selected { 1. } else { 0. },
                    Tween::tailwind(0.15),
                );
                pointer
                    .track(div().id(id))
                    .track_focus(&focus)
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_1p5()
                    .px_3()
                    .py_1()
                    .tw_text_xs()
                    .rounded(theme.rounded_lg())
                    .font_weight(FontWeight::MEDIUM)
                    .whitespace_nowrap()
                    .border_1()
                    .border_color(theme.border)
                    .bg(motion::mix_css(
                        motion::mix_css(theme.surface, theme.surface_raised, hovered),
                        theme.surface_raised,
                        on,
                    ))
                    .text_color(motion::mix_css(
                        motion::mix_css(theme.text_subtle, theme.text_secondary, hovered),
                        hsla(WHITE),
                        on,
                    ))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected = category;
                        cx.notify();
                    }))
                    .child(label)
                    .child(
                        div()
                            .text_size(px(10.))
                            .line_height(px(40. / 3.))
                            .font_family(theme.font_mono.clone())
                            .opacity(0.6)
                            .child(format!("({})", count(category))),
                    )
                    .when(focus_shown, |button| {
                        button.child(focus::outline_with_border(
                            theme.rounded_lg(),
                            1.,
                            2.,
                            2.,
                            theme.indicator_active,
                        ))
                    })
            })
            .collect();
        div()
            .id(("activity-feed-filters", entity))
            .flex()
            .items_center()
            .gap_1p5()
            .overflow_x_scroll()
            .pb_3()
            .mb_4()
            .children(tabs)
    }

    /// A small button of an event's actions: `text-text-subtle hover:text-white hover:bg-surface transition-colors`.
    fn action_button(
        window: &mut Window,
        cx: &mut App,
        id: ElementId,
        padding: f32,
        icon: impl FnOnce(Hsla) -> Icon,
    ) -> Stateful<Div> {
        let theme = cx.theme().clone();
        let (pointer, hovered) = hover(window, cx, &id, Some(Tween::tailwind(0.15)));
        let (focus, focus_shown) = button_focus(window, cx, &id);
        let color = motion::mix_css(theme.text_subtle, hsla(WHITE), hovered);
        pointer
            .track(div().id(id))
            .track_focus(&focus)
            .relative()
            .flex()
            .p(px(padding))
            .rounded(theme.rounded_lg())
            .bg(motion::mix_css(theme.surface.opacity(0.), theme.surface, hovered))
            .cursor_pointer()
            .child(icon(color))
            .when(focus_shown, |button| {
                button.child(focus::focus_visible(theme.rounded_lg(), theme.indicator_active))
            })
    }

    fn card(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        event: &ActivityEvent,
        key: &ElementId,
    ) -> Stateful<Div> {
        let theme = cx.theme().clone();
        let (card_pointer, card_hovered) = hover(window, cx, key, Some(Tween::tailwind(0.15)));
        let open = self.expanded.contains(&event.id);

        let trace = event.trace_id.clone().map(|trace| {
            let id = overlay::child_id(key, "trace");
            let (pointer, hovered) = hover(window, cx, &id, Some(Tween::tailwind(0.15)));
            let (focus, focus_shown) = button_focus(window, cx, &id);
            let copied = self.copied.as_ref() == Some(&trace);
            let copy = trace.clone();
            pointer
                .track(div().id(id))
                .track_focus(&focus)
                .relative()
                .flex()
                .items_center()
                .gap_1()
                .px_2()
                .py_1()
                .rounded(theme.rounded())
                .border_1()
                .border_color(theme.border)
                .bg(motion::mix_css(theme.surface, hsla(0x171717), hovered))
                .text_size(px(10.))
                .line_height(px(15.))
                .font_family(theme.font_mono.clone())
                .text_color(motion::mix_css(theme.text_secondary, hsla(WHITE), hovered))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| this.copy(copy.clone(), cx)))
                .child(trace)
                .child(if copied {
                    Icon::new(IconName::Check).size(px(12.)).color(rgb(WHITE))
                } else {
                    Icon::new(IconName::Copy).size(px(12.)).color(theme.text_subtle)
                })
                .when(focus_shown, |button| {
                    button.child(focus::outline_with_border(
                        theme.rounded(),
                        1.,
                        2.,
                        2.,
                        theme.indicator_active,
                    ))
                })
        });
        let replay = self.on_event_replay.clone().map(|handler| {
            let event = event.clone();
            Self::action_button(window, cx, overlay::child_id(key, "replay"), 6., |color| {
                Icon::new(IconName::RotateCw).size(px(14.)).color(color)
            })
            .on_click(move |_, window, cx| handler(&event, window, cx))
        });
        let chevron = motion::animate(
            window,
            cx,
            overlay::child_id(key, "chevron"),
            if open { 180. } else { 0. },
            Tween::ease_in_out(0.15),
        );
        let toggle = event.payload.as_ref().map(|_| {
            let id = event.id.clone();
            Self::action_button(window, cx, overlay::child_id(key, "toggle"), 4., |color| {
                Icon::new(IconName::ChevronDown)
                    .size(px(14.))
                    .color(color)
                    .rotate(Radians(chevron.to_radians()))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.expanded.remove(&id) {
                    this.expanded.insert(id.clone());
                }
                cx.notify();
            }))
        });

        let inspector = event.payload.as_ref().and_then(|payload| {
            let progress = motion::presence(window, cx, overlay::child_id(key, "payload"), open, Spring::GENTLE)?;
            let json: SharedString = to_json(payload).into();
            let copy_id = overlay::child_id(key, "copy-json");
            // No `transition-colors`: the color changes at once.
            let (pointer, hovered) = hover(window, cx, &copy_id, None);
            let (focus, focus_shown) = button_focus(window, cx, &copy_id);
            let color = motion::mix_css(theme.text_secondary, hsla(WHITE), hovered);
            let copy = json.clone();
            let content = div().mt_3().pt_3().border_t_1().border_color(theme.border).child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .mb_1()
                            .text_size(px(10.))
                            .line_height(px(15.))
                            .font_family(theme.font_mono.clone())
                            .text_color(theme.text_subtle)
                            .child("PAYLOAD SNAPSHOT (JSON)")
                            .child(
                                pointer
                                    .track(div().id(copy_id))
                                    .track_focus(&focus)
                                    .relative()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .text_color(color)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| this.copy(copy.clone(), cx)))
                                    .child(Icon::new(IconName::Copy).size(px(12.)).color(color))
                                    .child("Copy JSON")
                                    .when(focus_shown, |button| {
                                        button.child(focus::focus_visible(px(0.), theme.indicator_active))
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .id(overlay::child_id(key, "json"))
                            .p_3()
                            .rounded(theme.rounded_lg())
                            .bg(theme.bg)
                            .border_1()
                            .border_color(theme.border)
                            .overflow_x_scroll()
                            .font_family(theme.font_mono.clone())
                            .text_size(px(11.))
                            .line_height(px(11. * 1.625))
                            .text_color(theme.text_secondary)
                            .whitespace_nowrap()
                            .child(json),
                    ),
            );
            Some(
                auto_height(window, cx, overlay::child_id(key, "payload-height"), progress, content)
                    .opacity(progress.clamp(0., 1.)),
            )
        });

        let meta = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_3()
            .text_size(px(10.))
            .line_height(px(15.))
            .font_family(theme.font_mono.clone())
            .text_color(theme.text_subtle)
            .child(event.timestamp.clone())
            .when_some(event.duration.clone(), |meta, duration| meta.child("•").child(duration))
            .when_some(event.actor.as_ref(), |meta, actor| {
                meta.child("•")
                    .child(div().text_color(theme.text_secondary).child(actor.name.clone()))
            });

        card_pointer
            .track(div().id(overlay::child_id(key, "card")))
            .overflow_hidden()
            .p(px(14.))
            .rounded(theme.rounded_xl())
            .border_1()
            .border_color(motion::mix_css(theme.border, theme.border_hover, card_hovered))
            .bg(theme.surface_raised)
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .gap_3()
                            .min_w_0()
                            .child(
                                div()
                                    .mt_0p5()
                                    .size_8()
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(theme.rounded_lg())
                                    .bg(theme.surface)
                                    .border_1()
                                    .border_color(theme.border)
                                    .child(type_icon(event.event_type)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .items_center()
                                            .gap_2()
                                            .mb_0p5()
                                            .child(
                                                div()
                                                    .min_w_0()
                                                    .truncate()
                                                    .tw_text_xs()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(WHITE))
                                                    .child(TruncatedText::new(event.title.clone())),
                                            )
                                            .child(
                                                div()
                                                    .flex_none()
                                                    .size_1p5()
                                                    .rounded_full()
                                                    .bg(rgb(status_color(event.status))),
                                            ),
                                    )
                                    .when_some(event.description.clone(), |text, description| {
                                        text.child(
                                            div()
                                                .mb_1p5()
                                                .line_clamp(1)
                                                .text_size(px(11.))
                                                .line_height(px(16.5))
                                                .text_color(theme.text_secondary)
                                                .child(description),
                                        )
                                    })
                                    .child(meta),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap_1()
                            .children(trace)
                            .children(replay)
                            .children(toggle),
                    ),
            )
            .children(inspector)
    }
}

impl Render for ActivityFeed {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let sm = window.viewport_size().width >= BREAKPOINT_SM;
        let entity = cx.entity_id().as_u64() as usize;

        let filtered = self.filtered(cx);
        self.sync_rows(filtered);

        // Each row comes in from 0 and leaves to 0; the rows there when the list mounted start at 1.
        let mut cards = Vec::new();
        let mut gone = Vec::new();
        let rows: Vec<(ActivityEvent, bool)> = self.rows.iter().map(|row| (row.event.clone(), row.shown)).collect();
        for (event, shown) in rows {
            let key = ElementId::NamedInteger(event.id.clone(), self.presence_generation);
            let initial = if self.initial.contains(&event.id) { 1. } else { 0. };
            let progress = motion::animate_from(
                window,
                cx,
                overlay::child_id(&key, "presence"),
                initial,
                if shown { 1. } else { 0. },
                Spring::SNAPPY,
            );
            if !shown && progress <= 0. {
                gone.push(event.id.clone());
                continue;
            }
            let y = if shown { -8. * (1. - progress) } else { 0. };
            let card = div()
                .relative()
                .top(px(y))
                .opacity(progress.clamp(0., 1.))
                .child(self.card(window, cx, &event, &key));
            cards.push(layout_motion(
                overlay::child_id(&key, "layout"),
                Spring::SNAPPY,
                self.layout_generation,
                // The coming in moves the card inside, so that its layout animation sees only the list's changes.
                div().child(card),
            ));
        }
        if !gone.is_empty() {
            self.rows.retain(|row| !gone.contains(&row.event.id));
            for id in &gone {
                self.initial.remove(id);
            }
            self.layout_generation += 1;
        }

        let list = if self.rows.is_empty() {
            div()
                .py_12()
                .text_center()
                .tw_text_xs()
                .text_color(theme.text_subtle)
                .rounded(theme.rounded_xl())
                .border_1()
                .border_color(theme.border)
                .bg(theme.surface_raised)
                .child("No activity events recorded matching filters.")
                .into_any_element()
        } else {
            // Chrome gives the overflowing list easyui.site's 6px scrollbar, past its `pr-1`: the events are 6px
            // narrower while it shows.
            let shown = Scrollbar::shown(&self.scroll, true);
            let bar_id = ElementId::from(("activity-feed-scrollbar", entity));
            div()
                .relative()
                .when(shown, |parent| parent.pr(px(scrollbar::WIDTH)))
                .child(
                    div()
                        .id(("activity-feed-list", entity))
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .max_h(px(if sm { 320. } else { 280. }))
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .pr_1()
                        .children(cards),
                )
                .when(shown, |parent| {
                    parent.child(Scrollbar::new(bar_id.clone(), &self.scroll, true))
                })
                .child(scrollbar::watch_overflow(bar_id, &self.scroll, true, shown, window, cx))
                .into_any_element()
        };

        let search = if self.enable_search {
            Some(self.search_field(window, cx, sm).into_any_element())
        } else {
            None
        };
        let live = if self.enable_live_simulation {
            Some(self.live_button(window, cx).into_any_element())
        } else {
            None
        };
        let filters = if self.enable_filters {
            Some(self.filters(window, cx).into_any_element())
        } else {
            None
        };

        div()
            .w_full()
            .rounded(theme.rounded_xl())
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface)
            .p(px(if sm { 20. } else { 14. }))
            .text_color(theme.text_primary)
            .child(
                div()
                    .flex()
                    .map(|controls| {
                        if sm {
                            controls.flex_row().items_center()
                        } else {
                            controls.flex_col()
                        }
                    })
                    .justify_between()
                    .gap_3()
                    .pb(px(14.))
                    .mb(px(14.))
                    .border_b_1()
                    .border_color(theme.border)
                    .child(div().flex().items_center().gap_2().children(search))
                    .children(live),
            )
            .children(filters)
            .child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_json_indents_as_json_stringify_does() {
        let payload = vec![
            ("version".into(), PayloadValue::from("2.4.0")),
            ("regions".into(), PayloadValue::from(["iad1", "sfo1"])),
            ("ageDays".into(), PayloadValue::from(92)),
            ("ratio".into(), PayloadValue::from(0.12)),
            ("empty".into(), PayloadValue::Array(Vec::new())),
            ("quote".into(), PayloadValue::from("a\"b\n")),
        ];
        assert_eq!(
            to_json(&payload),
            "{\n  \"version\": \"2.4.0\",\n  \"regions\": [\n    \"iad1\",\n    \"sfo1\"\n  ],\n  \"ageDays\": 92,\n  \
             \"ratio\": 0.12,\n  \"empty\": [],\n  \"quote\": \"a\\\"b\\n\"\n}"
        );
    }
}
