//! EasyUI's AI Agent Activity (<https://easyui.site/components/ai-agent-activity>).
//!
//! ## Differences from EasyUI
//!
//! - EasyUI's compound parts (`AgentActivityHeader`, `AgentActivityTimeline` and `AgentActivityItem` under a React
//!   context, given as `children`) are not offered one by one: the card always draws its header and its timeline,
//!   as it does without `children`.
//! - `Record<string, any>` inputs and outputs are [`JsonValue`]s. They are shown as the page shows
//!   `JSON.stringify(value, null, 2)` in a `<div>`: on one line, with the line breaks and the indentation as single
//!   spaces.
//! - The indicator's `transition-all` between statuses is not drawn: it changes at once.
//! - `useReducedMotion` is not followed: GPUI has no such setting.
//! - `accentColor` is kept without being drawn, as EasyUI only stores it in a CSS variable that nothing reads.
//! - The sizes are those of `sm:` and up (a window at least 640px wide), where the gallery runs.

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    Animation, AnimationExt as _, AnyElement, AnyView, App, ElementId, FontWeight, Hsla, IntoElement, KeyDownEvent,
    ParentElement, Radians, RenderOnce, SharedString, Styled, Window, div, prelude::*, px, relative,
};

use crate::card_canvas::{flag, hex, hexa, indexed_key, key};
use crate::focus::{focus_visible, is_focus_visible, keyed_focus, outline_with_border};
use crate::icon::{Icon, IconName};
use crate::layout::measure;
use crate::motion::{self, Easing, Spring, Tween};
use crate::tailwind::{EMERALD_400, EMERALD_500, EMERALD_600, ROSE_500, TailwindText};
use crate::text::TrackedText;
use crate::theme::{ActiveTheme, Theme};
use crate::truncate::TruncatedText;

/// What an agent's step does (`ActivityType`). EasyUI keeps it without drawing it, and so does this.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ActivityType {
    /// `thinking`
    #[default]
    Thinking,
    /// `searching`
    Searching,
    /// `reading`
    Reading,
    /// `writing`
    Writing,
    /// `tool_execution`
    ToolExecution,
    /// `api_request`
    ApiRequest,
    /// `database_query`
    DatabaseQuery,
    /// `code_execution`
    CodeExecution,
    /// `completed`
    Completed,
    /// `failed`
    Failed,
    /// `cancelled`
    Cancelled,
}

/// Where an agent's step is (`ActivityStatus`).
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ActivityStatus {
    /// Not started: a small dot.
    #[default]
    Pending,
    /// Running: a spinning arrow in a ringed circle.
    Running,
    /// Done: a green check.
    Success,
    /// Failed: a red alert.
    Error,
    /// Stopped: a pause mark.
    Cancelled,
}

/// A JSON value, for the `Record<string, any>` a step's input and output can be.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq)]
pub enum JsonValue {
    /// `null`
    Null,
    /// `true` or `false`
    Bool(bool),
    /// A number; one that is not finite is written `null`, as `JSON.stringify` writes it.
    Number(f64),
    /// A string.
    String(SharedString),
    /// An array.
    Array(Vec<JsonValue>),
    /// An object, its fields in their order.
    Object(Vec<(SharedString, JsonValue)>),
}

impl JsonValue {
    /// An object with `fields` in their order.
    pub fn object<K: Into<SharedString>, V: Into<JsonValue>>(fields: impl IntoIterator<Item = (K, V)>) -> Self {
        Self::Object(fields.into_iter().map(|(k, v)| (k.into(), v.into())).collect())
    }

    /// `JSON.stringify(value, null, 2)` as an HTML `<div>` shows it: whitespace runs collapsed to one space.
    fn shown(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }

    fn write(&self, out: &mut String) {
        match self {
            Self::Null => out.push_str("null"),
            Self::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
            Self::Number(value) if value.is_finite() => out.push_str(&value.to_string()),
            Self::Number(_) => out.push_str("null"),
            Self::String(value) => write_json_string(value, out),
            Self::Array(items) if items.is_empty() => out.push_str("[]"),
            Self::Array(items) => {
                out.push_str("[ ");
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    item.write(out);
                }
                out.push_str(" ]");
            }
            Self::Object(fields) if fields.is_empty() => out.push_str("{}"),
            Self::Object(fields) => {
                out.push_str("{ ");
                for (i, (name, value)) in fields.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    write_json_string(name, out);
                    out.push_str(": ");
                    value.write(out);
                }
                out.push_str(" }");
            }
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
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

impl From<&str> for JsonValue {
    fn from(value: &str) -> Self {
        Self::String(SharedString::from(value.to_string()))
    }
}

impl From<String> for JsonValue {
    fn from(value: String) -> Self {
        Self::String(value.into())
    }
}

impl From<f64> for JsonValue {
    fn from(value: f64) -> Self {
        Self::Number(value)
    }
}

impl From<i32> for JsonValue {
    fn from(value: i32) -> Self {
        Self::Number(value.into())
    }
}

impl From<bool> for JsonValue {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

/// A step's input or output: text, or a JSON value (`string | Record<string, any>`).
#[derive(Clone, Debug, PartialEq)]
pub enum ActivityValue {
    /// Text, shown with its whitespace runs as single spaces.
    Text(SharedString),
    /// A JSON value, shown as `JSON.stringify(value, null, 2)` is in a `<div>`.
    Json(JsonValue),
}

impl ActivityValue {
    /// Whether JavaScript takes it for true: everything but empty text.
    fn is_given(&self) -> bool {
        !matches!(self, Self::Text(text) if text.is_empty())
    }

