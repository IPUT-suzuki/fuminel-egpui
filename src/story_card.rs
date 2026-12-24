//! EasyUI's Story Cards (<https://easyui.site/components/story-card>).
//!
//! ## Differences from EasyUI
//!
//! - An image that does not load shows a dark two-color gradient instead. GPUI's `img` rounds the corners of the whole
//!   picture `object-fit: cover` scales, which reach past the card, so the picture is painted with the card's corners
//!   cut out of it.
//! - The preview images' `group-hover:scale-105` is not drawn: GPUI clips to rectangles, and a scaled image would show
//!   outside the card's round corners. The cards' own `whileHover` scale grows the card's drawn box about its center;
//!   its text keeps its size.
//! - `backdrop-blur-md` on the link is not drawn: GPUI has no backdrop filter.
//! - The arrow keys move the stories from anywhere in the window, as EasyUI's `window` listener does, unless an
//!   element that took them stopped them (as a text field or a [`Calendar`](crate::Calendar) does).
//! - Touch swipes are not handled: GPUI has no touch events.
//! - `useReducedMotion` is not followed. A story's title past its second line is hidden without the "…" that
//!   `line-clamp-2` puts at the cut.

use std::sync::Arc;
use web_time::{Duration, Instant};

use gpui::{
    AnyElement, App, ElementId, FontWeight, Hsla, IntoElement, KeyDownEvent, KeyUpEvent, KeyboardButton, MouseButton,
    ParentElement, RenderOnce, ScrollEvent, SharedString, Styled, Subscription, Task, Window, canvas, div,
    linear_color_stop, linear_gradient, prelude::*, px, relative,
};

use crate::card_canvas::{self, P2, flag, hex, hexa, key, place, stroke_round};
use crate::focus::{clicked_by, is_focus_visible, keyed_focus, outline, outline_with_border};
use crate::layout::measure;
use crate::motion::{self, Spring, Transition, Tween};
use crate::tailwind::{
    BREAKPOINT_LG, BREAKPOINT_SM, TailwindText, ZINC_50, ZINC_200, ZINC_300, ZINC_400, ZINC_600, ZINC_700, ZINC_800,
    ZINC_900, ZINC_950,
};
use crate::text::TrackedText;
use crate::theme::{ActiveTheme, shadow};
use crate::truncate::TruncatedText;

/// One story in [`StoryCards`] (`StoryCard`).
#[derive(Clone, Debug)]
pub struct StoryCard {
    id: SharedString,
    title: SharedString,
    description: Option<SharedString>,
    image: SharedString,
    image_alt: Option<SharedString>,
    href: Option<SharedString>,
    cta_label: Option<SharedString>,
}

impl StoryCard {
    /// A story with its id, its title and its image (a web address, or a path of the app's assets).
    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>, image: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            description: None,
            image: image.into(),
            image_alt: None,
            href: None,
            cta_label: None,
        }
    }

    /// The text under the title, and under the cards for the active story (`description`).
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// What the image shows (`imageAlt`). EasyUI gives it to screen readers; GPUI has none, so it is kept unused.
    pub fn image_alt(mut self, alt: impl Into<SharedString>) -> Self {
        self.image_alt = Some(alt.into());
        self
    }

    /// The page the story's link opens (`href`). Without it, the story has no link.
    pub fn href(mut self, href: impl Into<SharedString>) -> Self {
        self.href = Some(href.into());
        self
    }

    /// The link's label; without it, "Read more" (`ctaLabel`).
    pub fn cta_label(mut self, label: impl Into<SharedString>) -> Self {
        self.cta_label = Some(label.into());
        self
    }
}

