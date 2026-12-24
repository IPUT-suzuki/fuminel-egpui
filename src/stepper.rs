//! EasyUI's Stepper (<https://easyui.site/components/stepper>), with its `StepPanels`.
//!
//! ## EasyUI との違い
//!
//! - 今の段の輪が段の間を動く `layoutId` は、丸の位置を毎フレーム測り、輪の位置と大きさを spring で動かす。
//! - 段の間の線が伸びる `scaleX`・`scaleY` は、線の幅・高さの割合を動かす。
//! - 済んだ段の✓（svg の `pathLength`）は、`canvas` に 2 本の角の丸い帯として、伸ばしながら描く。
//! - 横の向きで今の段のほかの名前を隠す `hidden sm:flex` は、ウィンドウの幅が 640px 未満のときに隠す。
//! - `aria-*`・`sr-only` の文と `className` は無い。

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, FontWeight, Hsla, IntoElement, ParentElement, Pixels, Point, RenderOnce, SharedString,
    Styled, Window, canvas, div, point, prelude::*, px, relative, rgb,
};

use crate::focus::{self, keyed_focus};
use crate::icon::{Icon, IconName};
use crate::layout::{animate_bounds, auto_height, slot_probe, use_slots};
use crate::motion::{self, Easing, Spring, Tween};
use crate::nav_layout::{capsule, key, key_n, presence_wait_from, ring};
use crate::tailwind::TailwindText;
use crate::tailwind::{
    BREAKPOINT_SM, NEUTRAL_100, NEUTRAL_200, NEUTRAL_300, NEUTRAL_400, NEUTRAL_500, NEUTRAL_600, NEUTRAL_700,
    NEUTRAL_800, NEUTRAL_900, WHITE,
};
use crate::theme::{ActiveTheme, Theme};
use crate::truncate::TruncatedText;

const SPRING: Spring = Spring::new(420., 34., 0.8);
const EASE: Easing = Easing::CubicBezier(0.32, 0.72, 0., 1.);
const FILL: Tween = Tween::new(0.35, EASE);
/// The chevron of a step that opens turning over.
const CHEVRON: Tween = Tween::new(0.2, Easing::EASE_IN_OUT);

type Build = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement + 'static>;
type MetricsEdit = Box<dyn Fn(&mut StepperMetrics)>;
type ColorsEdit = Box<dyn Fn(&mut StepperColors)>;

/// The sizes of a [`Stepper`], in px, as [`Stepper::metrics`] gets them. Most are those of a vertical one.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct StepperMetrics {
    /// Between a vertical step and the next.
    pub step_gap: f32,
    /// The size of a title.
    pub title_size: f32,
    /// The height of a title's line.
    pub title_line_height: f32,
    /// The room above a title.
    pub title_padding_top: f32,
    /// Whether a title too long for its line is cut with an ellipsis rather than wrapped.
    pub truncate_title: bool,
    /// Whether the words of a vertical step take the row's whole width, so that what
    /// [`Step::description_element`] draws can be as wide. A step that opens does so either way.
    pub fill_label: bool,
    /// The size of the number in a step's circle.
    pub number_size: f32,
    /// How far in the content of an open step is.
    pub content_indent: f32,
    /// The room above the content of an open step.
    pub content_padding_top: f32,
}

impl Default for StepperMetrics {
    fn default() -> Self {
        Self {
            step_gap: 28.,
            title_size: 14.,
            title_line_height: 20.,
            title_padding_top: 0.,
            truncate_title: true,
            fill_label: false,
            number_size: 12.,
            content_indent: 40.,
            content_padding_top: 8.,
        }
    }
}

