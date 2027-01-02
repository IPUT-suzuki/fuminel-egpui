//! How a [`TextInput`] is laid out and painted: its text shaped into lines, the selection on their ground, the
//! IME's text underlined, and the cursor.
//!
//! Adapted from Gasho.GPUI's `ui/input.rs` (4rtofl, MPL-2.0).

use std::{cell::RefCell, ops::Range, rc::Rc};

use gpui::{
    App, AvailableSpace, Bounds, ContentMask, DispatchPhase, Element, ElementId, ElementInputHandler, Entity, Font,
    GlobalElementId, Hitbox, HitboxBehavior, Hsla, LayoutId, LongPressEvent, MouseDownEvent, PaintQuad, Pixels, Point,
    SharedString, Style, TextAlign, TextRun, TouchPhase, UnderlineStyle, Window, WrappedLine, fill, point, px,
    relative, size,
};

use super::{TextInput, default_colors, marks};
use crate::theme::ActiveTheme;

/// How the text was painted, to shape it again before the next paint.
#[derive(Clone)]
pub(crate) struct PaintMetrics {
    pub origin: Point<Pixels>,
    pub width: Pixels,
    pub font_size: Pixels,
    pub line_height: Pixels,
    pub font: Font,
}

/// Shapes `text` as the field paints it, for finding places in it.
pub(crate) fn shape(window: &mut Window, text: String, metrics: &PaintMetrics, wrap: bool) -> Vec<WrappedLine> {
    let run = TextRun {
        len: text.len(),
        font: metrics.font.clone(),
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_text(
            text.into(),
            metrics.font_size,
            &[run],
            wrap.then_some(metrics.width),
            None,
        )
        .map(|lines| lines.into_vec())
        .unwrap_or_default()
}

/// The lines of a field as painted: one for each line of its text, wrapped to the field's width. Offsets are in
/// the text as drawn (a password field's dots).
pub(crate) struct Layout {
    pub lines: Vec<WrappedLine>,
    pub origin: Point<Pixels>,
    pub line_height: Pixels,
    /// Whether the placeholder was painted in place of the empty text.
    pub placeholder: bool,
}

impl Layout {
    fn rows(line: &WrappedLine) -> usize {
        line.wrap_boundaries().len() + 1
    }

    fn height(&self, line: &WrappedLine) -> Pixels {
        self.line_height * Self::rows(line) as f32
    }

    pub fn total_visual_lines(&self) -> usize {
        if self.placeholder || self.lines.is_empty() {
            return 1;
        }
        self.lines.iter().map(Self::rows).sum::<usize>().max(1)
    }

    /// The offset in its line where a soft wrap breaks it.
    fn wrap_boundary_offset(line: &WrappedLine, boundary_ix: usize) -> Option<usize> {
        let boundary = line.wrap_boundaries().get(boundary_ix)?;
        let run = line.runs().get(boundary.run_ix)?;
        let glyph = run.glyphs.get(boundary.glyph_ix)?;
        Some(glyph.index)
    }

    pub fn is_on_first_visual_line(&self, offset: usize, preferred_row: Option<usize>) -> bool {
        self.placeholder || self.position_with_row(offset, preferred_row).1 == 0
    }

    pub fn is_on_last_visual_line(&self, offset: usize, preferred_row: Option<usize>) -> bool {
        self.placeholder || self.position_with_row(offset, preferred_row).1 + 1 >= self.total_visual_lines()
    }

    /// Where the offset is from the origin, and which visual row it lies on. `preferred_row` breaks the tie where
    /// the end of row `r` and the start of row `r + 1` are one offset.
    pub fn position_with_row(&self, offset: usize, preferred_row: Option<usize>) -> (Point<Pixels>, usize) {
        if self.placeholder {
            return (point(px(0.), px(0.)), 0);
        }
        let mut start = 0;
        let mut base_row = 0;
        let mut y = px(0.);
        for line in &self.lines {
            let rows = Self::rows(line);
            let end = start + line.len();
            if offset <= end {
                let local = offset - start;
                if let Some(preferred) = preferred_row
                    && preferred >= base_row
                    && preferred < base_row + rows
                {
                    let sub = preferred - base_row;
                    if sub > 0 && Self::wrap_boundary_offset(line, sub - 1) == Some(local) {
                        return (point(px(0.), y + self.line_height * sub as f32), preferred);
                    }
                }
                let at = line.position_for_index(local, self.line_height).unwrap_or_default();
                let sub = ((at.y / self.line_height).floor().max(0.) as usize).min(rows - 1);
                return (point(at.x, y + at.y), base_row + sub);
            }
            start = end + 1;
            base_row += rows;
            y += self.height(line);
        }
        (point(px(0.), y), base_row.saturating_sub(1))
    }

    /// Where the offset is, from the origin.
    pub fn position(&self, offset: usize) -> Point<Pixels> {
        self.position_with_row(offset, None).0
    }

    /// The offset and the visual row closest to a point from the origin.
    pub fn offset_and_row(&self, at: Point<Pixels>) -> (usize, usize) {
        if self.placeholder || self.lines.is_empty() {
            return (0, 0);
        }
        let mut start = 0;
        let mut base_row = 0;
        let mut y = px(0.);
        let last = self.lines.len() - 1;
        for (i, line) in self.lines.iter().enumerate() {
            let rows = Self::rows(line);
            let height = self.height(line);
            if at.y < y + height || i == last {
                let mut local = point(at.x, at.y - y);
                local.y = local.y.max(px(0.)).min(height - px(1.));
                let sub = ((local.y / self.line_height).floor().max(0.) as usize).min(rows - 1);
                let index = line
                    .closest_index_for_position(local, self.line_height)
                    .unwrap_or_else(|index| index);
                return (start + index, base_row + sub);
            }
            start += line.len() + 1;
            base_row += rows;
            y += height;
        }
        (0, 0)
    }

    /// The offset at `x` on a visual row, and the row it landed on.
    pub fn offset_on_visual_row(&self, x: Pixels, row: usize) -> (usize, usize) {
        let row = row.min(self.total_visual_lines().saturating_sub(1));
        let y = self.line_height * row as f32 + self.line_height * 0.5;
        self.offset_and_row(point(x, y))
    }

    /// The window's bounds of a range of the text as drawn, for the IME's window.
    pub fn bounds_for_range(&self, range: Range<usize>, preferred_row: Option<usize>) -> Bounds<Pixels> {
        let start = self.position_with_row(range.start, preferred_row).0;
        let end = if range.is_empty() {
            start
        } else {
            self.position(range.end)
        };
        let width = if end.y == start.y && end.x > start.x {
            end.x - start.x
        } else {
            px(2.)
        };
        Bounds::new(self.origin + start, size(width, self.line_height))
    }
}

/// The field's text, selection and cursor, painted where the field gives the IME its input.
pub(crate) struct TextElement {
    input: Entity<TextInput>,
}

impl TextElement {
    pub fn new(input: Entity<TextInput>) -> Self {
        Self { input }
    }
}

pub(crate) struct Prepaint {
    lines: Vec<WrappedLine>,
    layout_origin: Point<Pixels>,
    placeholder: bool,
    cursor: Option<PaintQuad>,
    scroll_x: Pixels,
    area: Hitbox,
}

/// The lines a multiline field was measured by, and the width they are wrapped to. They are painted if the field gets
/// that width, so a long text is not shaped twice a frame.
#[derive(Clone, Default)]
pub(crate) struct Measured(Rc<RefCell<Option<Wrapped>>>);

type Wrapped = (Pixels, Vec<WrappedLine>);

impl Measured {
    fn take(&self, width: Pixels) -> Option<Vec<WrappedLine>> {
        let (measured, lines) = self.0.take()?;
        (measured == width).then_some(lines)
    }
}

/// The colors a field paints with.
struct Colors {
    text: Hsla,
    placeholder: Hsla,
    selection: Hsla,
}

impl TextInput {
    fn colors(&self, window: &Window, cx: &App) -> Colors {
        let (placeholder, selection) = default_colors(cx);
        Colors {
            text: self.text_color.unwrap_or(window.text_style().color),
            placeholder: self.placeholder_color.unwrap_or(placeholder),
            selection: self.selection_color.unwrap_or(selection),
        }
    }

    /// The text to paint and how each part of it looks: the selection on its ground while the field has the focus,
    /// the IME's text being composed underlined. Also whether it is the placeholder.
    fn runs(&self, font: Font, colors: &Colors, focused: bool) -> (SharedString, Vec<TextRun>, bool) {
        let run = |len: usize, color: Hsla| TextRun {
            len,
            font: font.clone(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let text = self.display_text();
        if text.is_empty() {
            let placeholder = self.placeholder.clone();
            let runs = vec![run(placeholder.len(), colors.placeholder)];
            return (placeholder, runs, true);
        }
        let selected = self.buffer.selected_range();
        let selected = self.display_offset(selected.start)..self.display_offset(selected.end);
        let marked = self
            .buffer
            .marked_range()
            .map(|marked| self.display_offset(marked.start)..self.display_offset(marked.end));
        let mut cuts = vec![0, text.len(), selected.start, selected.end];
        cuts.extend(marked.iter().flat_map(|marked| [marked.start, marked.end]));
        cuts.sort_unstable();
        cuts.dedup();
        let runs = cuts
            .windows(2)
            .map(|cut| {
                let (start, end) = (cut[0], cut[1]);
                let mut run = run(end - start, colors.text);
                if focused && selected.start <= start && end <= selected.end {
                    run.background_color = Some(colors.selection);
                }
                if marked
                    .as_ref()
                    .is_some_and(|marked| marked.start <= start && end <= marked.end)
                {
                    run.underline = Some(UnderlineStyle {
                        color: Some(colors.text),
                        thickness: px(1.),
                        wavy: false,
                    });
                }
                run
            })
            .collect();
        (text.into(), runs, false)
    }
}

impl Element for TextElement {
    type RequestLayoutState = Measured;
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let input = self.input.read(cx);
        let line_height = window.line_height();
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        if !input.buffer.is_multiline() {
            style.size.height = line_height.into();
            return (window.request_layout(style, [], cx), Measured::default());
        }
        let colors = input.colors(window, cx);
        let focused = input.is_focused(window);
        let (text, runs, _) = input.runs(window.text_style().font(), &colors, focused);
        let font_size = window.text_style().font_size.to_pixels(window.rem_size());
        let measured = Measured::default();
        let kept = measured.clone();
        let layout = window.request_measured_layout(style, move |known, available, window, _| {
            let width = known.width.or(match available.width {
                AvailableSpace::Definite(width) => Some(width),
                _ => None,
            });
            let lines = window
                .text_system()
                .shape_text(text.clone(), font_size, &runs, width, None)
                .unwrap_or_default();
            let rows: usize = lines.iter().map(|line| line.wrap_boundaries().len() + 1).sum();
            if let Some(width) = width {
                kept.0.replace(Some((width, lines.into_vec())));
            }
            size(width.unwrap_or_default(), line_height * rows.max(1) as f32)
        });
        (layout, measured)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        measured: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.input.update(cx, |input, cx| input.select_on_tab_focus(window, cx));
        let input = self.input.read(cx);
        let focused = input.is_focused(window);
        let multiline = input.buffer.is_multiline();
        let colors = input.colors(window, cx);
        let style = window.text_style();
        let (text, runs, placeholder) = input.runs(style.font(), &colors, focused);
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line_height = window.line_height();
        let lines = measured.take(bounds.size.width).unwrap_or_else(|| {
            window
                .text_system()
                .shape_text(text, font_size, &runs, multiline.then_some(bounds.size.width), None)
                .map(|lines| lines.into_vec())
                .unwrap_or_default()
        });
        let mut layout = Layout {
            lines,
            origin: bounds.origin,
            line_height,
            placeholder,
        };
        let cursor_at = input.display_offset(input.buffer.cursor());
        let mut scroll_x = input.scroll_x;
        if !multiline {
            // Scroll sideways as little as keeps the cursor in view, and never past the end of the text.
            let caret = input.cursor_size.0.unwrap_or(px(1.));
            let x = layout.position(cursor_at).x;
            let width = bounds.size.width;
            if x + caret - scroll_x > width {
                scroll_x = x + caret - width;
            }
            if x < scroll_x {
                scroll_x = x;
            }
            let text_width = layout.lines.first().map(|line| line.width()).unwrap_or_default();
            scroll_x = scroll_x.min((text_width + caret - width).max(px(0.))).max(px(0.));
            // A text that fits is put where the field aligns it. A browser centers the text itself, and keeps room for
            // the cursor only at the right.
            let room = match input.text_align {
                TextAlign::Center => width - text_width,
                _ => width - text_width - caret,
            };
            if room > px(0.) {
                match input.text_align {
                    TextAlign::Center if input.snap_centered_text => {
                        scroll_x = bounds.origin.x - (bounds.origin.x + room / 2.).round();
                    }
                    TextAlign::Center => scroll_x = -room / 2.,
                    TextAlign::Right => scroll_x = -room,
                    _ => {}
                }
            }
            layout.origin.x -= scroll_x;
        }
        let caret = focused && input.cursor_visible && !input.read_only;
        let cursor = (input.buffer.selected_range().is_empty() && caret).then(|| {
            let at = layout.position_with_row(cursor_at, input.visual_line).0;
            // A browser's caret is about as tall as the font, centered on the line.
            let height = input
                .cursor_size
                .1
                .unwrap_or_else(|| (font_size * 1.2).min(line_height));
            let top = (line_height - height) / 2.;
            fill(
                Bounds::new(
                    layout.origin + at + point(px(0.), top),
                    size(input.cursor_size.0.unwrap_or(px(1.)), height),
                ),
                input.cursor_color.unwrap_or(colors.text),
            )
        });
        Prepaint {
            lines: layout.lines,
            layout_origin: layout.origin,
            placeholder,
            cursor,
            scroll_x,
            area: window.insert_hitbox(bounds, HitboxBehavior::Normal),
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (focus, editable, multiline) = {
            let input = self.input.read(cx);
            (
                input.focus.clone(),
                !input.disabled && !input.read_only,
                input.buffer.is_multiline(),
            )
        };
        if editable {
            window.handle_input(&focus, ElementInputHandler::new(bounds, self.input.clone()), cx);
        }
        // A press of the mouse anywhere in the window: the focus it moves came from the mouse (see `key_last`).
        let input = self.input.downgrade();
        window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture {
                input.update(cx, |input, _| input.key_last = false).ok();
            }
        });
        // The finger may leave the field while it selects.
        let (input, area) = (self.input.downgrade(), prepaint.area.clone());
        window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
            let started = event.phase == TouchPhase::Started;
            if !phase.bubble() || started && !area.is_hovered(window) {
                return;
            }
            input
                .update(cx, |input, cx| {
                    if !input.disabled && (started || input.selecting) {
                        window.prevent_default();
                        input.hold(event, window, cx);
                    }
                })
                .ok();
        });
        let line_height = window.line_height();
        let origin = prepaint.layout_origin;
        let mask = (!multiline).then_some(ContentMask { bounds });
        window.with_content_mask(mask, |window| {
            // A long text is mostly scrolled out of view. A glyph may stick out of its line, so one more is painted.
            let mask = window.content_mask().bounds;
            let seen = mask.top() - line_height..mask.bottom() + line_height;
            let mut y = origin.y;
            for line in &prepaint.lines {
                let at = point(origin.x, y);
                y += line_height * (line.wrap_boundaries().len() + 1) as f32;
                if y < seen.start || at.y > seen.end {
                    continue;
                }
                line.paint_background(at, line_height, TextAlign::Left, None, window, cx)
                    .ok();
                line.paint(at, line_height, TextAlign::Left, None, window, cx).ok();
            }
            let input = self.input.read(cx);
            let marked = |shown: &&crate::ruby::Shown| !shown.marks().is_empty();
            if let Some(shown) = input.buffer.shown().filter(marked).cloned() {
                let color = input.colors(window, cx).text;
                let reading = cx.theme().text_secondary;
                marks::paint(&shown, &prepaint.lines, origin, color, reading, window, cx);
            }
            if let Some(cursor) = prepaint.cursor.take() {
                window.paint_quad(cursor);
            }
        });
        let style = window.text_style();
        let metrics = PaintMetrics {
            origin: bounds.origin,
            width: bounds.size.width,
            font_size: style.font_size.to_pixels(window.rem_size()),
            line_height,
            font: style.font(),
        };
        let layout = Layout {
            lines: std::mem::take(&mut prepaint.lines),
            origin,
            line_height,
            placeholder: prepaint.placeholder,
        };
        let scroll_x = prepaint.scroll_x;
        self.input.update(cx, |input, _| {
            if std::mem::take(&mut input.follow_cursor) && multiline {
                let at = layout.position_with_row(input.display_offset(input.buffer.cursor()), input.visual_line);
                input.scroll_to(origin + at.0, line_height, window);
            }
            input.layout = Some(layout);
            input.last_paint = Some(metrics);
            input.scroll_x = scroll_x;
        });
    }
}

impl TextInput {
    /// Scrolls a multiline field so that the line at `at`, as painted now, is in view, painting it again.
    fn scroll_to(&self, at: Point<Pixels>, line_height: Pixels, window: &mut Window) {
        let view = self.scroll.bounds();
        let mut offset = self.scroll.offset();
        let before = offset;
        if at.y + line_height > view.bottom() {
            offset.y -= at.y + line_height - view.bottom();
        } else if at.y < view.top() {
            offset.y += view.top() - at.y;
        }
        offset.y = offset.y.max(-self.scroll.max_offset().y).min(px(0.));
        if offset != before {
            self.scroll.set_offset(offset);
            window.on_next_frame(|window, _| window.refresh());
        }
    }
}