fn default_cards() -> Vec<StoryCard> {
    vec![
        StoryCard::new(
            "1",
            "Annual letter 2025",
            "https://images.unsplash.com/photo-1497366811353-6870744d04b2?auto=format&fit=crop&w=1600&q=85",
        )
        .description(
            "We survived another year of meetings, deadlines, bugs, and pretending everything was part of the plan.",
        )
        .image_alt("Modern office interior")
        .cta_label("Read the damage"),
        StoryCard::new(
            "2",
            "Building for the future",
            "https://images.unsplash.com/photo-1556761175-b413da4baf72?auto=format&fit=crop&w=1200&q=85",
        )
        .description("A deep dive into how we build things nobody asked for, then spend three weeks fixing them.")
        .image_alt("Team collaborating in an office")
        .cta_label("See the chaos"),
        StoryCard::new(
            "3",
            "Inside the journey",
            "https://images.unsplash.com/photo-1500530855697-b586d89ba3ee?auto=format&fit=crop&w=1200&q=85",
        )
        .description(
            "One person's inspiring journey from 'this should be easy' to 47 browser tabs and a Stack Overflow account.",
        )
        .image_alt("Person exploring a landscape")
        .cta_label("Join the adventure"),
        StoryCard::new(
            "4",
            "The internet economy",
            "https://images.unsplash.com/photo-1558494949-ef010cbdcc31?auto=format&fit=crop&w=1200&q=85",
        )
        .description(
            "An extremely serious investigation into why everything costs money, including things that used to be free.",
        )
        .image_alt("Technology infrastructure")
        .cta_label("Understand capitalism"),
    ]
}

/// A row of image cards: the active story wide, with its title and text, and the next ones narrow beside it. The
/// arrows, a click on a narrow card, the mouse wheel, the arrow keys and, if asked, a timer move through them in a
/// loop.
///
/// ```no_run
/// use egpui::StoryCards;
/// # fn view() -> impl gpui::IntoElement {
/// StoryCards::new("stories").auto_play(true)
/// # }
/// ```
#[derive(IntoElement)]
pub struct StoryCards {
    id: ElementId,
    cards: Vec<StoryCard>,
    initial_index: i64,
    auto_play: bool,
    auto_play_interval: u64,
    show_navigation: bool,
    looped: bool,
    enable_wheel_scroll: bool,
    title: Option<SharedString>,
    subtitle: Option<SharedString>,
}

impl StoryCards {
    /// EasyUI's four stories. `id` tells it apart from the other elements of its parent.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            cards: default_cards(),
            initial_index: 0,
            auto_play: false,
            auto_play_interval: 5000,
            show_navigation: true,
            looped: true,
            enable_wheel_scroll: true,
            title: Some("What's happening".into()),
            subtitle: Some("Discover the latest stories.".into()),
        }
    }

    /// The stories (`cards`). With none, nothing is drawn.
    pub fn cards(mut self, cards: impl IntoIterator<Item = StoryCard>) -> Self {
        self.cards = cards.into_iter().collect();
        self
    }

    /// The story active first (`initialIndex`).
    pub fn initial_index(mut self, index: i64) -> Self {
        self.initial_index = index;
        self
    }

    /// Whether the stories move on by themselves while the pointer is outside (`autoPlay`).
    pub fn auto_play(mut self, auto_play: bool) -> Self {
        self.auto_play = auto_play;
        self
    }

    /// How long each story stays, in milliseconds; at least 1200 (`autoPlayInterval`).
    pub fn auto_play_interval(mut self, milliseconds: u64) -> Self {
        self.auto_play_interval = milliseconds;
        self
    }

    /// Whether the arrow buttons are shown (`showNavigation`).
    pub fn show_navigation(mut self, show: bool) -> Self {
        self.show_navigation = show;
        self
    }

    /// Whether the last story leads back to the first (`loop`).
    pub fn looped(mut self, looped: bool) -> Self {
        self.looped = looped;
        self
    }

    /// Whether the mouse wheel moves the stories (`enableWheelScroll`).
    pub fn enable_wheel_scroll(mut self, enable: bool) -> Self {
        self.enable_wheel_scroll = enable;
        self
    }

    /// The heading; `None` for none (`title`).
    pub fn title(mut self, title: Option<SharedString>) -> Self {
        self.title = title;
        self
    }

    /// The line under the heading; `None` for none (`subtitle`).
    pub fn subtitle(mut self, subtitle: Option<SharedString>) -> Self {
        self.subtitle = subtitle;
        self
    }
}

/// `{ type: 'spring', stiffness: 150, damping: 24, mass: 0.8 }`
const SPRING: Spring = Spring::new(150., 24., 0.8);

struct StoryState {
    virtual_index: i64,
    len: i64,
    looped: bool,
    last_wheel: Option<Instant>,
    hovered: bool,
}

impl StoryState {
    fn next(&mut self) {
        if self.len > 1 && (self.looped || self.virtual_index < self.len - 1) {
            self.virtual_index += 1;
        }
    }

    fn previous(&mut self) {
        if self.len > 1 && (self.looped || self.virtual_index > 0) {
            self.virtual_index -= 1;
        }
    }