/// The colors of a [`Stepper`], as [`Stepper::colors`] gets them.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct StepperColors {
    /// The ring that travels to the current step.
    pub ring: Hsla,
    /// A completed step's circle: its edge.
    pub complete_border: Hsla,
    /// A completed step's circle: its ground.
    pub complete_background: Hsla,
    /// A completed step's check.
    pub complete_text: Hsla,
    /// The current step's circle: its edge.
    pub current_border: Hsla,
    /// The current step's circle: its ground.
    pub current_background: Hsla,
    /// The current step's number.
    pub current_text: Hsla,
    /// An upcoming step's circle: its edge.
    pub upcoming_border: Hsla,
    /// An upcoming step's circle: its ground.
    pub upcoming_background: Hsla,
    /// An upcoming step's number.
    pub upcoming_text: Hsla,
    /// The title of a step reached.
    pub title: Hsla,
    /// The title of an upcoming step.
    pub title_upcoming: Hsla,
    /// A step's description.
    pub description: Hsla,
    /// The line between two steps.
    pub line: Hsla,
    /// The part of the line that the completed steps fill.
    pub line_fill: Hsla,
    /// The ▾ of a step that opens.
    pub chevron: Hsla,
}

impl StepperColors {
    fn of(theme: &Theme) -> Self {
        let dark = theme.is_dark();
        let pick = |light: u32, night: u32| hsla(if dark { night } else { light });
        Self {
            ring: pick(NEUTRAL_300, NEUTRAL_700),
            complete_border: pick(NEUTRAL_900, WHITE),
            complete_background: pick(NEUTRAL_900, WHITE),
            complete_text: pick(WHITE, NEUTRAL_900),
            current_border: pick(NEUTRAL_900, WHITE),
            current_background: pick(NEUTRAL_900, WHITE).alpha(0.),
            current_text: pick(NEUTRAL_900, WHITE),
            upcoming_border: pick(NEUTRAL_200, NEUTRAL_800),
            upcoming_background: pick(NEUTRAL_200, NEUTRAL_800).alpha(0.),
            upcoming_text: pick(NEUTRAL_400, NEUTRAL_500),
            title: pick(NEUTRAL_900, NEUTRAL_100),
            title_upcoming: pick(NEUTRAL_400, NEUTRAL_500),
            description: pick(NEUTRAL_400, NEUTRAL_500),
            line: pick(NEUTRAL_200, NEUTRAL_800),
            line_fill: pick(NEUTRAL_900, WHITE),
            chevron: pick(NEUTRAL_400, NEUTRAL_500),
        }
    }

    /// The edge, ground and text of the circle of a step in `state`.
    fn circle(&self, state: StepState) -> (Hsla, Hsla, Hsla) {
        match state {
            StepState::Complete => (self.complete_border, self.complete_background, self.complete_text),
            StepState::Current => (self.current_border, self.current_background, self.current_text),
            StepState::Upcoming => (self.upcoming_border, self.upcoming_background, self.upcoming_text),
        }
    }
}

/// A step of a [`Stepper`].
#[derive(Clone)]
pub struct Step {
    title: SharedString,
    description: Option<SharedString>,
    element: Option<Build>,
    content: Option<(bool, Build)>,
    state: Option<StepState>,
}

impl Step {
    /// A step titled `title`.
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            description: None,
            element: None,
            content: None,
            state: None,
        }
    }

    /// Where the step stands, in place of what [`Stepper::current`] gives it: for steps that are not done in order.
    /// The ring is around the first step that is [`StepState::Current`], and nowhere when none is.
    pub fn state(mut self, state: StepState) -> Self {
        self.state = Some(state);
        self
    }

    /// A line under the title.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// An element of yours under the title, after the description. `build` runs each time the stepper is drawn.
    pub fn description_element<E: IntoElement>(mut self, build: impl Fn(&mut Window, &mut App) -> E + 'static) -> Self {
        self.element = Some(Rc::new(move |window, cx| build(window, cx).into_any_element()));
        self
    }

    /// Makes a vertical step one that opens: a ▾ at its end, and under it what `build` draws while `open`. A click on
    /// the step, or Enter or Space on it, runs [`Stepper::on_toggle`]; you keep whether it is open.
    pub fn content<E: IntoElement>(mut self, open: bool, build: impl Fn(&mut Window, &mut App) -> E + 'static) -> Self {
        self.content = Some((open, Rc::new(move |window, cx| build(window, cx).into_any_element())));
        self
    }
}

