//! EasyUI's Avatar Stack (<https://easyui.site/components/avatar-stack>).
//!
//! ## EasyUI との違い
//!
//! - 重なりの順（`z-index`）を描く順で表すために、丸は `absolute` で横に並べています。並びの幅は、丸の数と大きさと
//!   重なりから決めています
//! - hover した丸の 1.25 倍は、丸の中心を保って幅・高さと頭文字の大きさを変えています。名札の 0.85 倍からの出方も、
//!   名札の大きさと文字の大きさを変えています
//! - GPUI は四角の辺をそれぞれ画素に丸めて描くので、丸は、両側に同じ整数の画素だけ大きくし、整数の画素だけ上げます。
//!   字の大きさも、その大きさから決めます。小数のまま変えると、辺の丸め方がフレームごとに変わり、中心が前後して震えます
//! - [`AvatarStackItem::emoji`] の 1 字の絵文字は、字の形の範囲（`typographic_bounds`）の真ん中を丸の真ん中に置きます。
//!   GPUI は行の書体の ascent と descent の箱を真ん中に置き、絵文字の形がその箱のどこにあるかは書体で違うので
//!   （Windows の Segoe UI Emoji は ascent と descent が大きい）、ずれます。字の形の範囲が取れないとき（Linux の
//!   cosmic-text は送り幅の箱を返します）と、ZWJ の並びや異体字セレクター付きの絵文字は、行の箱で置きます
//! - 名札の下の三角（`rotate-45` の四角）は `canvas` で描いています
//! - `src` の画像は GPUI の `img` で読みます。URL の画像は、アプリに HTTP の client があるときに読めます。読めない
//!   間は頭文字を出します
//! - `object-cover` は、読んだ画像の真ん中の正方形を切り出して描いています。GPUI の `ObjectFit::Cover` は画像全体を
//!   丸より大きな四角に描き、丸で切らないので、縦長の写真が丸の上下にはみ出します
//! - 次は EasyUI に無い指定です。何も指定しなければ EasyUI のままです。丸を薄く描く [`AvatarStackItem::dim`]、
//!   右上の点 [`AvatarStackItem::dot`]、名札の文 [`AvatarStackItem::tip`]、絵文字の頭文字 [`AvatarStackItem::emoji`]、
//!   押したとき [`AvatarStack::on_click`]、「+N」に足すもの [`AvatarStack::wrap_more`]・[`AvatarStack::more_open`]、
//!   色と寸法 [`AvatarStack::colors`]・[`AvatarStack::metrics`]、名札の出し方
//!   [`AvatarStack::tooltip_motion`]・[`AvatarStack::tooltip_arrow`]・[`AvatarStack::tooltip_in_window`]、影の濃さを
//!   浮く量に合わせる [`AvatarStack::shadow_follows_lift`]、動きを止める [`AvatarStack::animated`]

use gpui::{
    Anchor, AnimationExt, AnyElement, App, Bounds, BoxShadow, Element, ElementId, FontId, FontWeight, GlobalElementId,
    GlyphId, Hsla, InspectorElementId, IntoElement, LayoutId, ObjectFit, ParentElement, PathBuilder, Pixels, Point,
    RenderOnce, SharedString, Styled, StyledImage, Window, anchored, canvas, deferred, div, img, point, prelude::*, px,
    rgb,
};
use std::panic::Location;
use std::rc::Rc;
use std::sync::Arc;

use crate::focus;
use crate::motion::{self, Spring, Tween};
use crate::photo;
use crate::pressable::{border_box, child_id};
use crate::tailwind::{SKY_400, ShadowSize, TailwindShadow};
use crate::theme::{ActiveTheme, Theme};

/// A person in an [`AvatarStack`].
#[derive(Clone, Debug)]
pub struct AvatarStackItem {
    id: SharedString,
    src: Option<SharedString>,
    alt: Option<SharedString>,
    name: Option<SharedString>,
    fallback: Option<SharedString>,
    tip: Option<SharedString>,
    emoji: bool,
    dim: bool,
    dot: bool,
}

impl AvatarStackItem {
    /// A person named `id`, shown by the initials of their `alt`.
    pub fn new(id: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            src: None,
            alt: None,
            name: None,
            fallback: None,
            tip: None,
            emoji: false,
            dim: false,
            dot: false,
        }
    }

    /// The picture: a path of the app's assets, a file or a URL.
    pub fn src(mut self, src: impl Into<SharedString>) -> Self {
        self.src = Some(src.into());
        self
    }

    /// The short name, whose initials stand in for a missing picture.
    pub fn alt(mut self, alt: impl Into<SharedString>) -> Self {
        self.alt = Some(alt.into());
        self
    }

    /// The name on the tooltip (`alt` when missing).
    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// The text in place of the initials.
    pub fn fallback(mut self, fallback: impl Into<SharedString>) -> Self {
        self.fallback = Some(fallback.into());
        self
    }

    /// The text of the tooltip, in place of `name` and `alt`.
    pub fn tip(mut self, tip: impl Into<SharedString>) -> Self {
        self.tip = Some(tip.into());
        self
    }

    /// The `fallback` is an emoji: it is drawn a size up from the initials
    /// ([`AvatarStackMetrics::emoji_font_size`]).
    pub fn emoji(mut self, emoji: bool) -> Self {
        self.emoji = emoji;
        self
    }

    /// Draws the face (the picture or the initials) faint, the circle as it is.
    pub fn dim(mut self, dim: bool) -> Self {
        self.dim = dim;
        self
    }

    /// Draws a dot at the circle's top right, which stays where it is as the circle lifts.
    pub fn dot(mut self, dot: bool) -> Self {
        self.dot = dot;
        self
    }

    /// The text of the tooltip.
    fn tooltip_text(&self) -> Option<SharedString> {
        self.tip.clone().or(self.name.clone()).or(self.alt.clone())
    }
}

