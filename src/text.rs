//! Text set as CSS sets it where GPUI's own text cannot: letter spacing (`letter-spacing`, Tailwind's
//! `tracking-*`), and rows of text of different sizes on one baseline (`items-baseline`).
//!
//! # Letter spacing
//!
//! [`TrackedText`] is text with CSS's `letter-spacing`: its font, size, weight, features, line height, alignment and
//! color come from the text style, as for plain text. It is one line by default; [`TrackedText::wrap`] breaks it into
//! lines at the width of its box, and [`TrackedText::truncate`] cuts it with "…" there (Tailwind's `truncate`).
//!
//! ```no_run
//! use egpui::text::TrackedText;
//! use gpui::{ParentElement, Styled, div, px};
//! // `text-[22px] font-semibold tracking-[-0.03em]`
//! div()
//!     .text_size(px(22.))
//!     .font_weight(gpui::FontWeight::SEMIBOLD)
//!     .child(TrackedText::new("37.2%", -0.03));
//! // `tracking-tight` on a paragraph that wraps, and on a title cut with "…"
//! div().w(px(240.)).child(TrackedText::new("A long description that wraps.", -0.025).wrap());
//! div().w(px(160.)).child(TrackedText::new("A title too long for its box", -0.025).truncate());
//! ```
//!
//! # Baselines
//!
//! GPUI's text gives taffy no baseline, so `items_baseline()` lines the items' bottoms up. To put text of different
//! sizes on one baseline, lay the row out with `items_start()` and give each item the top margin
//! [`baseline_margins`] works out from where each item's baseline is ([`baseline`], [`mono_baseline`]):
//!
//! ```no_run
//! use egpui::text::{baseline, baseline_margins};
//! use gpui::{ParentElement, Styled, div, px};
//! // `flex items-baseline`: a 22px number on a 33px line and 13px words on a 19.5px line.
//! let [number, words] = baseline_margins([baseline(22., 33.), baseline(13., 19.5)]);
//! div()
//!     .flex()
//!     .items_start()
//!     .child(div().mt(number).text_size(px(22.)).line_height(px(33.)).child("37.2%"))
//!     .child(div().mt(words).text_size(px(13.)).line_height(px(19.5)).child("overall conversion"));
//! ```

use std::cell::Cell;
use std::sync::Arc;

use gpui::{
    App, AvailableSpace, Bounds, Div, Element, ElementId, FontFeatureTag, FontFeatures, FontId, GlobalElementId,
    GlyphId, Hsla, InspectorElementId, LayoutId, ParentElement, Pixels, Point, SharedString, Size, Styled, TextAlign,
    TextRun, Window, div, point, px, size,
};

/* ------------------------------ letter spacing ------------------------------ */

/// Text with CSS's `letter-spacing` (Tailwind's `tracking-*`) after each character, the last one too, as Chrome puts
/// it. The font, size, weight, features, line height, alignment and color come from the text style, as for plain
/// text. By default the element is one line, as wide as the spaced line and as tall as the line height; [`wrap`]
/// and [`truncate`] make it take the width of its box.
///
/// [`wrap`]: TrackedText::wrap
/// [`truncate`]: TrackedText::truncate
///
/// GPUI's text has no letter spacing. The line is shaped whole, so the font's kerning stays, and each glyph
/// is painted after the spacing of the characters before it. The common ligatures (`liga`, `clig`) are turned off
/// while the spacing is not 0, as Chrome turns them off. A `div` per character would not do: GPUI rounds the width
/// of a text up to a whole pixel, which adds up along the characters (about 3.7px over 7 characters).
///
/// Underlines, strikethroughs and the text's background are not painted.
pub struct TrackedText {
    text: SharedString,
    spacing: Spacing,
    fit: Fit,
}

/// How a [`TrackedText`] fits its box.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fit {
    /// One line as wide as the text, which does not shrink.
    Line,
    /// Lines broken at the box's width (`white-space: normal`).
    Wrap,
    /// One line cut with "…" at the box's width (`truncate`).
    Truncate,
}

/// How far apart [`TrackedText`] spaces its characters.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Spacing {
    /// A fraction of the font size (`tracking-[-0.03em]`).
    Em(f32),
    /// Pixels (`tracking-[0.1px]`).
    Px(Pixels),
}