/// Which way a [`Stepper`] lays out its steps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum StepperOrientation {
    /// In a row, joined by lines.
    #[default]
    Horizontal,
    /// In a column, joined by a line down the left.
    Vertical,
}

type StepHandler = Rc<dyn Fn(&usize, &mut Window, &mut App) + 'static>;

/// Numbered steps joined by lines that fill as they are done, with a ring gliding to the current one.
///
/// ```no_run
/// use egpui::{Step, Stepper};
/// # fn view(current: usize) -> impl gpui::IntoElement {
/// Stepper::new("steps")
///     .steps([Step::new("Account"), Step::new("Workspace"), Step::new("Launch")])
///     .current(current)
///     .on_step_change(|index, _, _| println!("back to {index}"))
/// # }
/// ```
#[derive(IntoElement)]
pub struct Stepper {
    id: ElementId,
    steps: Vec<Step>,
    current: usize,
    on_step_change: Option<StepHandler>,
    orientation: StepperOrientation,
    on_toggle: Option<StepHandler>,
    animated: bool,
    focusable: bool,
    metrics: Option<MetricsEdit>,
    colors: Option<ColorsEdit>,
}

impl Stepper {
    /// No steps yet, the first one current. `id` tells it apart from the other elements of its parent.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            steps: Vec::new(),
            current: 0,
            on_step_change: None,
            orientation: StepperOrientation::default(),
            on_toggle: None,
            animated: true,
            focusable: true,
            metrics: None,
            colors: None,
        }
    }

    /// The steps.
    pub fn steps(mut self, steps: impl IntoIterator<Item = Step>) -> Self {
        self.steps = steps.into_iter().collect();
        self
    }

    /// The index (from 0) of the current step: those before it are done.
    pub fn current(mut self, current: usize) -> Self {
        self.current = current;
        self
    }

    /// Makes the steps done clickable, to go back to them: runs `handler` with the index clicked.
    pub fn on_step_change(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_step_change = Some(Rc::new(handler));
        self
    }

    /// Which way the steps are laid out.
    pub fn orientation(mut self, orientation: StepperOrientation) -> Self {
        self.orientation = orientation;
        self
    }

    /// Runs `handler` with the index of a step of [`Step::content`] as it is pressed.
    pub fn on_toggle(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }

    /// Whether the stepper moves from one look to the next (it does by default). Without it, every change is at once.
    pub fn animated(mut self, animated: bool) -> Self {
        self.animated = animated;
        self
    }

    /// Whether the rows that are pressed, done steps and steps that open, take the focus: by Tab, and by a click
    /// (`true` by default). Without it, the focus stays where it is.
    pub fn focusable(mut self, focusable: bool) -> Self {
        self.focusable = focusable;
        self
    }

    /// Changes the stepper's sizes.
    pub fn metrics(mut self, edit: impl Fn(&mut StepperMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }

    /// Changes the theme's colors of the stepper.
    pub fn colors(mut self, edit: impl Fn(&mut StepperColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    fn resolved(&self, theme: &Theme) -> (StepperMetrics, StepperColors) {
        let mut metrics = StepperMetrics::default();
        if let Some(edit) = &self.metrics {
            edit(&mut metrics);
        }
        let mut colors = StepperColors::of(theme);
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        (metrics, colors)
    }
}

/// Where a step of a [`Stepper`] stands, as [`Step::state`] takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum StepState {
    /// Done: a check, and its line filled.
    Complete,
    /// Under way: the ring is around it.
    Current,
    /// Not started.
    Upcoming,
}

impl StepState {
    /// A step's own state, or the one its place gives it before, at or after `current`.
    fn of(own: Option<StepState>, index: usize, current: usize) -> StepState {
        own.unwrap_or(match index.cmp(&current) {
            std::cmp::Ordering::Less => StepState::Complete,
            std::cmp::Ordering::Equal => StepState::Current,
            std::cmp::Ordering::Greater => StepState::Upcoming,
        })
    }
}

fn hsla(color: u32) -> Hsla {
    rgb(color).into()
}

/// The check of a step done (`M5 12.5l4.5 4.5L19 7.5` in a 24-unit box, stroke 3), drawn `progress` of its length.
fn paint_check(origin: Point<Pixels>, side: f32, progress: f32, color: Hsla, window: &mut Window) {
    let unit = side / 24.;
    let at = |x: f32, y: f32| (x * unit, y * unit);
    let points = [at(5., 12.5), at(9.5, 17.), at(19., 7.5)];
    let lengths: Vec<f32> = points
        .windows(2)
        .map(|pair| ((pair[1].0 - pair[0].0).powi(2) + (pair[1].1 - pair[0].1).powi(2)).sqrt())
        .collect();
    let mut left = lengths.iter().sum::<f32>() * progress.clamp(0., 1.);
    for (pair, length) in points.windows(2).zip(&lengths) {
        if left <= 0. {
            break;
        }
        let drawn = left.min(*length);
        left -= drawn;
        let (dx, dy) = ((pair[1].0 - pair[0].0) / length, (pair[1].1 - pair[0].1) / length);
        let middle = point(
            origin.x + px(pair[0].0 + dx * drawn / 2.),
            origin.y + px(pair[0].1 + dy * drawn / 2.),
        );
        // A capsule `stroke` long covers `drawn` of the line with its round caps, as `stroke-linecap: round` does.
        let stroke = 3. * unit;
        if let Some(path) = capsule(middle, drawn + stroke, stroke, dy.atan2(dx)) {
            window.paint_path(path, color);
        }
    }
}

// The slot the list is measured in; the steps' circles are measured in the slots of their indices.
const LIST: usize = usize::MAX;

/// `target` moved by `transition`, or `target` itself without `animated`.
fn moved(
    animated: bool,
    window: &mut Window,
    cx: &mut App,
    key: ElementId,
    target: f32,
    transition: impl Into<motion::Transition>,
) -> f32 {
    if animated {
        motion::animate(window, cx, key, target, transition)
    } else {
        target
    }
}

impl RenderOnce for Stepper {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let dark = cx.theme().is_dark();
        let (metrics, palette) = self.resolved(cx.theme());
        let animated = self.animated;
        let radius_lg = cx.theme().rounded_lg();
        let indicator_active = cx.theme().indicator_active;
        let pick = |light: u32, dark_color: u32| hsla(if dark { dark_color } else { light });
        let id = self.id;
        let vertical = self.orientation == StepperOrientation::Vertical;
        let count = self.steps.len();
        let current = self.current;
        let wide = window.viewport_size().width >= BREAKPOINT_SM;
        let measured = use_slots(window, cx, key(&id, "bounds"));
        // The checks of the steps already done when first drawn are not drawn again.
        let ready_state = window.use_keyed_state(key(&id, "ready"), cx, |_, _| false);
        let ready = *ready_state.read(cx);
        ready_state.update(cx, |ready, _| *ready = true);

        let mut list = div()
            .relative()
            .flex()
            .when(vertical, |list| list.flex_col())
            .when(!vertical, |list| list.w_full().items_center())
            .child(slot_probe(&measured, LIST));

        let states: Vec<StepState> = self
            .steps
            .iter()
            .enumerate()
            .map(|(index, step)| StepState::of(step.state, index, current))
            .collect();
        let under_way = states.iter().position(|state| *state == StepState::Current);

        // The ring around the current step, drawn first so the steps are drawn over it.
        if let Some(target) = under_way.and_then(|at| measured.read(cx).relative(at, LIST)) {
            let ring = gpui::Bounds {
                origin: target.origin - point(px(5.), px(5.)),
                size: target.size + gpui::size(px(10.), px(10.)),
            };
            let bounds = if animated {
                animate_bounds(window, cx, &key(&id, "ring"), ring, SPRING)
            } else {
                ring
            };
            list = list.child(
                div()
                    .absolute()
                    .left(bounds.origin.x)
                    .top(bounds.origin.y)
                    .w(bounds.size.width)
                    .h(bounds.size.height)
                    .rounded_full()
                    .border_1()
                    .border_color(palette.ring),
            );
        }

        for (index, step) in self.steps.into_iter().enumerate() {
            let state = states[index];
            let colors = Tween::tailwind(0.3);
            // `transition-colors duration-300`.
            let color = |name: &str, target: Hsla, window: &mut Window, cx: &mut App| {
                if !animated {
                    return target;
                }
                motion::transition_color(window, cx, key_n(&id, name, index), target, colors)
            };
            let (border, bg, text) = palette.circle(state);
            let border = color("border", border, window, cx);
            let bg = color("bg", bg, window, cx);
            let text = color("text", text, window, cx);
            let title_color = color(
                "title",
                if state == StepState::Upcoming {
                    palette.title_upcoming
                } else {
                    palette.title
                },
                window,
                cx,
            );

            let check = (state == StepState::Complete).then(|| {
                if !animated {
                    return 1.;
                }
                motion::animate_from(
                    window,
                    cx,
                    key_n(&id, "check", index),
                    if ready { 0. } else { 1. },
                    1.,
                    motion::Transition::from(Tween::new(0.3, Easing::EASE_OUT)).delay(0.08),
                )
            });
            let indicator = div()
                .relative()
                .flex()
                .flex_none()
                .size_7()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_1()
                .border_color(border)
                .bg(bg)
                .text_size(px(metrics.number_size))
                .line_height(px(metrics.number_size * 4. / 3.))
                .font_weight(FontWeight::MEDIUM)
                .tw_tabular_nums()
                .text_color(text)
                .child(slot_probe(&measured, index))
                .child(match check {
                    Some(progress) => canvas(
                        |_, _, _| {},
                        move |bounds, _, window, _| paint_check(bounds.origin, 14., progress, text, window),
                    )
                    .size(px(14.))
                    .into_any_element(),
                    None => (index + 1).to_string().into_any_element(),
                });

            let opens = step.content.filter(|_| vertical);
            let group = SharedString::from(format!("stepper-{id}-row-{index}"));
            let described = step.element.as_ref().map(|build| build(window, cx));
            let fills = opens.is_some() || (vertical && metrics.fill_label);
            let label = (vertical || state == StepState::Current || wide).then(|| {
                let title = div()
                    .text_size(px(metrics.title_size))
                    .line_height(px(metrics.title_line_height))
                    .text_color(title_color)
                    .when(state != StepState::Upcoming, |title| {
                        title.font_weight(FontWeight::MEDIUM)
                    });
                let words = if metrics.truncate_title {
                    TruncatedText::new(step.title.clone()).into_any_element()
                } else {
                    step.title.clone().into_any_element()
                };
                // A step that opens underlines its title under the pointer.
                let words = div()
                    .when(metrics.truncate_title, |words| words.truncate())
                    .when(opens.is_some(), |words| {
                        words.group_hover(group.clone(), |style| style.underline())
                    })
                    .child(words);
                div()
                    .flex()
                    .min_w_0()
                    .flex_col()
                    .pt(px(metrics.title_padding_top))
                    .when(fills, |label| label.flex_1())
                    .child(title.child(words))
                    .children(step.description.clone().map(|description| {
                        div()
                            .truncate()
                            .tw_text_xs()
                            .text_color(palette.description)
                            .child(TruncatedText::new(description))
                    }))
                    .children(described)
            });

            let clickable = self.on_step_change.is_some() && state == StepState::Complete;
            // A step that opens is pressed to open, whatever its state.
            let pressed = match &opens {
                Some(_) => self.on_toggle.clone(),
                None => self.on_step_change.clone().filter(|_| clickable),
            };
            // A done step is a `<button>`, a tab stop, with `outline-none focus-visible:ring-2
            // focus-visible:ring-neutral-400/50 dark:focus-visible:ring-neutral-600/60` and `index.css`'s outline.
            let focus = keyed_focus(window, cx, key_n(&id, "row-focus", index), true);
            let focusable = self.focusable;
            let focus_visible = focusable && pressed.is_some() && focus::is_focus_visible(&focus, window, cx);
            let chevron = opens.as_ref().map(|(open, _)| {
                let turn = moved(
                    animated,
                    window,
                    cx,
                    key_n(&id, "chevron", index),
                    if *open { std::f32::consts::PI } else { 0. },
                    CHEVRON,
                );
                div().mt_2().flex_none().child(
                    Icon::new(IconName::ChevronDown)
                        .size(px(14.))
                        .color(palette.chevron)
                        .rotate(gpui::radians(turn)),
                )
            });
            let row = div()
                .id(key_n(&id, "row", index))
                .relative()
                .flex()
                .gap_3()
                .rounded(radius_lg)
                .map(|row| {
                    if vertical {
                        row.items_start()
                    } else {
                        row.items_center()
                    }
                })
                .when(fills, |row| row.w_full())
                .when(opens.is_some(), |row| row.group(group.clone()))
                .child(indicator)
                .children(label)
                .children(chevron)
                .when_some(pressed, |row, handler| {
                    row.when(focusable, |row| row.track_focus(&focus))
                        .cursor_pointer()
                        .on_click(move |_, window, cx| handler(&index, window, cx))
                })
                .when(focus_visible, |row| {
                    row.child(ring(
                        radius_lg,
                        2.,
                        pick(NEUTRAL_400, NEUTRAL_600).alpha(if dark { 0.6 } else { 0.5 }),
                    ))
                    .child(focus::focus_visible(radius_lg, indicator_active))
                });

            let filled = moved(
                animated,
                window,
                cx,
                key_n(&id, "fill", index),
                if state == StepState::Complete { 1. } else { 0. },
                FILL,
            );
            let drawer = opens.and_then(|(open, build)| {
                let part = moved(
                    animated,
                    window,
                    cx,
                    key_n(&id, "open", index),
                    if open { 1. } else { 0. },
                    SPRING,
                );
                (open || part > 0.001).then(|| {
                    let body = div()
                        .pl(px(metrics.content_indent))
                        .pt(px(metrics.content_padding_top))
                        .child(build(window, cx));
                    auto_height(window, cx, key_n(&id, "height", index), part, body).opacity(part.clamp(0., 1.))
                })
            });
            let connector = (index + 1 < count).then(|| {
                let fill = div().absolute().top_0().left_0().bg(palette.line_fill);
                let line = div().overflow_hidden().bg(palette.line);
                if vertical {
                    line.absolute()
                        .bottom_1()
                        .left(px(13.5))
                        .top(px(34.))
                        .w_px()
                        .child(fill.w_full().h(relative(filled)))
                } else {
                    line.relative()
                        .mx_3()
                        .h_px()
                        .flex_1()
                        .child(fill.h_full().w(relative(filled)))
                }
            });

            let item = div()
                .map(|item| {
                    if vertical {
                        item.relative()
                            .when(index + 1 < count, |item| item.pb(px(metrics.step_gap)))
                    } else {
                        item.flex().items_center().when(index + 1 < count, |item| item.flex_1())
                    }
                })
                .child(row)
                .children(drawer)
                .children(connector);
            list = list.child(item);
        }
        list
    }
}