/// The size of each circle in an [`AvatarStack`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum AvatarStackSize {
    /// 28px.
    Sm,
    /// 36px.
    Md,
    /// 44px.
    #[default]
    Lg,
    /// 56px.
    Xl,
}

impl AvatarStackSize {
    /// The diameter, the font size and its line height.
    fn metrics(self) -> (f32, f32, f32) {
        match self {
            AvatarStackSize::Sm => (28., 12., 16.),
            AvatarStackSize::Md => (36., 14., 20.),
            AvatarStackSize::Lg => (44., 16., 24.),
            AvatarStackSize::Xl => (56., 18., 28.),
        }
    }
}

/// How far each circle of an [`AvatarStack`] slides under the one before it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum AvatarStackOverlap {
    /// 8px.
    Sm,
    /// 12px.
    #[default]
    Md,
    /// 16px.
    Lg,
}

impl AvatarStackOverlap {
    fn px(self) -> f32 {
        match self {
            AvatarStackOverlap::Sm => 8.,
            AvatarStackOverlap::Md => 12.,
            AvatarStackOverlap::Lg => 16.,
        }
    }
}

/// The colors of an [`AvatarStack`], as [`AvatarStack::colors`] changes them.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct AvatarStackColors {
    /// The ground of the circles.
    pub circle: Hsla,
    /// The initials and the +N.
    pub text: Hsla,
    /// The 2px border of the circles and of the dot.
    pub border: Hsla,
    /// The 2px ring around the lifted circle. A transparent one draws none.
    pub ring: Hsla,
    /// The 2px ring around the +N circle while [`AvatarStack::more_open`].
    pub more_ring: Hsla,
    /// The +N under the pointer.
    pub more_hover_text: Hsla,
    /// The dot of [`AvatarStackItem::dot`].
    pub dot: Hsla,
    /// The tooltip's ground.
    pub tooltip_background: Hsla,
    /// The tooltip's text.
    pub tooltip_text: Hsla,
    /// The tooltip's border.
    pub tooltip_border: Hsla,
    /// The shadow of the lifted circle.
    pub lift_shadow: Vec<BoxShadow>,
}

impl AvatarStackColors {
    fn of(theme: &Theme) -> Self {
        let ring = theme.accent.opacity(0.4);
        Self {
            circle: theme.surface_hover,
            text: theme.text_secondary,
            border: theme.bg,
            ring,
            more_ring: ring,
            more_hover_text: theme.text_secondary,
            dot: hsla(SKY_400),
            tooltip_background: hsla(TOOLTIP),
            tooltip_text: hsla(0xffffff),
            tooltip_border: hsla(0xffffff).opacity(0.1),
            lift_shadow: ShadowSize::Xl.colored(hsla(0x000000).opacity(0.4)),
        }
    }
}

/// The sizes of an [`AvatarStack`] besides its circles', as [`AvatarStack::metrics`] changes them. They start as the
/// [`AvatarStackSize`] says.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct AvatarStackMetrics {
    /// The font size of the initials and of the +N, in px.
    pub font_size: f32,
    /// Their line height, in px.
    pub line_height: f32,
    /// The font size of an [`AvatarStackItem::emoji`], in px.
    pub emoji_font_size: f32,
    /// Its line height, in px.
    pub emoji_line_height: f32,
    /// The opacity of the face of an [`AvatarStackItem::dim`].
    pub dim_opacity: f32,
    /// How wide the dot is, with its border.
    pub dot_size: f32,
    /// The dot's border, in [`AvatarStackColors::border`].
    pub dot_border: f32,
    /// How far out of the circle's box, at its top right, the dot lies.
    pub dot_outset: f32,
    /// The corners of the tooltip.
    pub tooltip_radius: f32,
    /// The deferred priority of the tooltip with [`AvatarStack::tooltip_in_window`].
    pub tooltip_priority: usize,
}

impl AvatarStackMetrics {
    fn of(size: AvatarStackSize) -> Self {
        let (_, font_size, line_height) = size.metrics();
        // Tailwind's next size of text.
        let (emoji_font_size, emoji_line_height) = match size {
            AvatarStackSize::Sm => (14., 20.),
            AvatarStackSize::Md => (16., 24.),
            AvatarStackSize::Lg => (18., 28.),
            AvatarStackSize::Xl => (24., 32.),
        };
        Self {
            font_size,
            line_height,
            emoji_font_size,
            emoji_line_height,
            dim_opacity: 0.45,
            dot_size: 10.,
            dot_border: 2.,
            dot_outset: 1.,
            tooltip_radius: 11.2,
            tooltip_priority: 1,
        }
    }
}

/// How the tooltip of an [`AvatarStack`] comes and goes.
#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub enum AvatarStackTooltipMotion {
    /// EasyUI's: it grows and rises in, and shrinks and falls away, by a spring.
    #[default]
    Spring,
    /// It fades in over the tween, and goes at once.
    Fade(Tween),
}

type ClickHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App) + 'static>;
type Wrap = Box<dyn FnOnce(AnyElement, &mut Window, &mut App) -> AnyElement>;
type ColorsEdit = Box<dyn Fn(&mut AvatarStackColors)>;
type MetricsEdit = Box<dyn Fn(&mut AvatarStackMetrics)>;

/// Overlapping avatar circles; the hovered one lifts with a name tooltip, and a +N circle counts the rest.
///
/// ```no_run
/// use egpui::{AvatarStack, AvatarStackItem};
/// # fn view() -> impl gpui::IntoElement {
/// AvatarStack::new(
///     "team",
///     [
///         AvatarStackItem::new("1").name("Elena Rostova").alt("Elena"),
///         AvatarStackItem::new("2").name("Marcus Chen").alt("Marcus"),
///     ],
/// )
/// # }
/// ```
#[derive(IntoElement)]
pub struct AvatarStack {
    id: ElementId,
    avatars: Vec<AvatarStackItem>,
    max: usize,
    size: AvatarStackSize,
    overlap: AvatarStackOverlap,
    show_count: bool,
    show_tooltip: bool,
    on_click: Option<ClickHandler>,
    wrap_more: Option<Wrap>,
    more_open: bool,
    colors: Option<ColorsEdit>,
    metrics: Option<MetricsEdit>,
    tooltip_motion: AvatarStackTooltipMotion,
    tooltip_arrow: bool,
    tooltip_margin: Option<Pixels>,
    shadow_follows_lift: bool,
    animated: bool,
}

impl AvatarStack {
    /// A stack of `avatars`, showing at most 5.
    pub fn new(id: impl Into<ElementId>, avatars: impl IntoIterator<Item = AvatarStackItem>) -> Self {
        Self {
            id: id.into(),
            avatars: avatars.into_iter().collect(),
            max: 5,
            size: AvatarStackSize::default(),
            overlap: AvatarStackOverlap::default(),
            show_count: true,
            show_tooltip: true,
            on_click: None,
            wrap_more: None,
            more_open: false,
            colors: None,
            metrics: None,
            tooltip_motion: AvatarStackTooltipMotion::Spring,
            tooltip_arrow: true,
            tooltip_margin: None,
            shadow_follows_lift: false,
            animated: true,
        }
    }

    /// How many circles to show before the +N circle.
    pub fn max(mut self, max: usize) -> Self {
        self.max = max;
        self
    }

    /// The size of each circle.
    pub fn size(mut self, size: AvatarStackSize) -> Self {
        self.size = size;
        self
    }

    /// How far the circles overlap.
    pub fn overlap(mut self, overlap: AvatarStackOverlap) -> Self {
        self.overlap = overlap;
        self
    }

    /// Shows a +N circle for the avatars past `max`.
    pub fn show_count(mut self, show: bool) -> Self {
        self.show_count = show;
        self
    }

    /// Shows the name above the hovered circle.
    pub fn show_tooltip(mut self, show: bool) -> Self {
        self.show_tooltip = show;
        self
    }