    fn shown(&self) -> String {
        match self {
            Self::Text(text) => collapse_whitespace(text),
            Self::Json(value) => value.shown(),
        }
    }
}

impl From<&str> for ActivityValue {
    fn from(value: &str) -> Self {
        Self::Text(SharedString::from(value.to_string()))
    }
}

impl From<SharedString> for ActivityValue {
    fn from(value: SharedString) -> Self {
        Self::Text(value)
    }
}

impl From<JsonValue> for ActivityValue {
    fn from(value: JsonValue) -> Self {
        Self::Json(value)
    }
}

fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What opens under a step when it is expanded (`details`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentActivityDetails {
    input: Option<ActivityValue>,
    output: Option<ActivityValue>,
    code_snippet: Option<SharedString>,
    language: Option<SharedString>,
}

impl AgentActivityDetails {
    /// No details yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Shown under "Parameters" (`input`).
    pub fn input(mut self, input: impl Into<ActivityValue>) -> Self {
        self.input = Some(input.into());
        self
    }

    /// Shown under "Output Result" (`output`).
    pub fn output(mut self, output: impl Into<ActivityValue>) -> Self {
        self.output = Some(output.into());
        self
    }

    /// Code shown as it is written, line by line (`codeSnippet`).
    pub fn code_snippet(mut self, code: impl Into<SharedString>) -> Self {
        self.code_snippet = Some(code.into());
        self
    }

    /// The label over the code; without it, "Code" (`language`).
    pub fn language(mut self, language: impl Into<SharedString>) -> Self {
        self.language = Some(language.into());
        self
    }
}

/// One step of the agent (`AgentActivityItemData`).
#[derive(Clone, Debug, PartialEq)]
pub struct AgentActivityItemData {
    id: SharedString,
    activity_type: ActivityType,
    title: SharedString,
    description: Option<SharedString>,
    status: ActivityStatus,
    duration: Option<SharedString>,
    timestamp: Option<SharedString>,
    metadata: Option<Vec<(SharedString, SharedString)>>,
    details: Option<AgentActivityDetails>,
}

impl AgentActivityItemData {
    /// A step with its id (unique in the list), its title and its status.
    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>, status: ActivityStatus) -> Self {
        Self {
            id: id.into(),
            activity_type: ActivityType::default(),
            title: title.into(),
            description: None,
            status,
            duration: None,
            timestamp: None,
            metadata: None,
            details: None,
        }
    }

    /// The step's id.
    pub fn id(&self) -> &SharedString {
        &self.id
    }

    /// The step's status.
    pub fn status(&self) -> ActivityStatus {
        self.status
    }

    /// The same step with another status.
    pub fn with_status(mut self, status: ActivityStatus) -> Self {
        self.status = status;
        self
    }

    /// What kind of step it is (`type`).
    pub fn activity_type(mut self, activity_type: ActivityType) -> Self {
        self.activity_type = activity_type;
        self
    }

    /// The line under the title (`description`).
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// The text at the title's right, such as `42ms` (`duration`).
    pub fn duration(mut self, duration: impl Into<SharedString>) -> Self {
        self.duration = Some(duration.into());
        self
    }

    /// When the step ran (`timestamp`). EasyUI keeps it without drawing it, and so does this.
    pub fn timestamp(mut self, timestamp: impl Into<SharedString>) -> Self {
        self.timestamp = Some(timestamp.into());
        self
    }

    /// Named values shown as badges at the bottom of the details (`metadata`). Even none makes the step expandable,
    /// as an empty object does in EasyUI.
    pub fn metadata<K: Into<SharedString>, V: Into<SharedString>>(
        mut self,
        metadata: impl IntoIterator<Item = (K, V)>,
    ) -> Self {
        self.metadata = Some(metadata.into_iter().map(|(k, v)| (k.into(), v.into())).collect());
        self
    }

    /// What opens under the step (`details`).
    pub fn details(mut self, details: AgentActivityDetails) -> Self {
        self.details = Some(details);
        self
    }

    fn has_details(&self) -> bool {
        self.details.is_some() || self.metadata.is_some()
    }
}

type ItemElement = Rc<dyn Fn(&SharedString, &mut Window, &mut App) -> Option<AnyElement> + 'static>;
type Spinner = Rc<dyn Fn(&SharedString, &mut Window, &mut App) -> AnyElement + 'static>;
type StatusTooltip = Rc<dyn Fn(ActivityStatus, &mut Window, &mut App) -> AnyView + 'static>;
type ToggleHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App) + 'static>;
type MetricsEdit = Box<dyn Fn(&mut AIAgentActivityMetrics)>;
type ColorsEdit = Box<dyn Fn(&mut AIAgentActivityColors)>;

/// How an [`AIAgentActivity`] looks.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AIAgentActivityVariant {
    /// A framed card: a header with "Expand all / Collapse all" over the timeline.
    #[default]
    Card,
    /// No frame, to sit in a page or a message: a slim header and a closer timeline.
    Bare,
}

/// The sizes of an [`AIAgentActivity`], in px, as [`AIAgentActivity::metrics`] gets them: those of its variant.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct AIAgentActivityMetrics {
    /// The room at either side of the header.
    pub header_padding_x: f32,
    /// The room above and below the header.
    pub header_padding_y: f32,
    /// The least height of the header's line.
    pub header_min_height: f32,
    /// Between the title, the dot and the status.
    pub header_gap: f32,
    /// The size of the header's title and of the items'.
    pub title_size: f32,
    /// The height of a title's line.
    pub title_line_height: f32,
    /// The space after each character of the header's title, in em.
    pub title_tracking: f32,
    /// The room at either side of the timeline.
    pub list_padding_x: f32,
    /// The room above and below the timeline.
    pub list_padding_y: f32,
    /// The room above and below the text of an empty timeline, inside `list_padding_y` in
    /// [`AIAgentActivityVariant::Bare`].
    pub empty_padding_y: f32,
    /// The size of the text shown with no activities; its line is 4/3 as high.
    pub empty_text_size: f32,
    /// Between two items.
    pub item_gap: f32,
    /// Between an item's mark and its text.
    pub column_gap: f32,
    /// The box of an item's mark.
    pub indicator_box: f32,
    /// The circle of the mark.
    pub indicator_circle: f32,
    /// Where the line between two marks stands, from the left of the mark's box.
    pub line_left: f32,
    /// How far under its item the line reaches.
    pub line_overhang: f32,
    /// The room under an item's text.
    pub item_padding_bottom: f32,
    /// The room above the drawer of an open item.
    pub drawer_margin_top: f32,
}