/// EasyUI's `StepPanels`: one child per step, the current one sliding in from the way the steps moved.
///
/// ```no_run
/// use egpui::StepPanels;
/// use gpui::ParentElement;
/// # fn view(current: usize) -> impl gpui::IntoElement {
/// StepPanels::new("panels", current).child("Account").child("Workspace")
/// # }
/// ```
#[derive(IntoElement)]
pub struct StepPanels {
    id: ElementId,
    current: usize,
    children: Vec<AnyElement>,
}

impl StepPanels {
    /// Panels showing the `current`th child (from 0). `id` tells them apart from the other elements of their parent.
    pub fn new(id: impl Into<ElementId>, current: usize) -> Self {
        Self {
            id: id.into(),
            current,
            children: Vec::new(),
        }
    }
}

impl ParentElement for StepPanels {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

struct Direction {
    previous: usize,
    direction: f32,
}

impl RenderOnce for StepPanels {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let current = self.current;
        let direction = window.use_keyed_state(key(&id, "direction"), cx, |_, _| Direction {
            previous: current,
            direction: 1.,
        });
        let direction = direction.update(cx, |state, _| {
            if state.previous != current {
                state.direction = if current >= state.previous { 1. } else { -1. };
                state.previous = current;
            }
            state.direction
        });
        let drawn = presence_wait_from(
            window,
            cx,
            &id,
            Some(current),
            |index| key_n(&id, "panel", *index),
            Tween::new(0.18, EASE),
            false,
        );
        let mut panels = div();
        if let Some((index, progress, leaving)) = drawn
            && index < self.children.len()
        {
            let x = if leaving { -24. } else { 24. } * direction * (1. - progress);
            panels = panels.child(
                div()
                    .relative()
                    .left(px(x))
                    .opacity(progress.clamp(0., 1.))
                    .child(self.children.swap_remove(index)),
            );
        }
        panels
    }
}