    /// Runs `handler` with a circle's id when it is pressed. The +N circle is [`AvatarStack::wrap_more`]'s.
    pub fn on_click(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// Draws what `wrap` returns in the +N circle's place, given that circle: for the app to run something when it is
    /// pressed, or to hang a dropdown of the rest under it. The place is the circle's size, and the circle fills it.
    pub fn wrap_more<E: IntoElement>(
        mut self,
        wrap: impl FnOnce(AnyElement, &mut Window, &mut App) -> E + 'static,
    ) -> Self {
        self.wrap_more = Some(Box::new(move |circle, window, cx| {
            wrap(circle, window, cx).into_any_element()
        }));
        self
    }

    /// Draws a ring around the +N circle, as while its dropdown is open.
    pub fn more_open(mut self, open: bool) -> Self {
        self.more_open = open;
        self
    }

    /// Changes the theme's colors of the stack.
    pub fn colors(mut self, edit: impl Fn(&mut AvatarStackColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// Changes the sizes of what is in and around the circles.
    pub fn metrics(mut self, edit: impl Fn(&mut AvatarStackMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }

    /// How the tooltip comes and goes.
    pub fn tooltip_motion(mut self, motion: AvatarStackTooltipMotion) -> Self {
        self.tooltip_motion = motion;
        self
    }

    /// Whether the tooltip points down at its circle (it does by default).
    pub fn tooltip_arrow(mut self, arrow: bool) -> Self {
        self.tooltip_arrow = arrow;
        self
    }

    /// Draws the tooltip over what follows the stack, and keeps it `margin` inside the window's edges, for a stack
    /// by an edge or in a box that cuts what goes out of it.
    pub fn tooltip_in_window(mut self, margin: impl Into<Pixels>) -> Self {
        self.tooltip_margin = Some(margin.into());
        self
    }

    /// Whether [`AvatarStackColors::ring`] and [`AvatarStackColors::lift_shadow`] grow with the lift and fade as the
    /// circle comes down. By default they show only while the pointer is on the circle.
    pub fn shadow_follows_lift(mut self, follows: bool) -> Self {
        self.shadow_follows_lift = follows;
        self
    }

    /// Whether the circles and the tooltip move and grow (they do by default): without it they are where they end at
    /// once, as for a person who asked for less motion. A tooltip that fades
    /// ([`AvatarStackTooltipMotion::Fade`]) still fades.
    pub fn animated(mut self, animated: bool) -> Self {
        self.animated = animated;
        self
    }
}

/// How much a lifted circle grows and rises.
const LIFT_SCALE: f32 = 1.25;
const LIFT_Y: f32 = -6.;

/// Where a circle lifted by `scale` and raised by `y` is drawn, in whole device pixels at `scale_factor`: it grows by
/// the same whole number of them on each side and rises by a whole number of them, so its edges are not rounded to
/// and fro from frame to frame and its center stays over the resting circle's. Where the slot is between two device pixels, both edges
/// round the same way.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lift {
    /// How far the circle reaches out of its slot on each side, in px.
    grow: f32,
    /// How far down it is, in px (up is less than 0).
    rise: f32,
    /// Its width and height, in px.
    size: f32,
    /// How large it is drawn of the resting circle, for what is in it.
    scale: f32,
}

impl Lift {
    fn new(diameter: f32, scale: f32, y: f32, scale_factor: f32) -> Self {
        // GPUI's rounding to device pixels (half toward zero), which drew the circle before.
        let device = |logical: f32| {
            let value = logical * scale_factor;
            (value.abs() - 0.5).ceil().copysign(value)
        };
        let base = device(diameter).max(1.);
        let grow = device((diameter * scale - diameter) / 2.);
        let size = (base + 2. * grow).max(0.);
        Self {
            grow: grow / scale_factor,
            rise: device(y) / scale_factor,
            size: size / scale_factor,
            scale: size / base,
        }
    }
}

/// The text of an [`AvatarStackItem::emoji`], laid out as `child` is. An emoji of one character is drawn with the
/// middle of its glyph's shape at the middle of the line: each text system centers the box of the line's fonts' ascent
/// and descent, which the emoji's shape does not fill alike in every font (Segoe UI Emoji's is larger than the
/// sans's). Where the shape is not known (a text system that gives only the advance, as cosmic-text on Linux does) and
/// for a sequence of characters (ZWJ, a variation selector), `child` is drawn as it is.
struct EmojiCentered {
    text: SharedString,
    child: AnyElement,
}

impl EmojiCentered {
    /// The emoji's glyph and where its baseline starts, to draw it centered in `bounds`.
    fn glyph(&self, bounds: Bounds<Pixels>, window: &Window) -> Option<(Point<Pixels>, FontId, GlyphId, Pixels)> {
        let mut chars = self.text.chars();
        let character = chars.next()?;
        if chars.next().is_some() {
            return None;
        }
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let text_system = window.text_system();
        let line = text_system.shape_line(self.text.clone(), font_size, &[style.to_run(self.text.len())], None);
        let [run] = line.runs.as_slice() else {
            return None;
        };
        let mut glyphs = run.glyphs.iter();
        let glyph = glyphs.next()?;
        if glyphs.next().is_some() || !glyph.is_emoji {
            return None;
        }
        let shape = text_system.typographic_bounds(run.font_id, font_size, character).ok()?;
        Some((
            centered_baseline(bounds.center(), shape)?,
            run.font_id,
            glyph.id,
            font_size,
        ))
    }
}

/// Where the baseline of a glyph whose shape is `shape` (from its origin on the baseline, y up, as
/// `typographic_bounds` gives it) starts, for the shape's middle to be at `center`. None for a shape that is only the
/// advance (from the origin) or empty.
fn centered_baseline(center: Point<Pixels>, shape: Bounds<Pixels>) -> Option<Point<Pixels>> {
    if shape.size.width <= px(0.) || shape.size.height <= px(0.) || shape.origin == Point::default() {
        return None;
    }
    Some(point(
        center.x - shape.origin.x - shape.size.width / 2.,
        center.y + shape.origin.y + shape.size.height / 2.,
    ))
}

impl Element for EmojiCentered {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        match self.glyph(bounds, window) {
            Some((origin, font, glyph, size)) => {
                window.paint_emoji(origin, font, glyph, size).ok();
            }
            None => self.child.paint(window, cx),
        }
    }
}

/// `shadows` at `by` of their strength.
fn faded(shadows: &[BoxShadow], by: f32) -> Vec<BoxShadow> {
    let by = by.clamp(0., 1.);
    shadows
        .iter()
        .map(|shadow| BoxShadow {
            color: shadow.color.opacity(by),
            ..*shadow
        })
        .collect()
}

/// EasyUI's `getInitials`: the first letters of the first two words, `?` without a name.
fn initials(name: Option<&str>) -> String {
    let Some(name) = name else {
        return "?".into();
    };
    name.split_whitespace()
        .take(2)
        .filter_map(|word| word.chars().next())
        .flat_map(char::to_uppercase)
        .collect()
}

fn hsla(color: u32) -> Hsla {
    rgb(color).into()
}

const TOOLTIP: u32 = 0x121214;

impl RenderOnce for AvatarStack {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let theme = cx.theme().clone();
        let (diameter, ..) = self.size.metrics();
        let mut colors = AvatarStackColors::of(&theme);
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        let mut metrics = AvatarStackMetrics::of(self.size);
        if let Some(edit) = &self.metrics {
            edit(&mut metrics);
        }
        let step = diameter - self.overlap.px();
        let visible: Vec<_> = self.avatars.iter().take(self.max).cloned().collect();
        let remaining = self.avatars.len().saturating_sub(self.max);
        let count = (self.show_count && remaining > 0).then_some(remaining);
        let slots = visible.len() + usize::from(count.is_some());

        let hovered = window.use_keyed_state(child_id(&id, "hovered"), cx, |_, _| None::<usize>);
        let hovered_index = *hovered.read(cx);

        let scale_factor = window.scale_factor();
        let lift_spring = Spring::new(400., 25., 1.);

        let mut avatars: Vec<(usize, AnyElement)> = Vec::new();
        for (index, avatar) in visible.into_iter().enumerate() {
            let key = ElementId::NamedChild(Arc::new(child_id(&id, "avatar")), avatar.id.clone());
            let lifted = hovered_index == Some(index);
            let lift = |window: &mut Window, cx: &mut App, name: &'static str, to: f32| {
                if self.animated {
                    motion::animate(window, cx, child_id(&key, name), to, lift_spring)
                } else {
                    to
                }
            };
            let scale = lift(window, cx, "scale", if lifted { LIFT_SCALE } else { 1. });
            let y = lift(window, cx, "y", if lifted { LIFT_Y } else { 0. });

            let display = avatar.tooltip_text();
            let tooltip_shown = self.show_tooltip && lifted && display.is_some();
            // Where the tooltip is on its way: how large, how far down, how opaque.
            let tooltip = match self.tooltip_motion {
                AvatarStackTooltipMotion::Spring if self.animated => motion::presence(
                    window,
                    cx,
                    child_id(&key, "tooltip"),
                    tooltip_shown,
                    Spring::new(450., 25., 1.),
                )
                .map(|progress| {
                    let (k, y) = if tooltip_shown {
                        (motion::lerp(0.85, 1., progress), motion::lerp(6., 0., progress))
                    } else {
                        (motion::lerp(0.9, 1., progress), motion::lerp(4., 0., progress))
                    };
                    (k, y, progress.clamp(0., 1.))
                }),
                _ => tooltip_shown.then_some((1., 0., 1.)),
            };
            let fade = match self.tooltip_motion {
                AvatarStackTooltipMotion::Fade(tween) => Some(tween),
                _ => None,
            };
            let tooltip = tooltip.zip(display).map(|((k, y, opacity), name)| {
                // 22px tall at full size, its center 25px above the circle's top.
                let height = 22. * k;
                let body = div()
                    .relative()
                    .flex_none()
                    .whitespace_nowrap()
                    .rounded(px(metrics.tooltip_radius * k))
                    .bg(colors.tooltip_background)
                    .border_1()
                    .border_color(colors.tooltip_border)
                    .px(px(8. * k))
                    .py(px(2. * k))
                    .text_size(px(12. * k))
                    .line_height(px(16. * k))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.tooltip_text)
                    .tw_shadow_xl()
                    .debug_selector(|| "avatar-stack-tooltip".into())
                    .child(name)
                    .when(self.tooltip_arrow, |body| {
                        body.child(tooltip_arrow(k, colors.tooltip_background, colors.tooltip_border))
                    })
                    .opacity(opacity);
                let body = match fade {
                    Some(tween) => body
                        .with_animation(child_id(&key, "tooltip-fade"), tween.animation(), |body, delta| {
                            body.opacity(delta)
                        })
                        .into_any_element(),
                    None => body.into_any_element(),
                };
                // The bottom's height over the circle's top.
                let bottom = -25. + height / 2. + y;
                match self.tooltip_margin {
                    None => div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(bottom - height))
                        .flex()
                        .justify_center()
                        .child(body)
                        .into_any_element(),
                    Some(margin) => div()
                        .absolute()
                        .top_0()
                        .left(px(diameter / 2.))
                        .size_0()
                        .child(
                            deferred(
                                anchored()
                                    .anchor(Anchor::BottomCenter)
                                    .offset(point(px(0.), px(bottom)))
                                    .snap_to_window_with_margin(margin)
                                    .child(body),
                            )
                            .with_priority(metrics.tooltip_priority),
                        )
                        .into_any_element(),
                }
            });