/// The colors of an [`AIAgentActivity`], as [`AIAgentActivity::colors`] gets them.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct AIAgentActivityColors {
    /// The card's ground.
    pub background: Hsla,
    /// The card's edge.
    pub border: Hsla,
    /// The line under the card's header.
    pub header_border: Hsla,
    /// The header's title and "Running".
    pub title: Hsla,
    /// The status, descriptions, durations and the empty timeline's text.
    pub muted: Hsla,
    /// The dot after the header's title.
    pub separator: Hsla,
    /// The line between two marks.
    pub line: Hsla,
    /// An item's title, unless it is running.
    pub item_title: Hsla,
    /// An item's title under the pointer, and a running one's.
    pub item_title_hover: Hsla,
    /// The ground of the mark of a running, waiting or cancelled item.
    pub mark_background: Hsla,
    /// That mark's edge, when it is running.
    pub mark_border: Hsla,
    /// The ring around a running item's mark.
    pub running_ring: Hsla,
    /// The ✓.
    pub success: Hsla,
    /// The ✓'s ground.
    pub success_background: Hsla,
    /// The mark of an error.
    pub error: Hsla,
    /// That mark's ground.
    pub error_background: Hsla,
    /// The edge of a waiting or cancelled item's mark.
    pub cancelled_border: Hsla,
    /// The ▾ of an item with details.
    pub chevron: Hsla,
    /// The ▾ under the pointer.
    pub chevron_hover: Hsla,
}

/// A timeline of an AI agent's steps, with their status, duration and expandable details, under a header that tells
/// whether the agent is running.
///
/// ```no_run
/// use egpui::{AIAgentActivity, ActivityStatus, AgentActivityItemData};
/// # fn view() -> impl gpui::IntoElement {
/// AIAgentActivity::new("activity")
///     .activities([AgentActivityItemData::new("search", "Search tokens", ActivityStatus::Running)])
///     .is_running(true)
/// # }
/// ```
#[derive(IntoElement)]
pub struct AIAgentActivity {
    id: ElementId,
    activities: Vec<AgentActivityItemData>,
    is_running: bool,
    title: Option<SharedString>,
    agent_name: Option<SharedString>,
    accent_color: Option<Hsla>,
    default_expanded_ids: Vec<SharedString>,
    variant: AIAgentActivityVariant,
    expanded_ids: Option<Vec<SharedString>>,
    on_toggle: Option<ToggleHandler>,
    separator: bool,
    header_status: Option<AnyElement>,
    before_items: Option<AnyElement>,
    empty_text: SharedString,
    title_element: Option<ItemElement>,
    detail_element: Option<ItemElement>,
    spinner: Option<Spinner>,
    status_tooltip: Option<StatusTooltip>,
    animated: bool,
    focusable: bool,
    metrics: Option<MetricsEdit>,
    colors: Option<ColorsEdit>,
}