#[cfg(test)]
mod tests {
    use gpui::{div, red};

    use super::{Step, StepState, Stepper, StepperMetrics, Theme};

    #[test]
    fn sizes_and_colors_take_the_callers() {
        let theme = Theme::dark();
        let (metrics, colors) = Stepper::new("s").resolved(&theme);
        assert_eq!(metrics, StepperMetrics::default());
        assert!(!metrics.fill_label);
        assert_eq!(colors.circle(StepState::Upcoming).0, colors.upcoming_border);
        let (metrics, colors) = Stepper::new("s")
            .metrics(|metrics| metrics.step_gap = 22.)
            .colors(|colors| colors.line = red())
            .resolved(&theme);
        assert_eq!((metrics.step_gap, metrics.title_size), (22., 14.));
        assert_eq!(colors.line, red());
    }

    #[test]
    fn a_step_opens_as_its_caller_says() {
        assert!(Step::new("plain").content.is_none());
        let open = |open| {
            Step::new("opens")
                .content(open, |_, _| div())
                .content
                .map(|(open, _)| open)
        };
        assert_eq!((open(false), open(true)), (Some(false), Some(true)));
    }

    #[test]
    fn a_step_stands_where_it_says_or_where_current_puts_it() {
        use StepState::{Complete, Current, Upcoming};

        let by_place: Vec<_> = (0..3).map(|index| StepState::of(None, index, 1)).collect();
        assert_eq!(by_place, [Complete, Current, Upcoming]);
        assert_eq!(StepState::of(Some(Complete), 2, 0), Complete);
        assert_eq!(StepState::of(Some(Upcoming), 0, 0), Upcoming);
        assert_eq!(Step::new("a").state(Current).state, Some(Current));
        assert_eq!(Step::new("a").state, None);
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
                        super::Stepper::new("s")
                            .steps([super::Step::new("A").content(false, |_, _| gpui::div())])
                            .orientation(super::StepperOrientation::Vertical)
                            .focusable(focusable)
                            .on_toggle(move |_, _, _| toggled.set(toggled.get() + 1))
                            .into_any_element()
                    }),
                    keys: Default::default(),
                }
            });
            let cx = &mut cx;
            cx.run_until_parked_with_frame();
            cx.simulate_click(point(px(10.), px(10.)), Modifiers::default());
            assert_eq!(toggled.get(), 1);
            assert_eq!(cx.update(|window, cx| window.focused(cx).is_some()), focusable);
        }
    }
}