    fn go_to(&mut self, target: i64) {
        if self.looped || (0..self.len).contains(&target) {
            self.virtual_index = target;
        }
    }
}

/// What lives only while the component is drawn: the keystroke listener and the timer.
#[derive(Default)]
struct Listeners {
    _keys: Option<Subscription>,
    timer: Option<(u64, Task<()>)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Mobile,
    Tablet,
    Desktop,
}

impl Screen {
    /// The slot widths from the active card on, as fractions of the track.
    fn widths(self) -> [f32; 5] {
        match self {
            Self::Mobile => [0.82, 0.13, 0.05, 0., 0.],
            Self::Tablet => [0.74, 0.15, 0.08, 0.03, 0.],
            Self::Desktop => [0.68, 0.12, 0.08, 0.06, 0.],
        }
    }

    fn pick<T>(self, mobile: T, sm: T, lg: T) -> T {
        match self {
            Self::Mobile => mobile,
            Self::Tablet => sm,
            Self::Desktop => lg,
        }
    }
}

trait SizeAt: TailwindText {
    fn tw_text_at(self, (size, line_height): (f32, f32)) -> Self {
        self.tw_text(size, line_height)
    }
}

impl<T: TailwindText> SizeAt for T {}

fn update(state: &gpui::Entity<StoryState>, cx: &mut App, change: impl FnOnce(&mut StoryState)) {
    state.update(cx, |state, cx| {
        change(state);
        cx.notify();
    });
}

impl RenderOnce for StoryCards {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let dark = cx.theme().is_dark();
        let len = self.cards.len() as i64;
        let initial = self.initial_index;
        let state = window.use_keyed_state(key(&id, "state"), cx, move |_, _| StoryState {
            virtual_index: initial,
            len,
            looped: true,
            last_wheel: None,
            hovered: false,
        });
        state.update(cx, |state, _| {
            state.len = len;
            state.looped = self.looped;
        });
        if len == 0 {
            return div().into_any_element();
        }
        let multiple = len > 1;

        // The window's arrow keys, and the timer, for as long as the component is drawn.
        let listeners = window.use_keyed_state(key(&id, "listeners"), cx, |_, _| Listeners::default());
        if listeners.read(cx)._keys.is_none() {
            let (weak, own_window) = (state.downgrade(), window.window_handle());
            let subscription = cx.observe_keystrokes(move |event, window, cx| {
                if window.window_handle() != own_window {
                    return;
                }
                if crate::focus::modified_move(&event.keystroke) {
                    return;
                }
                let step: fn(&mut StoryState) = match event.keystroke.key.as_str() {
                    "right" => StoryState::next,
                    "left" => StoryState::previous,
                    _ => return,
                };
                if let Some(state) = weak.upgrade() {
                    update(&state, cx, step);
                }
            });
            listeners.update(cx, |listeners, _| listeners._keys = Some(subscription));
        }
        let (virtual_index, hovered) = {
            let state = state.read(cx);
            (state.virtual_index, state.hovered)
        };
        let interval = self.auto_play_interval.max(1200);
        let play = self.auto_play && multiple && !hovered;
        let running = listeners.read(cx).timer.as_ref().map(|(interval, _)| *interval);
        if !play && running.is_some() {
            listeners.update(cx, |listeners, _| listeners.timer = None);
        } else if play && running != Some(interval) {
            let weak = state.downgrade();
            let task = cx.spawn(async move |cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(interval)).await;
                    let Some(state) = weak.upgrade() else { return };
                    cx.update(|cx| update(&state, cx, StoryState::next));
                }
            });
            listeners.update(cx, |listeners, _| listeners.timer = Some((interval, task)));
        }

        let viewport = window.viewport_size().width;
        let screen = if viewport < BREAKPOINT_SM {
            Screen::Mobile
        } else if viewport < BREAKPOINT_LG {
            Screen::Tablet
        } else {
            Screen::Desktop
        };
        let active_index = virtual_index.rem_euclid(len) as usize;

        let header = self.render_header(&state, multiple, screen, dark, window, cx);
        let track = self.render_track(&state, virtual_index, screen, window, cx);

        let mut section = div()
            .id(id)
            .w_full()
            .line_height(relative(1.5))
            .on_hover({
                let state = state.clone();
                move |hovered, _, cx| update(&state, cx, |s| s.hovered = *hovered)
            })
            .child(header)
            .child(track);
        let active = &self.cards[active_index];
        if let Some(description) = &active.description {
            section = section.child(render_summary(&self.id, active, description, screen, dark, window, cx));
        }
        section.into_any_element()
    }
}