impl AIAgentActivity {
    /// An empty timeline. `id` tells it apart from the other elements of its parent.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            activities: Vec::new(),
            is_running: false,
            title: None,
            agent_name: None,
            accent_color: None,
            default_expanded_ids: Vec::new(),
            variant: AIAgentActivityVariant::default(),
            expanded_ids: None,
            on_toggle: None,
            separator: true,
            header_status: None,
            before_items: None,
            empty_text: "No activity recorded".into(),
            title_element: None,
            detail_element: None,
            spinner: None,
            status_tooltip: None,
            animated: true,
            focusable: true,
            metrics: None,
            colors: None,
        }
    }

    /// The steps, first to last (`activities`).
    pub fn activities(mut self, activities: impl IntoIterator<Item = AgentActivityItemData>) -> Self {
        self.activities = activities.into_iter().collect();
        self
    }

    /// Whether the header says "Running" instead of how many steps are done (`isRunning`).
    pub fn is_running(mut self, running: bool) -> Self {
        self.is_running = running;
        self
    }

    /// The header's title; without it, "Activity" (`title`).
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// The agent's name, after the title (`agentName`).
    pub fn agent_name(mut self, name: impl Into<SharedString>) -> Self {
        self.agent_name = Some(name.into());
        self
    }

    /// `accentColor`: kept without being drawn, as in EasyUI.
    pub fn accent_color(mut self, color: impl Into<Hsla>) -> Self {
        self.accent_color = Some(color.into());
        self
    }

    /// The steps whose details are open at first (`defaultExpandedIds`).
    pub fn default_expanded_ids<S: Into<SharedString>>(mut self, ids: impl IntoIterator<Item = S>) -> Self {
        self.default_expanded_ids = ids.into_iter().map(Into::into).collect();
        self
    }

    /// The look of the timeline.
    pub fn variant(mut self, variant: AIAgentActivityVariant) -> Self {
        self.variant = variant;
        self
    }

    /// The items open now, kept by you: a click only runs [`AIAgentActivity::on_toggle`], and so do "Expand all" and
    /// "Collapse all", once for each item they would change.
    pub fn expanded_ids<S: Into<SharedString>>(mut self, ids: impl IntoIterator<Item = S>) -> Self {
        self.expanded_ids = Some(ids.into_iter().map(Into::into).collect());
        self
    }

    /// Runs `handler` with the id of an item as it is opened or closed.
    pub fn on_toggle(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }

    /// Whether a dot stands between the header's title and its status (it does by default).
    pub fn separator(mut self, separator: bool) -> Self {
        self.separator = separator;
        self
    }

    /// The header's status, in place of "Running" or "X of Y completed".
    pub fn header_status(mut self, element: impl IntoElement) -> Self {
        self.header_status = Some(element.into_any_element());
        self
    }

    /// An element above the items: a line that shows the ones left out, for one.
    pub fn before_items(mut self, element: impl IntoElement) -> Self {
        self.before_items = Some(element.into_any_element());
        self
    }

    /// The text of a timeline with no activity.
    pub fn empty_text(mut self, text: impl Into<SharedString>) -> Self {
        self.empty_text = text.into();
        self
    }

    /// An item's title, drawn by you from its id; `None` draws the item's own.
    pub fn title_element(
        mut self,
        build: impl Fn(&SharedString, &mut Window, &mut App) -> Option<AnyElement> + 'static,
    ) -> Self {
        self.title_element = Some(Rc::new(build));
        self
    }

    /// What an open item shows, drawn by you from its id; `None` draws its details. An item opens only with
    /// [`AgentActivityItemData::details`] or metadata, so give it empty details.
    pub fn detail_element(
        mut self,
        build: impl Fn(&SharedString, &mut Window, &mut App) -> Option<AnyElement> + 'static,
    ) -> Self {
        self.detail_element = Some(Rc::new(build));
        self
    }

    /// What turns in the mark of a running item, in place of the ↻, from the item's id.
    pub fn spinner<E: IntoElement>(
        mut self,
        build: impl Fn(&SharedString, &mut Window, &mut App) -> E + 'static,
    ) -> Self {
        self.spinner = Some(Rc::new(move |id, window, cx| build(id, window, cx).into_any_element()));
        self
    }

    /// The tooltip of an item's mark, as GPUI's `tooltip` takes it.
    pub fn status_tooltip(
        mut self,
        build: impl Fn(ActivityStatus, &mut Window, &mut App) -> AnyView + 'static,
    ) -> Self {
        self.status_tooltip = Some(Rc::new(build));
        self
    }

    /// Whether items open and close with motion (they do by default). Without it, at once.
    pub fn animated(mut self, animated: bool) -> Self {
        self.animated = animated;
        self
    }

    /// Whether the rows of the items with details take the focus: by Tab, and by a click (`true` by default). Without
    /// it, the focus stays where it is. The header's controls are tab stops either way.
    pub fn focusable(mut self, focusable: bool) -> Self {
        self.focusable = focusable;
        self
    }

    /// Changes the sizes of the variant.
    pub fn metrics(mut self, edit: impl Fn(&mut AIAgentActivityMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }

    /// Changes the theme's colors of the timeline.
    pub fn colors(mut self, edit: impl Fn(&mut AIAgentActivityColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// The items drawn open, when the component's own are `own`.
    fn open_ids(&self, own: &HashSet<SharedString>) -> HashSet<SharedString> {
        match &self.expanded_ids {
            Some(ids) => ids.iter().cloned().collect(),
            None => own.clone(),
        }
    }

    fn resolved(&self, theme: &Theme) -> (AIAgentActivityMetrics, AIAgentActivityColors) {
        resolve(self.variant, self.metrics.as_ref(), self.colors.as_ref(), theme)
    }
}

/// The sizes and colors of `variant` under `theme`, with the edits of the builder's methods.
fn resolve(
    variant: AIAgentActivityVariant,
    edit_metrics: Option<&MetricsEdit>,
    edit_colors: Option<&ColorsEdit>,
    theme: &Theme,
) -> (AIAgentActivityMetrics, AIAgentActivityColors) {
    let bare = variant == AIAgentActivityVariant::Bare;
    let pick = |card: f32, slim: f32| if bare { slim } else { card };
    let mut metrics = AIAgentActivityMetrics {
        header_padding_x: pick(32., 0.),
        header_padding_y: pick(20., 8.),
        header_min_height: pick(0., 32.),
        header_gap: pick(12., 8.),
        title_size: pick(14., 13.),
        title_line_height: pick(20., 19.5),
        title_tracking: -0.025,
        list_padding_x: pick(32., 0.),
        list_padding_y: pick(28., 4.),
        empty_padding_y: pick(48., 24.),
        empty_text_size: 12.,
        item_gap: pick(8., 4.),
        column_gap: pick(16., 10.),
        indicator_box: pick(24., 20.),
        indicator_circle: pick(20., 18.),
        line_left: pick(11., 9.5),
        line_overhang: pick(20., 8.),
        item_padding_bottom: pick(20., 12.),
        drawer_margin_top: pick(12., 8.),
    };
    if let Some(edit) = edit_metrics {
        edit(&mut metrics);
    }
    let dark = theme.is_dark();
    let mut colors = AIAgentActivityColors {
        background: theme.surface.opacity(if dark { 0.25 } else { 0.5 }),
        border: theme.border.opacity(0.7),
        header_border: theme.border.opacity(0.6),
        title: theme.text_primary,
        muted: theme.text_secondary,
        separator: theme.border,
        line: theme.border.opacity(0.5),
        item_title: theme.text_primary.opacity(0.9),
        item_title_hover: theme.text_primary,
        mark_background: theme.surface,
        mark_border: theme.border,
        running_ring: hexa(EMERALD_500, 0.2),
        success: hex(if dark { EMERALD_400 } else { EMERALD_600 }),
        success_background: hexa(EMERALD_500, if dark { 0.15 } else { 0.1 }),
        error: hex(ROSE_500),
        error_background: hexa(ROSE_500, if dark { 0.2 } else { 0.1 }),
        cancelled_border: theme.border.opacity(0.8),
        chevron: theme.text_secondary.opacity(0.6),
        chevron_hover: theme.text_primary,
    };
    if let Some(edit) = edit_colors {
        edit(&mut colors);
    }
    (metrics, colors)
}

/// `SPRING_PHYSICS`
const SPRING: Spring = Spring::new(300., 32., 0.6);

/// What the header and every item are drawn with.
struct Look {
    bare: bool,
    animated: bool,
    focusable: bool,
    controlled: bool,
    metrics: AIAgentActivityMetrics,
    colors: AIAgentActivityColors,
}

type Expanded = gpui::Entity<HashSet<SharedString>>;

impl RenderOnce for AIAgentActivity {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = self.id.clone();
        let defaults = self.default_expanded_ids.clone();
        let expanded = window.use_keyed_state(key(&id, "expanded"), cx, |_, _| {
            defaults.into_iter().collect::<HashSet<_>>()
        });
        let _ = self.accent_color;
        let (metrics, colors) = self.resolved(&theme);
        let look = Look {
            bare: self.variant == AIAgentActivityVariant::Bare,
            animated: self.animated,
            focusable: self.focusable,
            controlled: self.expanded_ids.is_some(),
            metrics,
            colors,
        };
        let open = self.open_ids(expanded.read(cx));

        let status = self.header_status.take();
        let header = render_header(&self, status, &open, &expanded, &look, &theme, window, cx);
        let timeline = if self.activities.is_empty() {
            let text = div()
                .py(px(metrics.empty_padding_y))
                .text_center()
                .tw_text(metrics.empty_text_size, metrics.empty_text_size * 4. / 3.)
                .text_color(colors.muted)
                .child(self.empty_text.clone());
            if look.bare {
                div().py(px(metrics.list_padding_y)).child(text).into_any_element()
            } else {
                text.into_any_element()
            }
        } else {
            let last = self.activities.len() - 1;
            let mut items = Vec::with_capacity(self.activities.len());
            for (index, activity) in self.activities.iter().enumerate() {
                let is_expanded = open.contains(&activity.id);
                items.push(render_item(
                    &self,
                    activity,
                    index == last,
                    is_expanded,
                    &expanded,
                    &look,
                    &theme,
                    window,
                    cx,
                ));
            }
            div()
                .px(px(metrics.list_padding_x))
                .py(px(metrics.list_padding_y))
                .flex()
                .flex_col()
                .gap(px(metrics.item_gap))
                .children(self.before_items.take())
                .children(items)
                .into_any_element()
        };

        div()
            .id(id)
            .w_full()
            .font_family(theme.font_sans.clone())
            .line_height(relative(1.5))
            .text_color(theme.text_primary)
            .when(!look.bare, |card| {
                card.rounded(theme.rounded_2xl())
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.background)
                    .overflow_hidden()
            })
            .child(header)
            .child(timeline)
    }
}