impl TrackedText {
    /// `text` with `em` of the font size after each character: `tracking-tight` is -0.025, `tracking-[0.18em]` is
    /// 0.18.
    pub fn new(text: impl Into<SharedString>, em: f32) -> Self {
        Self {
            text: text.into(),
            spacing: Spacing::Em(em),
            fit: Fit::Line,
        }
    }

    /// `text` with `spacing` pixels after each character (`tracking-[0.1px]`).
    pub fn px(text: impl Into<SharedString>, spacing: Pixels) -> Self {
        Self {
            text: text.into(),
            spacing: Spacing::Px(spacing),
            fit: Fit::Line,
        }
    }

    /// Breaks the text into lines at the width of its box, as CSS does (`white-space: normal`): after spaces, with a
    /// word wider than the box on a line of its own, and a new line at each `\n`. The element is as wide as its
    /// widest line and as tall as its lines. As a flex item it shrinks below its unbroken width only with `min_w_0`
    /// on it or its box, as GPUI's own text does.
    pub fn wrap(mut self) -> Self {
        self.fit = Fit::Wrap;
        self
    }

    /// Cuts the line with "…" at the width of its box, as Tailwind's `truncate` does. The element is as wide as the
    /// line, or as its box when the box is narrower, and shrinks to nothing.
    pub fn truncate(mut self) -> Self {
        self.fit = Fit::Truncate;
        self
    }
}

/// A flex `div` with text `size` px high, holding a [`TrackedText`] of `text` with `em` of the size after each
/// character: the font, weight, color and the like are set on the `div`, and other children can follow the text.
pub(crate) fn tracked(text: &str, size: f32, em: f32) -> Div {
    div()
        .flex()
        .flex_none()
        .text_size(px(size))
        .child(TrackedText::new(text.to_string(), em))
}

/// A paragraph of a [`TrackedText`]: its line and which of its characters are spaces, where it may break.
#[derive(Debug)]
struct Paragraph {
    line: TrackedLine,
    spaces: Vec<bool>,
}

impl Paragraph {
    /// The lines the paragraph takes at `width` (none: as wide as it is), each `start..end` in characters.
    fn lines(&self, width: Option<Pixels>) -> Vec<(usize, usize)> {
        break_lines(&self.line.starts, &self.spaces, width)
    }

    /// How wide the characters `start..end` are, with the spacing after each.
    fn width(&self, (start, end): (usize, usize)) -> Pixels {
        self.line.starts[end] - self.line.starts[start]
    }
}

/// What a [`TrackedText`] shaped in its layout: its paragraphs, line height and "…".
pub struct TrackedTextLayout {
    paragraphs: Arc<Vec<Paragraph>>,
    line_height: Pixels,
    /// "…" in the text's font, for [`Fit::Truncate`].
    ellipsis: Option<TrackedLine>,
}