impl StoryCards {
    fn render_header(
        &self,
        state: &gpui::Entity<StoryState>,
        multiple: bool,
        screen: Screen,
        dark: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement + use<> {
        let mut header = div().mb(px(screen.pick(16., 24., 24.))).flex().justify_between();
        header = if screen == Screen::Mobile {
            header.flex_col().gap_3()
        } else {
            header.flex_row().items_end().gap_6()
        };
        if self.title.is_some() || self.subtitle.is_some() {
            let mut heading = div().flex_1().min_w_0();
            if let Some(title) = &self.title {
                let title = div()
                    .font_weight(FontWeight::BOLD)
                    .text_color(hex(if dark { 0xffffff } else { ZINC_950 }))
                    .truncate()
                    .child(TrackedText::new(title.clone(), -0.025).truncate());
                heading = heading.child(title.tw_text_at(screen.pick((20., 28.), (24., 32.), (30., 36.))));
            }
            if let Some(subtitle) = &self.subtitle {
                let subtitle = div()
                    .mt_1()
                    .text_color(hex(if dark { ZINC_400 } else { ZINC_600 }))
                    .truncate()
                    .child(TruncatedText::new(subtitle.clone()));
                heading = heading.child(if screen == Screen::Mobile {
                    subtitle.tw_text_xs()
                } else {
                    subtitle.tw_text_sm()
                });
            }
            header = header.child(heading);
        }
        if multiple {
            let mut controls = div().flex().items_center().justify_end().gap_3().flex_none();
            if self.show_navigation {
                let back = {
                    let state = state.clone();
                    nav_button(&self.id, 0, true, screen, dark, window, cx, move |cx| {
                        update(&state, cx, StoryState::previous)
                    })
                };
                let forward = {
                    let state = state.clone();
                    nav_button(&self.id, 1, false, screen, dark, window, cx, move |cx| {
                        update(&state, cx, StoryState::next)
                    })
                };
                controls = controls.child(div().flex().items_center().gap_1p5().child(back).child(forward));
            }
            header = header.child(controls);
        }
        header
    }

    fn render_track(
        &self,
        state: &gpui::Entity<StoryState>,
        virtual_index: i64,
        screen: Screen,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement + use<> {
        let id = &self.id;
        let dark = cx.theme().is_dark();
        let len = self.cards.len() as i64;
        let (track, probe) = measure(window, cx, key(id, "track"));
        let track_w = track.map_or(0., |bounds| f32::from(bounds.size.width));
        let gap = screen.pick(10., 12., 12.);
        let radius = screen.pick(19.6, 25.2, 25.2);
        let indicator = cx.theme().indicator_active;

        let mut cards = Vec::new();
        for offset in -1..=4_i64 {
            let slot = virtual_index + offset;
            let card = &self.cards[slot.rem_euclid(len) as usize];
            let active = offset == 0;
            let exiting = offset < 0;
            let entering = offset >= if screen == Screen::Mobile { 3 } else { 4 };
            let hidden = exiting || entering;
            let width = if exiting { 0. } else { screen.widths()[offset as usize] };
            let margin = if exiting { -gap } else { 0. };

            let slot_key = |name: &str| ElementId::NamedChild(Arc::new(id.clone()), format!("{name}-{slot}").into());
            let width = motion::animate(window, cx, slot_key("width"), width, SPRING);
            let margin = motion::animate(window, cx, slot_key("margin"), margin, SPRING);
            let opacity = motion::animate(window, cx, slot_key("opacity"), if hidden { 0. } else { 1. }, SPRING);
            let (card_hovered, card_hover) = flag(window, cx, slot_key("hover"));
            let hovered = card_hovered && !hidden;
            let scale = motion::animate(window, cx, slot_key("scale"), if hovered { 1.02 } else { 1. }, SPRING);
            let shade = motion::animate(
                window,
                cx,
                slot_key("shade"),
                if hovered { 1. } else { 0. },
                Tween::TAILWIND,
            );
            let content_key = ElementId::NamedChild(Arc::new(id.clone()), format!("content-{}-{slot}", card.id).into());
            let content = motion::animate_from(
                window,
                cx,
                content_key,
                0.,
                if active { 1. } else { 0. },
                Transition::from(Tween::ease_in_out(0.28)).delay(0.05),
            );

            let grow = relative(-(scale - 1.) / 2.);
            let mut face = div()
                .absolute()
                .top(grow)
                .bottom(grow)
                .left(grow)
                .right(grow)
                .rounded(px(radius))
                .overflow_hidden()
                .child(story_image(card, slot.rem_euclid(len) as usize, radius, window, cx));
            if active {
                face = face
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .right_0()
                            .h(relative(0.5))
                            .rounded_t(px(radius))
                            .bg(linear_gradient(
                                0.,
                                linear_color_stop(hexa(0x000000, 0.35), 0.),
                                linear_color_stop(hexa(0x000000, 0.), 1.),
                            )),
                    )
                    .child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .right_0()
                            .h(relative(0.5))
                            .rounded_b(px(radius))
                            .bg(linear_gradient(
                                0.,
                                linear_color_stop(hexa(0x000000, 0.9), 0.),
                                linear_color_stop(hexa(0x000000, 0.35), 1.),
                            )),
                    );
            } else {
                let tint = match (dark, card_hovered) {
                    (true, true) => 0.2,
                    (true, false) => 0.4,
                    (false, true) => 0.1,
                    (false, false) => 0.2,
                };
                face = face
                    .child(div().absolute().inset_0().rounded(px(radius)).bg(hexa(0x000000, tint)))
                    .child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .right_0()
                            .h(px(screen.pick(80., 96., 96.)))
                            .rounded_b(px(radius))
                            .opacity(motion::lerp(0.7, 1., shade))
                            .bg(linear_gradient(
                                0.,
                                linear_color_stop(hexa(0x000000, 0.6), 0.),
                                linear_color_stop(hexa(0x000000, 0.), 1.),
                            )),
                    );
            }
            if content > 0. {
                face = face.child(story_content(
                    card,
                    active,
                    content,
                    screen,
                    window,
                    cx,
                    &slot_key("link"),
                ));
            }
            face = face.child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(radius))
                    .border_1()
                    .border_color(if dark {
                        hexa(0xffffff, 0.1)
                    } else {
                        hexa(0x000000, 0.05)
                    }),
            );

            // `tabIndex={isHidden ? -1 : 0}` and `role="button"`, with `focus-visible:ring-2` of the indicator color.
            let card_focus = keyed_focus(window, cx, slot_key("focus"), !hidden);
            let card_ring = is_focus_visible(&card_focus, window, cx);
            let ring = div()
                .absolute()
                .top(grow)
                .bottom(grow)
                .left(grow)
                .right(grow)
                .child(outline(px(radius), 2. * scale, 0., indicator));
            let mut slot_div = div()
                .id(slot_key("card"))
                .track_focus(&card_focus)
                .relative()
                .flex_none()
                .h_full()
                .w(px(width.max(0.) * track_w))
                .mr(px(margin))
                .opacity(opacity.clamp(0., 1.))
                .child(face)
                .when(card_ring, |card| card.child(ring));
            if !hidden {
                slot_div = slot_div.on_hover(move |hovered, _, cx| card_hover.set(*hovered, cx));
                if !active {
                    let (click_state, key_state) = (state.clone(), state.clone());
                    slot_div = slot_div
                        .cursor_pointer()
                        // Enter and Space act on key down (`onKeyDown`), so the click GPUI sends on their key up is
                        // left alone.
                        .on_click(move |event, _, cx| {
                            if !event.is_keyboard() {
                                update(&click_state, cx, |s| s.go_to(slot))
                            }
                        })
                        .on_key_down(move |event: &KeyDownEvent, window, cx| {
                            // `event.target !== event.currentTarget`: keys from the link inside are its own.
                            if card_focus.is_focused(window)
                                && matches!(event.keystroke.key.as_str(), "enter" | "space")
                                && !event.keystroke.modifiers.modified()
                            {
                                update(&key_state, cx, |s| s.go_to(slot));
                                cx.stop_propagation();
                            }
                        });
                }
            }
            cards.push(slot_div);
        }

        let wheel = state.clone();
        let enabled = self.enable_wheel_scroll && len > 1;
        div()
            .id(key(id, "track"))
            .relative()
            .flex()
            .h(px(screen.pick(320., 400., 460.)))
            .w_full()
            .gap(px(gap))
            .overflow_hidden()
            .child(probe)
            .on_scroll(move |event: &ScrollEvent, window, cx| {
                if !enabled {
                    return;
                }
                // The browser's `deltaX` and `deltaY` point the other way from GPUI's.
                let delta = event.delta.pixel_delta(px(40.), window.viewport_size());
                let (dx, dy) = (-f32::from(delta.x), -f32::from(delta.y));
                let delta = if dx.abs() > dy.abs() { dx } else { dy };
                if delta.abs() < 18. {
                    return;
                }
                let now = Instant::now();
                let state = wheel.read(cx);
                if state
                    .last_wheel
                    .is_some_and(|last| now.duration_since(last) < Duration::from_millis(320))
                {
                    return;
                }
                update(&wheel, cx, |s| {
                    s.last_wheel = Some(now);
                    if delta > 0. {
                        s.next();
                    } else {
                        s.previous();
                    }
                });
            })
            .children(cards)
    }
}