#[allow(clippy::too_many_arguments)]
fn render_header(
    activity: &AIAgentActivity,
    custom_status: Option<AnyElement>,
    open: &HashSet<SharedString>,
    expanded: &Expanded,
    look: &Look,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let id = &activity.id;
    let (metrics, colors) = (look.metrics, look.colors);
    let completed = activity
        .activities
        .iter()
        .filter(|a| a.status == ActivityStatus::Success)
        .count();
    let all: Vec<SharedString> = activity.activities.iter().map(|a| a.id.clone()).collect();

    let mut name = div().flex().items_center().gap_2().min_w_0().child(
        div()
            .text_size(px(metrics.title_size))
            .line_height(px(metrics.title_line_height))
            .font_weight(FontWeight::MEDIUM)
            .text_color(colors.title)
            .truncate()
            .child(
                TrackedText::new(
                    activity.title.clone().unwrap_or_else(|| "Activity".into()),
                    metrics.title_tracking,
                )
                .truncate(),
            ),
    );
    if let Some(agent) = &activity.agent_name {
        name = name.child(
            div()
                .tw_text_xs()
                .text_color(colors.muted)
                .truncate()
                .child(TruncatedText::new(format!("— {agent}"))),
        );
    }

    let status = if let Some(status) = custom_status {
        div().child(status)
    } else if activity.is_running {
        div()
            .flex()
            .items_center()
            .gap_1p5()
            .text_color(colors.title)
            .child(pulse_dot(key(id, "pulse")))
            .child("Running")
    } else {
        div().child(format!("{completed} of {} completed", activity.activities.len()))
    };

    // `<button>`s: tab stops with the page's `:focus-visible` outline.
    let header = div()
        .flex()
        .items_center()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(metrics.header_gap))
                .min_w_0()
                .min_h(px(metrics.header_min_height))
                .child(name)
                .when(activity.separator, |left| {
                    left.child(div().size_1().flex_none().rounded_full().bg(colors.separator))
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .tw_text_xs()
                        .text_color(colors.muted)
                        .child(status),
                ),
        )
        .px(px(metrics.header_padding_x))
        .py(px(metrics.header_padding_y));
    if look.bare {
        return header.into_any_element();
    }

    let control = |name: &'static str, label: &'static str, window: &mut Window, cx: &mut App| {
        let (hovered, hover) = flag(window, cx, key(id, name));
        let light = motion::animate(
            window,
            cx,
            key(id, label),
            if hovered { 1. } else { 0. },
            Tween::TAILWIND,
        );
        let focus = keyed_focus(window, cx, indexed_key(id, name, 0), true);
        let ring = is_focus_visible(&focus, window, cx);
        div()
            .id(key(id, name))
            .relative()
            .py_1()
            .cursor_pointer()
            .track_focus(&focus)
            .when(ring, |control| {
                control.child(focus_visible(px(0.), theme.indicator_active))
            })
            .text_color(motion::mix_css(colors.muted, colors.title, light))
            .on_hover(move |hovered, _, cx| hover.set(*hovered, cx))
            .child(label)
    };
    // With the caller keeping the open items, each one the button would change is toggled.
    let set_all = |open_all: bool| {
        let (expanded, on_toggle, controlled) = (expanded.clone(), activity.on_toggle.clone(), look.controlled);
        let changed: Vec<SharedString> = all
            .iter()
            .filter(|id| open.contains(*id) != open_all)
            .cloned()
            .collect();
        let all = all.clone();
        move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
            if !controlled {
                expanded.update(cx, |open, cx| {
                    *open = if open_all {
                        all.iter().cloned().collect()
                    } else {
                        HashSet::new()
                    };
                    cx.notify();
                });
            }
            if let Some(on_toggle) = &on_toggle {
                for id in &changed {
                    on_toggle(id, window, cx);
                }
            }
        }
    };
    let expand_all = control("expand-all", "Expand all", window, cx).on_click(set_all(true));
    let collapse_all = control("collapse-all", "Collapse all", window, cx).on_click(set_all(false));

    header
        .border_b_1()
        .border_color(colors.header_border)
        .justify_between()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_3()
                .tw_text_xs()
                .text_color(colors.muted)
                .child(expand_all)
                .child(div().text_color(theme.border.opacity(0.8)).child("/"))
                .child(collapse_all),
        )
        .into_any_element()
}

/// A 6px emerald dot with Tailwind's `animate-pulse`: down to half opacity and back every 2s.
fn pulse_dot(id: ElementId) -> impl IntoElement {
    div()
        .size_1p5()
        .flex_none()
        .rounded_full()
        .bg(hex(EMERALD_500))
        .with_animation(id, Tween::new(2., Easing::Linear).animation().repeat(), |dot, t| {
            dot.opacity(pulse(t))
        })
}

/// `@keyframes pulse { 50% { opacity: .5 } }` with `cubic-bezier(0.4, 0, 0.6, 1)` in each half.
fn pulse(t: f32) -> f32 {
    motion::keyframes(&[1., 0.5, 1.], t, Easing::CubicBezier(0.4, 0., 0.6, 1.))
}