impl Element for TrackedText {
    type RequestLayoutState = TrackedTextLayout;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, TrackedTextLayout) {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        // As GPUI's own text takes it, not rounded.
        let line_height = style.line_height.to_pixels(font_size.into(), window.rem_size());
        let spacing = match self.spacing {
            Spacing::Em(em) => font_size * em,
            Spacing::Px(spacing) => spacing,
        };
        let mut shape = |text: SharedString| {
            let line = TrackedLine::shape(window, text.clone(), font_size, style.to_run(text.len()), spacing);
            Paragraph {
                spaces: text.chars().map(char::is_whitespace).collect(),
                line,
            }
        };
        let paragraphs: Vec<Paragraph> = match self.fit {
            Fit::Wrap => self
                .text
                .split('\n')
                .map(|text| shape(text.to_string().into()))
                .collect(),
            Fit::Line | Fit::Truncate => vec![shape(self.text.clone())],
        };
        let ellipsis = (self.fit == Fit::Truncate)
            .then(|| TrackedLine::shape(window, "…".into(), font_size, style.to_run("…".len()), spacing));
        let paragraphs = Arc::new(paragraphs);
        let layout = match self.fit {
            Fit::Line => {
                let style = gpui::Style {
                    size: size(paragraphs[0].line.width.into(), line_height.into()),
                    flex_shrink: 0.,
                    ..Default::default()
                };
                window.request_layout(style, [], cx)
            }
            Fit::Wrap => {
                let paragraphs = paragraphs.clone();
                let last: Cell<Option<(Option<Pixels>, Size<Pixels>)>> = Cell::new(None);
                window.request_measured_layout(gpui::Style::default(), move |known, available, window, _| {
                    // As GPUI's own text measures itself (`elements/text.rs`), so that it takes the same width in any
                    // layout: broken at the width the layout gives or offers, and where the layout asks for the
                    // content's width, the size it was last laid out at (unbroken at first). A shrinking flex item
                    // takes `min_w_0` to break, as for GPUI's text.
                    let width = known.width.or(match available.width {
                        AvailableSpace::Definite(width) => Some(width),
                        AvailableSpace::MinContent | AvailableSpace::MaxContent => None,
                    });
                    let measured = match last.get() {
                        Some((at, measured)) if width.is_none() || width == at => measured,
                        _ => {
                            let (mut widest, mut lines) = (px(0.), 0);
                            for paragraph in paragraphs.iter() {
                                for line in paragraph.lines(width) {
                                    widest = widest.max(paragraph.width(line));
                                    lines += 1;
                                }
                            }
                            let measured = size(ceil_to_device_pixel(widest, window), line_height * lines as f32);
                            last.set(Some((width, measured)));
                            measured
                        }
                    };
                    size(
                        known.width.unwrap_or(measured.width),
                        known.height.unwrap_or(measured.height),
                    )
                })
            }
            Fit::Truncate => {
                let whole = paragraphs[0].line.width;
                let mut style = gpui::Style::default();
                style.min_size.width = px(0.).into();
                window.request_measured_layout(style, move |known, available, window, _| {
                    let whole = ceil_to_device_pixel(whole, window);
                    let width = match available.width {
                        AvailableSpace::Definite(available) => whole.min(available),
                        AvailableSpace::MinContent | AvailableSpace::MaxContent => whole,
                    };
                    size(known.width.unwrap_or(width), known.height.unwrap_or(line_height))
                })
            }
        };
        let shaped = TrackedTextLayout {
            paragraphs,
            line_height,
            ellipsis,
        };
        (layout, shaped)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut TrackedTextLayout,
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        shaped: &mut TrackedTextLayout,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) {
        let style = window.text_style();
        let (color, line_height) = (style.color, shaped.line_height);
        // GPUI rounds each edge of the box to a device pixel, so the box can be up to one narrower than the text
        // measured: a line that fit when measured still fits.
        let width = bounds.size.width + px(1. / window.scale_factor());
        let shift = |width: Pixels| match style.text_align {
            TextAlign::Left => px(0.),
            TextAlign::Center => (bounds.size.width - width) / 2.,
            TextAlign::Right => bounds.size.width - width,
        };
        match self.fit {
            Fit::Line => shaped.paragraphs[0]
                .line
                .paint(bounds.origin, line_height, color, window),
            Fit::Wrap => {
                let mut top = bounds.origin.y;
                for paragraph in shaped.paragraphs.iter() {
                    let line = &paragraph.line;
                    for (start, end) in paragraph.lines(Some(width)) {
                        let x = bounds.origin.x + shift(paragraph.width((start, end))) - line.starts[start];
                        let origin = point(x, top + line.baseline_in(line_height));
                        line.paint_glyphs(origin, color, window, |glyph| (start..end).contains(&glyph.char_index));
                        top += line_height;
                    }
                }
            }
            Fit::Truncate => {
                let line = &shaped.paragraphs[0].line;
                let ellipsis = shaped.ellipsis.as_ref().expect("shaped for Fit::Truncate");
                let Some(kept) = cut_at(&line.starts, ellipsis.width, width) else {
                    line.paint(
                        point(bounds.origin.x + shift(line.width), bounds.origin.y),
                        line_height,
                        color,
                        window,
                    );
                    return;
                };
                let x = bounds.origin.x + shift(line.starts[kept] + ellipsis.width);
                let baseline = bounds.origin.y + line.baseline_in(line_height);
                line.paint_glyphs(point(x, baseline), color, window, |glyph| glyph.char_index < kept);
                ellipsis.paint_on_baseline(point(x + line.starts[kept], baseline), color, window);
            }
        }
    }
}