            let drawn = Lift::new(diameter, scale, y, scale_factor);
            let initials_text: SharedString = avatar
                .fallback
                .clone()
                .unwrap_or_else(|| initials(avatar.alt.as_ref().map(|alt| alt.as_ref())).into());
            let dim = avatar.dim.then_some(metrics.dim_opacity);
            let fallback = {
                let text = initials_text.clone();
                let emoji = avatar.emoji;
                move || {
                    let text = if emoji {
                        EmojiCentered {
                            text: text.clone(),
                            child: text.clone().into_any_element(),
                        }
                        .into_any_element()
                    } else {
                        text.clone().into_any_element()
                    };
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .map(|face| match dim {
                            Some(dim) => face.child(div().opacity(dim).child(text)),
                            None => face.child(text),
                        })
                        .into_any_element()
                }
            };
            let photo = avatar
                .src
                .as_ref()
                .and_then(|src| photo::square_photo(child_id(&key, "photo"), src.clone(), window, cx));
            let face = match photo {
                Some(photo) => img(photo)
                    .size_full()
                    .rounded_full()
                    .object_fit(ObjectFit::Cover)
                    .with_fallback(fallback.clone())
                    .with_loading(fallback)
                    .when_some(dim, |photo, dim| photo.opacity(dim))
                    .into_any_element(),
                None => fallback(),
            };
            // How far up the circle is, of its lift.
            let up = if self.shadow_follows_lift {
                ((scale - 1.) / (LIFT_SCALE - 1.)).max(0.)
            } else if lifted {
                1.
            } else {
                0.
            };
            let ring = colors.ring.opacity(up.min(1.));
            let (font, line) = if avatar.emoji {
                (metrics.emoji_font_size, metrics.emoji_line_height)
            } else {
                (metrics.font_size, metrics.line_height)
            };
            let circle = div()
                .absolute()
                .left(px(-drawn.grow))
                .top(px(-drawn.grow + drawn.rise))
                .size(px(drawn.size))
                .rounded_full()
                .border_2()
                .border_color(colors.border)
                .bg(colors.circle)
                .shadow(if up > 0. {
                    faded(&colors.lift_shadow, up)
                } else {
                    Vec::new()
                })
                .cursor_pointer()
                .text_size(px(font * drawn.scale))
                .line_height(px(line * drawn.scale))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.text)
                .child(face)
                // `ring-2`, around the border; a spread shadow in GPUI would also tint the circle beneath.
                .when(ring.a > 0., |circle| {
                    circle.child(border_box(2.).child(focus::outline(px(drawn.size / 2.), 2., 0., ring)))
                });

            let dot = avatar.dot.then(|| {
                div()
                    .absolute()
                    .top(px(-metrics.dot_outset))
                    .right(px(-metrics.dot_outset))
                    .size(px(metrics.dot_size))
                    .rounded_full()
                    .border(px(metrics.dot_border))
                    .border_color(colors.border)
                    .bg(colors.dot)
                    .debug_selector({
                        let item = avatar.id.clone();
                        move || format!("avatar-stack-dot-{item}")
                    })
            });
            let hovered = hovered.clone();
            let on_click = self.on_click.clone();
            let item = avatar.id.clone();
            let selector = avatar.id.clone();
            let element = div()
                .id(key)
                .debug_selector(move || format!("avatar-stack-item-{selector}"))
                .absolute()
                .top_0()
                .left(px(index as f32 * step))
                .size(px(diameter))
                // Only the circle on top is hovered and pressed, and the wheel still scrolls what the stack is in.
                .block_mouse_except_scroll()
                .on_hover(move |over, _, cx| {
                    hovered.update(cx, |hovered, cx| {
                        if *over {
                            *hovered = Some(index);
                        } else if *hovered == Some(index) {
                            *hovered = None;
                        }
                        cx.notify();
                    })
                })
                .when_some(on_click, |element, on_click| {
                    element
                        .cursor_pointer()
                        .on_click(move |_, window, cx| on_click(&item, window, cx))
                })
                .child(circle)
                .children(dot)
                .children(tooltip)
                .into_any_element();
            avatars.push((index, element));
        }

        // EasyUI's `z-index`: the first circle on top, the +N circle (10) above them, the hovered one (50) above all.
        let mut layers: Vec<AnyElement> = Vec::new();
        let mut lifted = None;
        for (index, element) in avatars.into_iter().rev() {
            if hovered_index == Some(index) {
                lifted = Some(element);
            } else {
                layers.push(element);
            }
        }
        let count_circle = count.map(|remaining| {
            let wrap = self.wrap_more;
            let more_open = self.more_open;
            let circle = div()
                // GPUI keeps the hover of the text's color only for an element with an id. The stack's own id above
                // keeps two stacks apart.
                .id("avatar-stack-more")
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_2()
                .border_color(colors.border)
                .bg(colors.circle)
                .text_size(px(metrics.font_size))
                .line_height(px(metrics.line_height))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.text)
                .when(colors.more_hover_text != colors.text, |circle| {
                    let hover = colors.more_hover_text;
                    circle.hover(move |circle| circle.text_color(hover))
                })
                .when(wrap.is_some(), |circle| circle.cursor_pointer())
                .debug_selector(|| "avatar-stack-more".into())
                .child(format!("+{remaining}"))
                .when(more_open, |circle| {
                    circle.child(border_box(2.).child(focus::outline(px(diameter / 2.), 2., 0., colors.more_ring)))
                })
                .into_any_element();
            div()
                .absolute()
                .top_0()
                .left(px((slots - 1) as f32 * step))
                .size(px(diameter))
                .child(match wrap {
                    Some(wrap) => wrap(circle, window, cx),
                    None => circle,
                })
        });

        let width = if slots == 0 {
            0.
        } else {
            diameter + (slots - 1) as f32 * step
        };
        div()
            .id(id)
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(diameter))
            .children(layers)
            .children(count_circle)
            .children(lifted)
    }
}