#[allow(clippy::too_many_arguments)]
fn render_item(
    owner: &AIAgentActivity,
    activity: &AgentActivityItemData,
    is_last: bool,
    is_expanded: bool,
    expanded: &Expanded,
    look: &Look,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> gpui::AnyElement {
    let (metrics, colors) = (look.metrics, look.colors);
    let item_id = ElementId::NamedChild(Arc::new(owner.id.clone()), activity.id.clone());
    let item_key = |name: &'static str| key(&item_id, name);
    let has_details = activity.has_details();
    let (hovered, hover) = flag(window, cx, item_key("hover"));
    let row_hover = hovered && has_details;
    let light = motion::animate(
        window,
        cx,
        item_key("light"),
        if row_hover { 1. } else { 0. },
        Tween::TAILWIND,
    );
    let turned = if is_expanded { 180. } else { 0. };
    let chevron_turn = if look.animated {
        motion::animate(window, cx, item_key("chevron"), turned, SPRING)
    } else {
        turned
    };
    // `role="button"` with `tabIndex={0}` when it has details: a tab stop with the page's `:focus-visible` outline.
    let focus = keyed_focus(window, cx, item_key("focus"), true);
    let ring = look.focusable && has_details && is_focus_visible(&focus, window, cx);

    let running = activity.status == ActivityStatus::Running;
    let title_color = if running {
        colors.item_title_hover
    } else {
        motion::mix_css(colors.item_title, colors.item_title_hover, light)
    };

    let mut meta = div()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .tw_text_xs()
        .tw_tabular_nums()
        .text_color(colors.muted);
    if let Some(duration) = &activity.duration {
        meta = meta.child(duration.clone());
    }
    if has_details {
        meta = meta.child(
            Icon::new(IconName::ChevronDown)
                .size(px(14.))
                .color(motion::mix_css(colors.chevron, colors.chevron_hover, light))
                .rotate(Radians(chevron_turn.to_radians())),
        );
    }

    let weight = if running {
        FontWeight::MEDIUM
    } else {
        FontWeight::NORMAL
    };
    let custom = owner
        .title_element
        .as_ref()
        .and_then(|build| build(&activity.id, window, cx));
    let title = div()
        .text_size(px(metrics.title_size))
        .line_height(px(metrics.title_line_height))
        .font_weight(weight)
        .text_color(title_color);
    let title = match custom {
        Some(custom) => title.min_w_0().flex_1().child(custom),
        None => title
            .truncate()
            .child(TrackedText::new(activity.title.clone(), -0.025).truncate()),
    };
    let mut row = div()
        .id(item_key("row"))
        .relative()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .when(owner.title_element.is_some(), |title| title.flex_1())
                        .child(title),
                )
                .child(meta),
        )
        .on_hover(move |hovered, _, cx| hover.set(*hovered, cx));
    if let Some(description) = &activity.description {
        row = row.child(
            div()
                .mt_1()
                .text_size(px(12.))
                .line_height(relative(1.625))
                .text_color(colors.muted)
                .child(description.clone()),
        );
    }
    if has_details {
        let toggle = {
            let expanded = expanded.clone();
            let item = activity.id.clone();
            let (on_toggle, controlled) = (owner.on_toggle.clone(), look.controlled);
            move |window: &mut Window, cx: &mut App| {
                if !controlled {
                    expanded.update(cx, |open, cx| {
                        if !open.remove(&item) {
                            open.insert(item.clone());
                        }
                        cx.notify();
                    });
                }
                if let Some(on_toggle) = &on_toggle {
                    on_toggle(&item, window, cx);
                }
            }
        };
        let on_key = toggle.clone();
        row = row
            .cursor_pointer()
            .when(look.focusable, |row| row.track_focus(&focus))
            // Enter and Space act on key down, as EasyUI's `onKeyDown` does, so the click GPUI sends on their key up
            // is left alone.
            .on_click(move |event, window, cx| {
                if !event.is_keyboard() {
                    toggle(window, cx)
                }
            })
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") && !event.keystroke.modifiers.modified() {
                    on_key(window, cx);
                    cx.stop_propagation();
                }
            })
            .when(ring, |row| row.child(focus_visible(px(0.), theme.indicator_active)));
    }

    let mut body = div().flex_1().min_w_0().pb(px(metrics.item_padding_bottom)).child(row);
    let open = has_details && is_expanded;
    let drawer = if look.animated {
        // `<AnimatePresence initial={false}>`: an item open as it is first drawn is drawn open at once.
        motion::presence_with_initial(window, cx, item_key("drawer"), open, false, SPRING)
    } else {
        open.then_some(1.)
    };
    if let Some(progress) = drawer {
        let custom = owner
            .detail_element
            .as_ref()
            .and_then(|build| build(&activity.id, window, cx));
        body = body.child(render_drawer(
            &item_key("drawer-size"),
            activity,
            custom,
            progress,
            look,
            theme,
            window,
            cx,
        ));
    }

    let mut item = div().relative().flex().items_start().gap(px(metrics.column_gap));
    if !is_last {
        item = item.child(
            div()
                .absolute()
                .left(px(metrics.line_left))
                .top_6()
                .bottom(px(-metrics.line_overhang))
                .w(px(1.))
                .bg(colors.line),
        );
    }
    let spinner = owner
        .spinner
        .as_ref()
        .filter(|_| running)
        .map(|build| build(&activity.id, window, cx));
    let mark = div()
        .relative()
        .size(px(metrics.indicator_box))
        .flex_none()
        .mt_0p5()
        .flex()
        .items_center()
        .justify_center()
        .child(indicator(
            &item_key("spin"),
            activity.status,
            spinner,
            look.metrics.indicator_circle,
            look.colors,
            theme,
        ));
    let mark = match &owner.status_tooltip {
        Some(build) => {
            let (build, status) = (build.clone(), activity.status);
            mark.id(item_key("mark"))
                .tooltip(move |window, cx| build(status, window, cx))
                .into_any_element()
        }
        None => mark.into_any_element(),
    };
    item.child(mark).child(body).into_any_element()
}