/// `width` rounded up to a whole device pixel: GPUI rounds each edge of a box to one, and a box as wide as a whole number
/// of them keeps its width.
fn ceil_to_device_pixel(width: Pixels, window: &Window) -> Pixels {
    let scale = window.scale_factor();
    (width * scale).ceil() / scale
}

/// The lines a paragraph whose characters start at `starts` (and end at its last) breaks into at `width`, as CSS
/// breaks text: after spaces, with a word wider than `width` on a line of its own. Each line is the characters
/// `start..end`, without the spaces it ends with; none breaks where `width` is none.
fn break_lines(starts: &[Pixels], spaces: &[bool], width: Option<Pixels>) -> Vec<(usize, usize)> {
    // Layout hands back the width it was given as the content's: a little slack keeps that from breaking a line.
    let fits = |start: usize, end: usize| width.is_none_or(|width| starts[end] - starts[start] <= width + px(0.01));
    let count = spaces.len();
    let mut lines = Vec::new();
    let mut start = 0;
    loop {
        let (mut end, mut next) = (start, start);
        while next < count {
            let mut word_end = next;
            while word_end < count && !spaces[word_end] {
                word_end += 1;
            }
            let fit = fits(start, word_end);
            if !fit && end > start {
                break;
            }
            end = word_end;
            next = word_end;
            while next < count && spaces[next] {
                next += 1;
            }
            if !fit {
                break;
            }
        }
        lines.push((start, end));
        if next >= count {
            return lines;
        }
        start = next;
    }
}

/// How many characters of a line whose characters start at `starts` stay before "…" `ellipsis` wide, for the line
/// to fit in `width`; none when the whole line fits.
fn cut_at(starts: &[Pixels], ellipsis: Pixels, width: Pixels) -> Option<usize> {
    let whole = *starts.last()?;
    if whole <= width + px(0.01) {
        return None;
    }
    Some(
        starts[..starts.len() - 1]
            .partition_point(|&start| start + ellipsis <= width)
            .saturating_sub(1),
    )
}

/// A line of text shaped with CSS's `letter-spacing`, as [`TrackedText`] lays it out and paints it, to measure and
/// paint where an element cannot be laid out (on a `canvas`, in a 3D scene, broken into lines).
#[derive(Clone, Debug, Default)]
pub struct TrackedLine {
    /// Each glyph, at its x with the spacing of the characters before it.
    pub glyphs: Vec<TrackedGlyph>,
    /// Where each character starts, with the spacing of the characters before it, and last where the line ends,
    /// with the spacing after its last character.
    pub starts: Vec<Pixels>,
    /// The width with the spacing, the last character's too.
    pub width: Pixels,
    /// The font's ascent at the size.
    pub ascent: Pixels,
    /// The font's descent at the size.
    pub descent: Pixels,
    /// The size the line was shaped at.
    pub font_size: Pixels,
}

/// A glyph of a [`TrackedLine`].
#[derive(Clone, Copy, Debug)]
pub struct TrackedGlyph {
    /// The font it is drawn from (a fallback font for a character the line's font does not have).
    pub font_id: FontId,
    /// The glyph in that font.
    pub id: GlyphId,
    /// Whether it is an emoji, painted in its own colors.
    pub is_emoji: bool,
    /// The character (counted from 0) the glyph starts at.
    pub char_index: usize,
    /// Its place from the line's start on the baseline, with the spacing of the characters before it.
    pub position: Point<Pixels>,
}