/// The story's image, or a gradient when it does not load.
fn story_image(card: &StoryCard, index: usize, radius: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    const FALLBACKS: [(u32, u32); 4] = [
        (0x3b4252, 0x1c1f26),
        (0x4a3f35, 0x1f1a16),
        (0x2f4a3a, 0x141f19),
        (0x2a3550, 0x11151f),
    ];
    match card_canvas::load_picture(&card.image, window, cx) {
        Some(Ok(picture)) => card_canvas::cover_picture(picture, [radius; 4]).into_any_element(),
        Some(Err(_)) => {
            let (top, bottom) = FALLBACKS[index % FALLBACKS.len()];
            div()
                .absolute()
                .inset_0()
                .rounded(px(radius))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(hex(top), 0.),
                    linear_color_stop(hex(bottom), 1.),
                ))
                .into_any_element()
        }
        None => div().into_any_element(),
    }
}

/// The active story's title, text and link, `progress` of the way in (0 to 1).
fn story_content(
    card: &StoryCard,
    active: bool,
    progress: f32,
    screen: Screen,
    window: &mut Window,
    cx: &mut App,
    link_key: &ElementId,
) -> impl IntoElement + use<> {
    let y = (1. - progress) * if active { 14. } else { 6. };
    // `line-clamp-2`: the wrapped lines past the second are hidden, without the "…" CSS puts at the cut.
    let (title_size, title_line) = screen.pick((20., 28.), (24., 32.), (36., 40.));
    let title = div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(hex(0xffffff))
        .max_h(px(title_line * 2.))
        .overflow_hidden()
        .child(TrackedText::new(card.title.clone(), -0.025).wrap());
    let mut body = div().max_w(px(672.)).child(title.tw_text_at((title_size, title_line)));
    if let Some(description) = &card.description {
        let text = div()
            .mt(px(screen.pick(8., 12., 12.)))
            .max_w(px(576.))
            .text_color(hexa(0xffffff, 0.9))
            .line_clamp(if screen == Screen::Mobile { 2 } else { 3 })
            .child(description.clone());
        let text = text.tw_text_at(screen.pick((12., 16.), (14., 20.), (16., 24.)));
        body = body.child(text.line_height(relative(1.625)));
    }
    if let Some(href) = &card.href {
        let (hovered, hover) = flag(window, cx, key(link_key, "hover"));
        let (pressed, press) = flag(window, cx, key(link_key, "press"));
        let light = motion::animate(
            window,
            cx,
            key(link_key, "light"),
            if hovered { 1. } else { 0. },
            Tween::TAILWIND,
        );
        let ground = if pressed { 0.3 } else { motion::lerp(0.15, 0.25, light) };
        let large = screen != Screen::Mobile;
        let href = href.clone();
        let release = press.clone();
        // An `<a href>`: a tab stop with the page's `:focus-visible` outline.
        let focus = keyed_focus(window, cx, key(link_key, "focus"), true);
        let ring = is_focus_visible(&focus, window, cx);
        let indicator = cx.theme().indicator_active;
        let mut link = div()
            .id(key(link_key, "link"))
            .track_focus(&focus)
            .relative()
            .mt(px(if large { 20. } else { 14. }))
            .flex()
            .items_center()
            .gap(px(if large { 8. } else { 6. }))
            .rounded(px(14.))
            .border_1()
            .border_color(hexa(0xffffff, 0.3))
            .bg(hexa(0xffffff, ground))
            .px(px(if large { 16. } else { 12. }))
            .py(px(if large { 10. } else { 6. }))
            .font_weight(FontWeight::MEDIUM)
            .text_color(hex(0xffffff))
            .cursor_pointer()
            .on_hover(move |hovered, _, cx| hover.set(*hovered, cx))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| press.set(true, cx))
            .on_mouse_up(MouseButton::Left, move |_, _, cx| release.set(false, cx))
            .on_click(move |event, _, cx| {
                cx.stop_propagation();
                if clicked_by(event, KeyboardButton::Enter) {
                    cx.open_url(&href);
                }
            })
            .child(card.cta_label.clone().unwrap_or_else(|| "Read more".into()))
            .child(arrow(if large { 16. } else { 14. }, 2., false, hex(0xffffff)))
            .when(ring, |link| {
                link.child(outline_with_border(px(14.), 1., 2., 2., indicator))
            });
        link = if large { link.tw_text_sm() } else { link.tw_text_xs() };
        body = body.child(div().flex().child(link));
    }
    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom(px(-y))
        .p(px(screen.pick(16., 28., 40.)))
        .opacity(progress.clamp(0., 1.))
        .child(body)
}