/// The round mark of a status, as an item of an [`AIAgentActivity`] shows it, to draw on its own.
///
/// ```no_run
/// use egpui::{AIAgentActivityVariant, ActivityStatus, AgentActivityIndicator};
///
/// # fn view() -> impl gpui::IntoElement {
/// AgentActivityIndicator::new("call-1", ActivityStatus::Running).variant(AIAgentActivityVariant::Bare)
/// # }
/// ```
#[derive(IntoElement)]
pub struct AgentActivityIndicator {
    id: ElementId,
    status: ActivityStatus,
    variant: AIAgentActivityVariant,
    spinner: Option<AnyElement>,
    metrics: Option<MetricsEdit>,
    colors: Option<ColorsEdit>,
}

impl AgentActivityIndicator {
    /// The mark of `status`. `id` tells it apart from the other elements of its parent.
    pub fn new(id: impl Into<ElementId>, status: ActivityStatus) -> Self {
        Self {
            id: id.into(),
            status,
            variant: AIAgentActivityVariant::default(),
            spinner: None,
            metrics: None,
            colors: None,
        }
    }

    /// The size of a card's mark (20px, the default) or of a bare timeline's (18px).
    pub fn variant(mut self, variant: AIAgentActivityVariant) -> Self {
        self.variant = variant;
        self
    }

    /// What turns in a running mark, in place of the ↻.
    pub fn spinner(mut self, element: impl IntoElement) -> Self {
        self.spinner = Some(element.into_any_element());
        self
    }

    /// Changes the variant's sizes, as [`AIAgentActivity::metrics`] does; the mark uses
    /// [`AIAgentActivityMetrics::indicator_circle`].
    pub fn metrics(mut self, edit: impl Fn(&mut AIAgentActivityMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }

    /// Changes the theme's colors, as [`AIAgentActivity::colors`] does.
    pub fn colors(mut self, edit: impl Fn(&mut AIAgentActivityColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }
}

impl RenderOnce for AgentActivityIndicator {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (metrics, colors) = resolve(self.variant, self.metrics.as_ref(), self.colors.as_ref(), &theme);
        indicator(
            &self.id,
            self.status,
            self.spinner,
            metrics.indicator_circle,
            colors,
            &theme,
        )
    }
}

fn indicator(
    id: &ElementId,
    status: ActivityStatus,
    spinner: Option<AnyElement>,
    size: f32,
    colors: AIAgentActivityColors,
    theme: &Theme,
) -> impl IntoElement + use<> {
    let ring = div()
        .size(px(size))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center();
    match status {
        ActivityStatus::Running => ring
            .relative()
            .bg(colors.mark_background)
            .border_1()
            .border_color(colors.mark_border)
            // `ring-2 ring-emerald-500/20`
            .child(outline_with_border(px(size / 2.), 1., 2., 0., colors.running_ring))
            .child(match spinner {
                Some(spinner) => spinner,
                None => Icon::new(IconName::RotateCw)
                    .size(px(12.))
                    .color(colors.title)
                    .with_animation(
                        id.clone(),
                        Animation::new(std::time::Duration::from_secs(1)).repeat(),
                        |icon, t| icon.rotate(Radians(t * std::f32::consts::TAU)),
                    )
                    .into_any_element(),
            }),
        ActivityStatus::Success => ring.bg(colors.success_background).child(
            Icon::new(IconName::Check)
                .size(px(12.))
                .stroke_width(2.5)
                .color(colors.success),
        ),
        ActivityStatus::Error => ring
            .bg(colors.error_background)
            .child(Icon::new(IconName::CircleAlert).size(px(14.)).color(colors.error)),
        ActivityStatus::Cancelled => ring
            .bg(colors.mark_background)
            .border_1()
            .border_color(colors.cancelled_border)
            .child(Icon::new(IconName::Pause).size(px(12.)).color(colors.muted)),
        _ => ring
            .bg(colors.mark_background)
            .border_1()
            .border_color(colors.cancelled_border)
            .child(div().size_1p5().rounded_full().bg(theme.border)),
    }
}

/// The opened details, `progress` of the way between closed (0) and open (1).
#[allow(clippy::too_many_arguments)]
fn render_drawer(
    size_key: &ElementId,
    activity: &AgentActivityItemData,
    custom: Option<AnyElement>,
    progress: f32,
    look: &Look,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let (bounds, probe) = measure(window, cx, size_key.clone());
    let content_h = bounds.map_or(0., |b| f32::from(b.size.height));
    // `height` runs from 0 to `auto`, but the box keeps its 12px of top padding (`box-sizing: border-box`).
    // A card's drawer has a line at its left and room above its content; a bare one is the content alone.
    let top = if look.bare { 0. } else { 12. };
    let height = motion::lerp(0., top + content_h, progress).max(top);

    let raised = theme.surface_raised.opacity(if theme.is_dark() { 0.2 } else { 0.5 });
    let section = |label: SharedString, body: gpui::AnyElement| {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_size(px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_secondary)
                    .child(label),
            )
            .child(body)
    };
    let boxed = |text_color: Hsla| {
        div()
            .p_3()
            .rounded(theme.rounded_lg())
            .bg(raised)
            .border_1()
            .border_color(theme.border.opacity(0.4))
            .text_color(text_color)
            .text_size(px(12.))
            .line_height(relative(1.625))
    };