impl TrackedLine {
    /// Shapes `text` in `run`'s font (its length is taken from `text`) at `font_size`, with `spacing` after each
    /// character.
    pub fn shape(
        window: &mut Window,
        text: SharedString,
        font_size: Pixels,
        mut run: TextRun,
        spacing: Pixels,
    ) -> Self {
        if text.is_empty() {
            return Self {
                starts: vec![px(0.)],
                font_size,
                ..Default::default()
            };
        }
        if spacing != px(0.) {
            run.font.features = without_common_ligatures(&run.font.features);
        }
        run.len = text.len();
        let line = window.text_system().shape_line(text.clone(), font_size, &[run], None);
        let char_bytes: Vec<usize> = text.char_indices().map(|(byte, _)| byte).collect();
        let starts = char_bytes
            .iter()
            .enumerate()
            .map(|(index, &byte)| line.x_for_index(byte) + spacing * index as f32)
            .chain([line.width + spacing * char_bytes.len() as f32])
            .collect();
        let glyphs = line
            .runs
            .iter()
            .flat_map(|run| run.glyphs.iter().map(move |glyph| (run.font_id, glyph)))
            .map(|(font_id, glyph)| {
                let char_index = char_index_at(&char_bytes, glyph.index);
                TrackedGlyph {
                    font_id,
                    id: glyph.id,
                    is_emoji: glyph.is_emoji,
                    char_index,
                    position: point(glyph.position.x + spacing * char_index as f32, glyph.position.y),
                }
            })
            .collect();
        Self {
            glyphs,
            starts,
            width: line.width + spacing * char_bytes.len() as f32,
            ascent: line.ascent,
            descent: line.descent,
            font_size,
        }
    }

    /// Where the baseline is in a line box `line_height` high, as GPUI puts it: the space the line's ascent and
    /// descent leave split above and below.
    pub fn baseline_in(&self, line_height: Pixels) -> Pixels {
        (line_height - self.ascent - self.descent) / 2. + self.ascent
    }

    /// Paints the line in a line box `line_height` high whose top left corner is `origin`.
    pub fn paint(&self, origin: Point<Pixels>, line_height: Pixels, color: Hsla, window: &mut Window) {
        self.paint_on_baseline(point(origin.x, origin.y + self.baseline_in(line_height)), color, window);
    }

    /// Paints the line with its start on the baseline at `origin`.
    pub fn paint_on_baseline(&self, origin: Point<Pixels>, color: Hsla, window: &mut Window) {
        self.paint_glyphs(origin, color, window, |_| true);
    }

    /// Paints the glyphs `keep` takes, the line's start on the baseline at `origin`.
    pub fn paint_glyphs(
        &self,
        origin: Point<Pixels>,
        color: Hsla,
        window: &mut Window,
        keep: impl Fn(&TrackedGlyph) -> bool,
    ) {
        for glyph in self.glyphs.iter().filter(|glyph| keep(glyph)) {
            let at = origin + glyph.position;
            let _ = if glyph.is_emoji {
                window.paint_emoji(at, glyph.font_id, glyph.id, self.font_size)
            } else if color.a > 0. {
                window.paint_glyph(at, glyph.font_id, glyph.id, self.font_size, color)
            } else {
                Ok(())
            };
        }
    }
}

/// The character (counted from 0) that starts at or holds the byte `index`, given where each character starts.
fn char_index_at(char_bytes: &[usize], index: usize) -> usize {
    char_bytes.partition_point(|&byte| byte <= index).saturating_sub(1)
}

/// Common ligatures.
const LIGA: FontFeatureTag = FontFeatureTag::expect_valid(*b"liga");
/// Contextual ligatures.
const CLIG: FontFeatureTag = FontFeatureTag::expect_valid(*b"clig");

/// `features` with the common ligatures (`liga`, `clig`) turned off, unless they are set: Chrome turns them off where
/// the letter spacing is not 0.
fn without_common_ligatures(features: &FontFeatures) -> FontFeatures {
    let mut list = features.tag_value_list().to_vec();
    for tag in [LIGA, CLIG] {
        if !list.iter().any(|(set, _)| *set == tag) {
            list.push((tag, 0));
        }
    }
    FontFeatures::new(list)
}

/* --------------------------------- baselines -------------------------------- */

/// How far below the top of its line box a line of Geist (the theme's `font_sans`) has its baseline, given its font
/// size and line height in pixels: half the line height plus 0.355 em, as Geist's ascent is 1.005 em and its descent
/// 0.295 em. Chrome and GPUI both put the space the ascent and descent leave half above and half below.
pub fn baseline(font_size: f32, line_height: f32) -> f32 {
    line_height / 2. + (1.005 - 0.295) / 2. * font_size
}