/// The 8px square turned 45° under the tooltip, with its two lower edges bordered: a triangle pointing down.
fn tooltip_arrow(k: f32, ground: Hsla, border: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let center_x = f32::from(bounds.center().x);
            let bottom = f32::from(bounds.bottom());
            let half = 4. * std::f32::consts::SQRT_2 * k;
            // `-bottom-1` hangs the square's lower half below the tooltip: its center is on the bottom inside the border.
            let center_y = bottom;
            let at = |x: f32, y: f32| point(px(x), px(y));
            let mut fill = PathBuilder::fill();
            fill.move_to(at(center_x, center_y - half));
            fill.line_to(at(center_x + half, center_y));
            fill.line_to(at(center_x, center_y + half));
            fill.line_to(at(center_x - half, center_y));
            fill.close();
            if let Ok(path) = fill.build() {
                window.paint_path(path, ground);
            }
            let mut edge = PathBuilder::stroke(px(1.));
            edge.move_to(at(center_x + half - 0.7, center_y));
            edge.line_to(at(center_x, center_y + half - 0.7));
            edge.line_to(at(center_x - half + 0.7, center_y));
            if let Ok(path) = edge.build() {
                window.paint_path(path, border);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

#[cfg(test)]
mod tests {
    use gpui::TestBackgroundExecutorExt as _;
    use std::{cell::RefCell, rc::Rc};

    use gpui::{Modifiers, div, point, prelude::*, px};

    use super::{AvatarStack, AvatarStackItem, AvatarStackSize, Lift, centered_baseline, faded, initials};
    use crate::theme::shadow;

    // A circle a frame draws a pixel to one side and the next to the other shakes: it grows alike on each side and rises
    // in whole device pixels, at the sizes GPUI rounded it to before.
    #[test]
    fn a_lifted_circle_grows_alike_on_each_side_in_whole_device_pixels() {
        for scale_factor in [1f32, 1.25, 1.5, 2.] {
            let base = (36. * scale_factor).round();
            assert_eq!(
                Lift::new(36., 1., 0., scale_factor),
                Lift {
                    grow: 0.,
                    rise: 0.,
                    size: base / scale_factor,
                    scale: 1.,
                }
            );
            for step in 0..=40 {
                let scale = 0.95 + step as f32 / 100.;
                for y in [0., -2.3, -6.] {
                    let lift = Lift::new(36., scale, y, scale_factor);
                    let device = |logical: f32| logical * scale_factor;
                    let whole = |value: f32| (value - value.round()).abs() < 1e-3;
                    assert!(whole(device(lift.grow)) && whole(device(lift.rise)), "{lift:?}");
                    assert!(
                        (device(lift.size) - base - 2. * device(lift.grow)).abs() < 1e-3,
                        "{lift:?}"
                    );
                    assert!((lift.scale * base - device(lift.size)).abs() < 1e-3, "{lift:?}");
                }
            }
        }
        // 45px, rounded toward zero on each side as GPUI rounds its edges.
        assert_eq!(Lift::new(36., 1.25, -6., 1.).size, 44.);
    }

    // Which part of the glyph is its middle does not show in a test's window, which draws no glyphs.
    #[test]
    fn an_emoji_is_drawn_with_the_middle_of_its_shape_at_the_middle() {
        let shape = gpui::Bounds::new(point(px(1.), px(-2.)), gpui::size(px(14.), px(16.)));
        assert_eq!(
            centered_baseline(point(px(20.), px(20.)), shape),
            Some(point(px(12.), px(26.)))
        );
        // cosmic-text's: only the advance, from the origin.
        let advance = gpui::Bounds::new(point(px(0.), px(0.)), gpui::size(px(16.), px(16.)));
        assert_eq!(centered_baseline(point(px(20.), px(20.)), advance), None);
    }

    // The circle's center from frame to frame of its lift, in a stack that is not on a whole pixel.
    #[gpui::test]
    fn a_lifting_circle_keeps_its_center(cx: &mut gpui::TestAppContext) {
        let (_, mut cx) = cx.add_window_view(|_, _| crate::focus::Holder {
            draw: Rc::new(|| {
                div()
                    .pl(px(10.3))
                    .pt(px(20.7))
                    .child(
                        AvatarStack::new("s", [AvatarStackItem::new("a")])
                            .size(AvatarStackSize::Md)
                            .show_tooltip(false)
                            .colors(|c| c.circle = gpui::green()),
                    )
                    .into_any_element()
            }),
            keys: Default::default(),
        });
        let cx = &mut cx;
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.run_until_parked_with_frame();
            cx.update(|window, _| window.refresh());
            cx.run_until_parked_with_frame();
        };
        let circle = |cx: &mut gpui::VisualTestContext| {
            let quads = cx.update(|window, _| window.painted_quads());
            let quad = quads
                .iter()
                .find(|quad| quad.background == gpui::green().into())
                .expect("the circle");
            let bounds = quad.bounds;
            let center = point(
                (bounds.left().0 + bounds.right().0) / 2.,
                (bounds.top().0 + bounds.bottom().0) / 2.,
            );
            (bounds.size.width.0, bounds.size.height.0, center)
        };
        draw(cx);
        let (rest, _, at_rest) = circle(cx);
        let at = cx.debug_bounds("avatar-stack-item-a").expect("the circle").center();
        cx.simulate_mouse_move(at, None, Modifiers::none());
        let mut sizes = Vec::new();
        for _ in 0..40 {
            cx.background_executor()
                .advance_clock(std::time::Duration::from_millis(8));
            draw(cx);
            let (width, height, center) = circle(cx);
            assert_eq!(width, height);
            assert_eq!(center.x, at_rest.x);
            // It rises by whole device pixels.
            assert_eq!((center.y - at_rest.y).fract(), 0., "{center:?}");
            sizes.push(width);
        }
        // 36px at the test's scale factor of 2, lifted to 45 (90 device pixels).
        assert_eq!(rest, 72.);
        assert!(
            sizes.iter().any(|size| *size > 72.) && *sizes.last().unwrap() == 90.,
            "{sizes:?}"
        );
    }

    #[test]
    fn initials_take_the_first_two_words() {
        assert_eq!(initials(Some("Elena")), "E");
        assert_eq!(initials(Some("  marcus  chen lee ")), "MC");
        assert_eq!(initials(None), "?");
    }

    // Which text the tooltip says, and how strong a shadow that follows the lift is, do not show in a still picture.
    #[test]
    fn a_tip_replaces_the_name_and_a_shadow_fades_with_the_lift() {
        let item = AvatarStackItem::new("a").alt("Elena").name("Elena Rostova");
        assert_eq!(item.tooltip_text().unwrap(), "Elena Rostova");
        assert_eq!(
            item.tip("Elena, 2 days ago").tooltip_text().unwrap(),
            "Elena, 2 days ago"
        );

        let layers = [shadow(0., 20., 25., -5., gpui::black().opacity(0.4))];
        assert_eq!(faded(&layers, 0.5)[0].color.a, 0.2);
        assert_eq!(faded(&layers, 1.2)[0].color.a, 0.4);
        assert_eq!(faded(&layers, 0.)[0].color.a, 0.);
    }

    // What is under a circle does not show in a still picture: the wheel over one is to scroll what it is in.
    #[gpui::test]
    fn the_wheel_over_a_circle_scrolls_what_the_stack_is_in(cx: &mut gpui::TestAppContext) {
        let scroll = gpui::ScrollHandle::new();
        let (_, mut cx) = cx.add_window_view({
            let scroll = scroll.clone();
            move |_, _| crate::focus::Holder {
                draw: Rc::new(move || {
                    div()
                        .id("list")
                        .h(px(100.))
                        .overflow_y_scroll()
                        .track_scroll(&scroll)
                        .child(AvatarStack::new("s", [AvatarStackItem::new("a")]))
                        .child(div().h(px(300.)))
                        .into_any_element()
                }),
                keys: Default::default(),
            }
        });
        let cx = &mut cx;
        cx.run_until_parked_with_frame();
        let at = cx.debug_bounds("avatar-stack-item-a").expect("the circle").center();
        cx.simulate_event(gpui::ScrollEvent {
            position: at,
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-40.))),
            ..Default::default()
        });
        assert_eq!(scroll.offset().y, px(-40.));
    }

    // A still picture has no pointer over the +N, and two stacks in one window keep their own hover. An underline takes
    // the color of its text, which is how the color is read here.
    #[gpui::test]
    fn the_text_of_the_more_under_the_pointer_takes_the_hover_color(cx: &mut gpui::TestAppContext) {
        let (_, mut cx) = cx.add_window_view(|_, _| crate::focus::Holder {
            draw: Rc::new(|| {
                let stack = |id: &'static str| {
                    AvatarStack::new(id, ["a", "b"].map(AvatarStackItem::new))
                        .max(1)
                        .colors(|c| (c.text, c.more_hover_text) = (gpui::green(), gpui::red()))
                        .wrap_more(|circle, _, _| div().size_full().underline().child(circle))
                };
                div().child(stack("s")).child(stack("t")).into_any_element()
            }),
            keys: Default::default(),
        });
        let cx = &mut cx;
        cx.run_until_parked_with_frame();
        // The selector names the one painted last, the lower of the two.
        let lower = cx.debug_bounds("avatar-stack-more").expect("the +N circle");
        cx.simulate_mouse_move(lower.center(), None, Modifiers::none());
        cx.run_until_parked_with_frame();
        let mut lines = cx.update(|window, _| window.painted_underlines());
        lines.sort_by(|a, b| a.bounds.origin.y.0.total_cmp(&b.bounds.origin.y.0));
        assert_eq!(
            lines.iter().map(|line| line.color).collect::<Vec<_>>(),
            [gpui::green(), gpui::red()]
        );
    }

    // A press runs the handler with the circle's id (the left one where two overlap), and the +N circle is where
    // `wrap_more` puts it.
    #[gpui::test]
    fn a_press_tells_which_circle_and_the_app_wraps_the_more(cx: &mut gpui::TestAppContext) {
        let pressed = Rc::new(RefCell::new(Vec::new()));
        let (_, mut cx) = cx.add_window_view({
            let pressed = pressed.clone();
            move |_, _| crate::focus::Holder {
                draw: Rc::new(move || {
                    let (clicked, more) = (pressed.clone(), pressed.clone());
                    div()
                        .child(
                            AvatarStack::new("s", ["a", "b", "c"].map(AvatarStackItem::new))
                                .size(AvatarStackSize::Md)
                                .max(2)
                                .on_click(move |id, _, _| clicked.borrow_mut().push(id.to_string()))
                                .wrap_more(move |circle, _, _| {
                                    div()
                                        .id("more")
                                        .size_full()
                                        .on_click(move |_, _, _| more.borrow_mut().push("+".into()))
                                        .child(circle)
                                }),
                        )
                        .into_any_element()
                }),
                keys: Default::default(),
            }
        });
        let cx = &mut cx;
        cx.run_until_parked_with_frame();
        let a = cx.debug_bounds("avatar-stack-item-a").expect("the first circle");
        let b = cx.debug_bounds("avatar-stack-item-b").expect("the second circle");
        assert_eq!(b.left() - a.left(), px(24.));
        let more = cx.debug_bounds("avatar-stack-more").expect("the +N circle");
        assert_eq!(more.left() - a.left(), px(48.));
        for at in [
            point(a.right() - px(3.), a.center().y),
            point(b.right() - px(20.), b.center().y),
            point(more.right() - px(3.), more.center().y),
        ] {
            cx.simulate_click(at, Modifiers::none());
        }
        assert_eq!(*pressed.borrow(), ["a", "b", "+"]);
    }
}