/// The active story's text under the cards, with its link.
fn render_summary(
    id: &ElementId,
    card: &StoryCard,
    description: &SharedString,
    screen: Screen,
    dark: bool,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let text = div()
        .max_w(px(768.))
        .text_color(hex(if dark { ZINC_400 } else { ZINC_600 }))
        .child(description.clone());
    let text = text
        .tw_text_at(screen.pick((12., 16.), (14., 20.), (16., 24.)))
        .line_height(relative(1.625));
    let mut summary = div().mt(px(screen.pick(16., 24., 24.))).flex().gap_3();
    summary = if screen == Screen::Mobile {
        summary.flex_col()
    } else {
        summary.flex_row().items_start().justify_between()
    };
    summary = summary.child(text);
    if let Some(href) = &card.href {
        let link_id = key(id, "summary-link");
        let (hovered, hover) = flag(window, cx, key(&link_id, "hover"));
        let light = motion::animate(
            window,
            cx,
            key(&link_id, "light"),
            if hovered { 1. } else { 0. },
            Tween::TAILWIND,
        );
        let ground = if dark {
            motion::mix_css(hex(ZINC_900), hexa(ZINC_800, 0.8), light)
        } else {
            motion::mix_css(hex(ZINC_50), hex(crate::tailwind::ZINC_100), light)
        };
        let large = screen != Screen::Mobile;
        let href = href.clone();
        // An `<a href>`: a tab stop with the page's `:focus-visible` outline.
        let focus = keyed_focus(window, cx, key(&link_id, "focus"), true);
        let ring = is_focus_visible(&focus, window, cx);
        let indicator = cx.theme().indicator_active;
        let link = div()
            .id(link_id)
            .track_focus(&focus)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap_2()
            .rounded(px(19.6))
            .border_1()
            .border_color(hex(if dark { ZINC_800 } else { ZINC_200 }))
            .bg(ground)
            .px(px(if large { 18. } else { 16. }))
            .py(px(if large { 10. } else { 8. }))
            .font_weight(FontWeight::MEDIUM)
            .text_color(hex(if dark { ZINC_200 } else { ZINC_800 }))
            .cursor_pointer()
            .on_hover(move |hovered, _, cx| hover.set(*hovered, cx))
            .on_click(move |event, _, cx| {
                if clicked_by(event, KeyboardButton::Enter) {
                    cx.open_url(&href)
                }
            })
            .child(card.cta_label.clone().unwrap_or_else(|| "Read more".into()))
            .child(arrow(15., 1.8, false, hex(if dark { ZINC_200 } else { ZINC_800 })))
            .when(ring, |link| {
                link.child(outline_with_border(px(19.6), 1., 2., 2., indicator))
            });
        summary = summary.child(if large { link.tw_text_sm() } else { link.tw_text_xs() });
    }
    summary
}