/// [`baseline`] for JetBrains Mono (the theme's `font_mono`), whose ascent is 1.02 em and descent 0.3 em: half the
/// line height plus 0.36 em.
pub fn mono_baseline(font_size: f32, line_height: f32) -> f32 {
    line_height / 2. + (1.02 - 0.3) / 2. * font_size
}

/// The top margins that put the baselines of a row's items on one line, as CSS's `items-baseline` does, given how
/// far below each item's top its first baseline is ([`baseline`]). GPUI's text gives taffy no baseline, so
/// `items_baseline()` lines the items' bottoms up instead: lay the row out with `items_start()` and these margins.
pub fn baseline_margins<const N: usize>(baselines: [f32; N]) -> [Pixels; N] {
    let top = baselines.iter().copied().fold(0., f32::max);
    baselines.map(|b| px(top - b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_glyph_belongs_to_the_character_it_starts_at() {
        // "aé b": `é` takes two bytes.
        let char_bytes = [0, 1, 3, 4];
        assert_eq!(char_index_at(&char_bytes, 0), 0);
        assert_eq!(char_index_at(&char_bytes, 1), 1);
        assert_eq!(char_index_at(&char_bytes, 3), 2);
        assert_eq!(char_index_at(&char_bytes, 4), 3);
        // A byte inside a character belongs to it.
        assert_eq!(char_index_at(&char_bytes, 2), 1);
    }

    #[test]
    fn ligatures_are_turned_off_unless_set() {
        const TNUM: FontFeatureTag = FontFeatureTag::expect_valid(*b"tnum");
        let set = FontFeatures::new([(TNUM, 1), (LIGA, 1)]);
        let features = without_common_ligatures(&set);
        assert_eq!(features.tag_value_list(), &[(TNUM, 1), (LIGA, 1), (CLIG, 0)]);
    }

    // Where the lines break and where "…" comes are worked out by hand: easy to break unseen.
    #[test]
    fn lines_break_after_spaces_as_css_breaks_them() {
        // "ab cd efgh": each character 10px wide with its spacing.
        let text = "ab cd efgh";
        let starts: Vec<Pixels> = (0..=text.len()).map(|i| px(10. * i as f32)).collect();
        let spaces: Vec<bool> = text.chars().map(char::is_whitespace).collect();
        let lines = |width: Option<f32>| break_lines(&starts, &spaces, width.map(px));
        assert_eq!(lines(None), [(0, 10)]);
        // "ab cd" is 50px: it fits in 50, and the space after it starts no line.
        assert_eq!(lines(Some(50.)), [(0, 5), (6, 10)]);
        assert_eq!(lines(Some(49.)), [(0, 2), (3, 5), (6, 10)]);
        // A word wider than the width keeps a line of its own.
        assert_eq!(lines(Some(0.)), [(0, 2), (3, 5), (6, 10)]);
        assert_eq!(break_lines(&[px(0.)], &[], Some(px(10.))), [(0, 0)]);
    }

    #[test]
    fn the_line_is_cut_where_the_ellipsis_still_fits() {
        let starts: Vec<Pixels> = (0..=6).map(|i| px(10. * i as f32)).collect();
        assert_eq!(cut_at(&starts, px(8.), px(60.)), None);
        // 3 characters (30px) and "…" (8px) fit in 39px, 4 do not.
        assert_eq!(cut_at(&starts, px(8.), px(39.)), Some(3));
        assert_eq!(cut_at(&starts, px(8.), px(5.)), Some(0));
    }

    #[test]
    fn baselines_line_up_on_the_lowest() {
        // `text-[22px]` and `text-[13px]` with `line-height: 1.5`, as in EasyUI's Funnel Chart: easyui.site draws
        // the smaller text's content box 9px lower (79.8 and 88.8, the ascents 22.11 and 13.07 apart). Their line
        // boxes, 2.2 and 1.3 above the content boxes, are 9.945 apart.
        let [number, words] = baseline_margins([baseline(22., 33.), baseline(13., 19.5)]);
        assert_eq!(number, px(0.));
        assert!((f32::from(words) - 9.945).abs() < 1e-4, "{words:?}");
        assert!((mono_baseline(10., 15.) - baseline(10., 15.) - 0.05).abs() < 1e-5);
    }
}