    let mut content = div().relative().flex().flex_col().gap_3().child(probe);
    let details = if custom.is_some() {
        AgentActivityDetails::default()
    } else {
        activity.details.clone().unwrap_or_default()
    };
    if let Some(input) = details.input.filter(ActivityValue::is_given) {
        content = content.child(section(
            "Parameters".into(),
            boxed(theme.text_primary).child(input.shown()).into_any_element(),
        ));
    }
    if let Some(code) = details.code_snippet.filter(|code| !code.is_empty()) {
        let label = details
            .language
            .filter(|language| !language.is_empty())
            .unwrap_or_else(|| "Code".into());
        content = content.child(section(
            label,
            boxed(theme.text_primary)
                .id(indexed_key(size_key, "code", 0))
                .overflow_x_scroll()
                .whitespace_nowrap()
                .child(code)
                .into_any_element(),
        ));
    }
    if let Some(output) = details.output.filter(ActivityValue::is_given) {
        content = content.child(section(
            "Output Result".into(),
            boxed(theme.text_secondary).child(output.shown()).into_any_element(),
        ));
    }
    let metadata = activity.metadata.clone().filter(|_| custom.is_none());
    content = content.children(custom);
    if let Some(metadata) = metadata.filter(|m| !m.is_empty()) {
        content = content.child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .pt_1()
                .tw_text_xs()
                .text_color(theme.text_secondary)
                .children(metadata.into_iter().map(|(name, value)| {
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .px_2()
                        .py_0p5()
                        .rounded(theme.rounded_md())
                        .bg(theme.surface_raised.opacity(0.5))
                        .border_1()
                        .border_color(theme.border.opacity(0.4))
                        .text_size(px(11.))
                        .child(div().text_color(theme.text_secondary).child(format!("{name}:")))
                        .child(
                            div()
                                .text_color(theme.text_primary)
                                .font_weight(FontWeight::MEDIUM)
                                .child(value),
                        )
                })),
        );
    }

    div()
        .mt(px(look.metrics.drawer_margin_top))
        .when(!look.bare, |drawer| {
            drawer
                .pt_3()
                .pl(px(14.))
                .border_l_1()
                .border_color(look.colors.header_border)
        })
        .h(px(height))
        .overflow_hidden()
        .opacity(progress.clamp(0., 1.))
        .font_family(theme.font_sans.clone())
        .tw_text_xs()
        .child(content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn objects_show_as_collapsed_json() {
        let value = JsonValue::object([
            ("status", JsonValue::from("Verified")),
            ("steps", 5.into()),
            ("ok", false.into()),
            ("list", JsonValue::Array(vec![1.into(), 0.5.into()])),
            ("empty", JsonValue::object(Vec::<(&str, JsonValue)>::new())),
        ]);
        assert_eq!(
            value.shown(),
            r#"{ "status": "Verified", "steps": 5, "ok": false, "list": [ 1, 0.5 ], "empty": {} }"#
        );
        assert_eq!(JsonValue::from("a \"q\"").shown(), r#""a \"q\"""#);
    }

    #[test]
    fn text_collapses_its_whitespace() {
        assert_eq!(ActivityValue::from("  a\n  b ").shown(), "a b");
        assert!(!ActivityValue::from("").is_given());
    }

    #[test]
    fn pulse_dims_to_half_at_the_middle() {
        assert_eq!(pulse(0.), 1.);
        assert!((pulse(0.5) - 0.5).abs() < 1e-4);
        assert!((pulse(1.) - 1.).abs() < 1e-4);
    }

    #[test]
    fn the_callers_open_items_win_over_the_components_own() {
        let own: HashSet<SharedString> = ["a".into()].into_iter().collect();
        assert_eq!(AIAgentActivity::new("a").open_ids(&own), own);
        let kept = AIAgentActivity::new("a").expanded_ids(["b"]).open_ids(&own);
        assert_eq!(kept.into_iter().collect::<Vec<_>>(), ["b"]);
    }

    #[test]
    fn sizes_and_colors_start_from_the_variant_and_take_the_callers() {
        let theme = Theme::dark();
        let (card, colors) = AIAgentActivity::new("a").resolved(&theme);
        assert_eq!(
            (card.header_padding_x, card.indicator_box, card.column_gap),
            (32., 24., 16.)
        );
        assert_eq!((card.line_left, card.line_overhang), (11., 20.));
        assert_eq!(colors.error, hex(ROSE_500));
        let (bare, colors) = AIAgentActivity::new("a")
            .variant(AIAgentActivityVariant::Bare)
            .metrics(|metrics| metrics.title_size = 15.)
            .colors(|colors| colors.line = gpui::red())
            .resolved(&theme);
        assert_eq!(
            (bare.header_padding_x, bare.indicator_box, bare.title_size),
            (0., 20., 15.)
        );
        assert_eq!(colors.line, gpui::red());
    }

    #[test]
    fn the_title_and_the_empty_text_are_easyuis_until_changed() {
        let theme = crate::theme::Theme::dark();
        for variant in [super::AIAgentActivityVariant::Card, super::AIAgentActivityVariant::Bare] {
            let (metrics, _) = super::resolve(variant, None, None, &theme);
            assert_eq!((metrics.title_tracking, metrics.empty_text_size), (-0.025, 12.));
        }
        let edit: super::MetricsEdit = Box::new(|metrics| {
            metrics.title_tracking = 0.;
            metrics.empty_text_size = 13.;
        });
        let (metrics, _) = super::resolve(super::AIAgentActivityVariant::Bare, Some(&edit), None, &theme);
        assert_eq!((metrics.title_tracking, metrics.empty_text_size), (0., 13.));
    }

    #[gpui::test]
    fn a_row_takes_the_focus_only_when_it_may(cx: &mut gpui::TestAppContext) {
        use gpui::{IntoElement, Modifiers, point, px};

        for focusable in [true, false] {
            let toggled = std::rc::Rc::new(std::cell::Cell::new(0));
            let (_, mut cx) = cx.add_window_view({
                let toggled = toggled.clone();
                move |_, _| crate::focus::Holder {
                    draw: std::rc::Rc::new(move || {
                        let toggled = toggled.clone();
                        let item = super::AgentActivityItemData::new("a", "Read", super::ActivityStatus::Success)
                            .details(super::AgentActivityDetails::new().input("x"));
                        super::AIAgentActivity::new("t")
                            .activities([item])
                            .focusable(focusable)
                            .on_toggle(move |_, _, _| toggled.set(toggled.get() + 1))
                            .into_any_element()
                    }),
                    keys: Default::default(),
                }
            });
            let cx = &mut cx;
            cx.run_until_parked_with_frame();
            // Down the middle until the press lands on the item's row.
            let mut y = 40.;
            while toggled.get() == 0 && y < 300. {
                cx.update(|window, cx| window.blur(cx));
                cx.simulate_click(point(px(200.), px(y)), Modifiers::default());
                y += 8.;
            }
            assert_eq!(toggled.get(), 1);
            assert_eq!(cx.update(|window, cx| window.focused(cx).is_some()), focusable);
        }
    }
}