/// The arrow EasyUI draws (`M5 12H19M13 6L19 12L13 18`, or its mirror), `size` px square.
fn arrow(size: f32, stroke: f32, back: bool, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let at = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
            let scale = size / 24.;
            let (shaft, head): (&[P2], &[P2]) = if back {
                (&[(19., 12.), (5., 12.)], &[(11., 18.), (5., 12.), (11., 6.)])
            } else {
                (&[(5., 12.), (19., 12.)], &[(13., 6.), (19., 12.), (13., 18.)])
            };
            stroke_round(window, &place(shaft, at, scale), stroke * scale, color);
            stroke_round(window, &place(head, at, scale), stroke * scale, color);
        },
    )
    .size(px(size))
    .flex_none()
}

/// The previous and next buttons.
#[allow(clippy::too_many_arguments)]
fn nav_button(
    id: &ElementId,
    index: usize,
    back: bool,
    screen: Screen,
    dark: bool,
    window: &mut Window,
    cx: &mut App,
    on_click: impl Fn(&mut App) + 'static,
) -> AnyElement {
    let button_key = |name: &'static str| crate::card_canvas::indexed_key(id, name, index);
    let (hovered, hover) = flag(window, cx, button_key("nav-hover"));
    let (pressed, press) = flag(window, cx, button_key("nav-press"));
    // A `<button>`: `focus:ring-2 focus:ring-zinc-400 focus:ring-offset-2` whenever it has the focus, the ring in
    // the indicator color (`focus-visible:ring-[var(--indicator-active)]`) when a key moved the focus to it.
    let focus = keyed_focus(window, cx, button_key("nav-focus"), true);
    let focus_visible = is_focus_visible(&focus, window, cx);
    let focused = focus.is_focused(window);
    let ring_color = if focus_visible {
        cx.theme().indicator_active
    } else {
        hex(ZINC_400)
    };
    let light = motion::animate(
        window,
        cx,
        button_key("nav-light"),
        if hovered { 1. } else { 0. },
        Tween::TAILWIND,
    );
    let scale = motion::animate(
        window,
        cx,
        button_key("nav-scale"),
        if pressed {
            0.95
        } else if hovered {
            1.05
        } else {
            1.
        },
        Spring::FRAMER_SCALE,
    );

    let size = screen.pick(36., 40., 40.);
    let (border, border_hover, ground, ground_hover, color) = if dark {
        (ZINC_800, ZINC_800, hex(ZINC_900), hex(ZINC_800), ZINC_200)
    } else {
        (ZINC_200, ZINC_300, hex(0xffffff), hex(ZINC_50), ZINC_700)
    };
    let shadows = vec![shadow(0., scale, 2. * scale, 0., hexa(0x000000, 0.05))];
    // `focus:ring-2 focus:ring-offset-2`: a 2px ring outside a 2px band of the page's color, scaled with the button.
    let rings = focused.then(|| {
        let radius = px(19.6 * scale);
        [
            outline_with_border(radius, 1., 2. * scale, 0., hex(if dark { ZINC_950 } else { 0xffffff })),
            outline_with_border(radius, 1., 2. * scale, 2. * scale, ring_color),
        ]
    });
    let grow = relative(-(scale - 1.) / 2.);
    let icon = screen.pick(16., 18., 18.) * scale;
    let release = press.clone();
    let leave = press.clone();
    let (key_press, key_release) = (press.clone(), press.clone());
    div()
        .id(button_key("nav"))
        .track_focus(&focus)
        .relative()
        .size(px(size))
        .flex_none()
        .cursor_pointer()
        .child(
            div()
                .absolute()
                .top(grow)
                .bottom(grow)
                .left(grow)
                .right(grow)
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(19.6 * scale))
                .border_1()
                .border_color(motion::mix_css(hex(border), hex(border_hover), light))
                .bg(motion::mix_css(ground, ground_hover, light))
                .shadow(shadows)
                .child(arrow(icon, 2., back, hex(color)))
                .children(rings.into_iter().flatten()),
        )
        .on_hover(move |hovered, _, cx| {
            hover.set(*hovered, cx);
            if !hovered {
                leave.set(false, cx);
            }
        })
        .on_mouse_down(MouseButton::Left, move |_, _, cx| press.set(true, cx))
        .on_mouse_up(MouseButton::Left, move |_, _, cx| release.set(false, cx))
        // framer-motion's `whileTap` also follows Enter on a focused element.
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "enter" {
                key_press.set(true, cx);
            }
        })
        .on_key_up(move |event: &KeyUpEvent, _, cx| {
            if event.keystroke.key == "enter" {
                key_release.set(false, cx);
            }
        })
        .on_click(move |_, _, cx| on_click(cx))
        .into_any_element()
}
