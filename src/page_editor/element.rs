//! How the texts of a page are laid out and painted: each field of a row is an element of its own.

use std::ops::Range;

use gpui::{
    App, Bounds, Element, ElementId, Entity, Font, GlobalElementId, Hsla, LayoutId, PaintQuad, Pixels, SharedString,
    StrikethroughStyle, Style, TextAlign, TextRun, UnderlineStyle, Window, WrappedLine, fill, point, px, size,
    transparent_black,
};

use crate::text_input::element::Layout;
use crate::theme::ActiveTheme;

use super::PageEditor;
use super::content::{BlockKind, Field, LineStyle};

/// Horizontal and vertical insets including the border of a property value.
pub(super) const VALUE_PAD: Pixels = px(10.);
pub(super) const VALUE_TOP: Pixels = px(6.);
/// The room at each side of the texts. The handle that moves a row is in the left one.
pub(super) const GUTTER: Pixels = px(44.);
/// How much further in each level of a list is.
pub(super) const INDENT: Pixels = px(24.);
/// How far a quotation is from the bar at its left, with the bar.
pub(super) const QUOTE: Pixels = px(34.);
/// The room at the left and the right of the text of a cell, and above and below it.
pub(super) const CELL: (Pixels, Pixels) = (px(8.), px(5.));

/// How far apart bold text is painted twice, for each pixel of its size. A bold font would need one for every script.
const BOLD: f32 = 0.03;

/// What the texts are drawn with, and how wide the page is: as last drawn.
#[derive(Clone, PartialEq)]
pub(super) struct Frame {
    pub font: Font,
    pub size: Pixels,
    pub line_height: Pixels,
    pub color: Hsla,
    /// Where the texts that are not indented start in the window, and how wide they are.
    pub left: Pixels,
    pub width: Pixels,
}

/// How the text of a field is drawn, and where from the left of the page.
#[derive(Clone, PartialEq)]
pub(super) struct Look {
    font: Font,
    pub size: Pixels,
    pub line_height: Pixels,
    color: Hsla,
    bold: bool,
    /// Bytes of editable heading syntax before the title, shown only while editing this row.
    prefix: usize,
    pub hidden: usize,
    pub left: Pixels,
    pub width: Pixels,
}

/// The text of a field as last painted, or as it is now if it changed since.
pub(super) struct Painted {
    pub layout: Layout,
    pub look: Look,
    text: SharedString,
    /// Whether it was painted, so that its place is known and not only its shape.
    pub placed: bool,
}

impl Painted {
    pub fn bounds(&self) -> Bounds<Pixels> {
        let rows = self.layout.total_visual_lines();
        Bounds::new(
            self.layout.origin,
            size(self.look.width, self.look.line_height * rows as f32),
        )
    }
}

impl PageEditor {
    /// The room before the text of an item of a list, for its bullet, its number or its box.
    pub(super) fn marker_width(&self, block: usize, frame: &Frame) -> Pixels {
        let digits = self.numbers.get(block).map_or(1, |number| number.to_string().len());
        (frame.size * (0.65 * digits as f32 + 0.8)).max(frame.size * 1.6)
    }

    pub(super) fn name_width(frame: &Frame) -> Pixels {
        (frame.width * 0.35).min(frame.size * 9.).floor()
    }

    pub(super) fn cell_width(&self, block: usize, frame: &Frame) -> Pixels {
        match &self.page.blocks()[block].kind {
            BlockKind::Table { rows } => (frame.width / rows[0].len() as f32).floor(),
            _ => frame.width,
        }
    }

    pub(super) fn look(&self, block: usize, field: Field, cx: &App) -> Option<Look> {
        let frame = &self.block_frame(block)?;
        let theme = cx.theme();
        let row = &self.blocks()[block];
        let mut look = Look {
            font: frame.font.clone(),
            size: frame.size,
            line_height: frame.line_height,
            color: frame.color,
            bold: false,
            prefix: 0,
            hidden: 0,
            left: px(0.),
            width: frame.width,
        };
        match (&row.kind, field) {
            (BlockKind::Heading(level), _) => {
                look.prefix = self.page.blocks()[block].line.text.len() - row.line.text.len();
                if self.read_only || !self.shows_selection || self.page.head().block != block {
                    look.hidden = look.prefix;
                }
                look.size = frame.size
                    * match level {
                        0 | 1 => 1.75,
                        2 => 1.4,
                        3 => 1.15,
                        4 => 1.05,
                        5 => 1.,
                        _ => 0.93,
                    };
                look.line_height = (look.size * 1.4).round();
                look.bold = true;
            }
            (kind, _) if kind.is_list() => {
                look.left = INDENT * row.depth as f32 + self.marker_width(block, frame);
                if *kind == BlockKind::Todo(true) {
                    look.color = theme.text_muted;
                }
            }
            (BlockKind::Quote, _) => look.left = QUOTE,
            (BlockKind::Property { .. }, Field::Name) if row.grid_span() > 0 => {
                look.color = theme.text_muted;
                look.width = frame.width - px(24.);
                look.size = (frame.size * 0.85).round();
                look.line_height = (frame.line_height * 0.8).round();
            }
            (BlockKind::Property { .. }, Field::Text) if row.grid_span() > 0 => look.left = VALUE_PAD,
            (BlockKind::Property { .. }, Field::Name) => {
                look.color = theme.text_muted;
                look.width = Self::name_width(frame) - px(8.);
            }
            (BlockKind::Property { .. }, _) => look.left = Self::name_width(frame),
            (BlockKind::Image { .. }, _) => {
                look.color = theme.text_secondary;
                look.size = frame.size * 0.875;
                look.line_height = (frame.line_height * 0.875).round();
            }
            (BlockKind::Table { .. }, Field::Cell(at, column)) => {
                let width = self.cell_width(block, frame);
                look.left = width * column as f32 + CELL.0;
                look.width = width - CELL.0 * 2.;
                look.bold = at == 0;
            }
            _ => {}
        }
        if field == Field::Text {
            look.width = frame.width - look.left;
            if row.is_property() {
                look.width -= VALUE_PAD;
            }
        }
        look.width = look.width.max(look.size);
        Some(look)
    }

    /// The text to paint, and how each part of it looks and whether it is bold. Also whether it is the hint of an empty
    /// row.
    pub(super) fn runs(
        &self,
        block: usize,
        field: Field,
        look: &Look,
        cx: &App,
    ) -> (SharedString, Vec<(TextRun, bool)>, bool) {
        let theme = cx.theme();
        let run = |len: usize, color: Hsla| TextRun {
            len,
            font: look.font.clone(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let row = if look.hidden > 0 {
            &self.blocks()[block]
        } else {
            &self.page.blocks()[block]
        };
        let text = row.text_of(field);
        if text.is_empty() {
            // One without a line break: it would be several lines.
            let empty_page = block + 1 == self.page.blocks().len()
                && (block == 0 || self.page.blocks()[block - 1].is_property())
                && row.kind == BlockKind::Text
                && row.hint.is_empty();
            let hint: String = if (row.grid_span() > 0
                || (row.column.is_some() && row.kind == BlockKind::Text)
                || matches!(row.kind, BlockKind::Property { .. } | BlockKind::Image { .. }))
                && (field == Field::Name || row.hint.is_empty())
            {
                let words = super::PageWords::get(cx);
                match field {
                    Field::Name => words.part_name.to_string(),
                    Field::Text if matches!(row.kind, BlockKind::Image { .. }) => {
                        if self.page.is_empty_image(block) || (self.shows_selection && self.page.head().block == block)
                        {
                            words.image_caption.to_string()
                        } else {
                            String::new()
                        }
                    }
                    Field::Text => words.part_value.to_string(),
                    _ => String::new(),
                }
            } else if matches!(row.kind, BlockKind::Heading(_)) && row.hint.is_empty() && !self.read_only {
                super::PageWords::get(cx).heading.to_string()
            } else if empty_page
                || (self.page.commands
                    && self.shows_selection
                    && self.page.head().block == block
                    && row.kind == BlockKind::Text
                    && row.hint.is_empty())
            {
                self.placeholder.replace(['\n', '\r'], " ")
            } else if field == Field::Text {
                row.hint.replace(['\n', '\r'], " ")
            } else {
                String::new()
            };
            let runs = vec![(run(hint.len(), theme.text_muted), look.bold)];
            return (hint.into(), runs, true);
        }
        let marks = row.line(field).map_or(&[][..], |line| &line.marks);
        let visible =
            |range: Range<usize>| range.start.saturating_sub(look.hidden)..range.end.saturating_sub(look.hidden);
        let selected = self.shown_selection(block, field).map(visible);
        let marked = self
            .page
            .marked()
            .filter(|_| self.page.ime_field() == (block, field))
            .map(visible);
        let mut cuts = vec![0, text.len()];
        if look.hidden == 0 && look.prefix > 0 {
            cuts.push(look.prefix);
        }
        let ranges = marks.iter().map(|(range, _)| range);
        for range in ranges.chain(&selected).chain(&marked) {
            cuts.extend([range.start, range.end]);
        }
        cuts.sort_unstable();
        cuts.dedup();
        let line = |color| UnderlineStyle {
            color: Some(color),
            thickness: px(1.),
            wavy: false,
        };
        let runs = cuts.windows(2).map(|cut| {
            let within = |range: &Range<usize>| range.start <= cut[0] && cut[1] <= range.end;
            let mut run = run(cut[1] - cut[0], look.color);
            let mut bold = look.bold;
            let link: Hsla = gpui::rgb(if theme.is_dark() { 0x91b7cc } else { 0x416f88 }).into();
            for (_, style) in marks.iter().filter(|(range, _)| within(range)) {
                match style {
                    LineStyle::Bold => bold = true,
                    LineStyle::Color(color) => run.color = color.hsla(theme),
                    LineStyle::Link(_) => {
                        if run.color == look.color {
                            run.color = link;
                        }
                        run.underline = Some(line(link.opacity(0.53)));
                    }
                    LineStyle::Strikethrough => {
                        run.strikethrough = Some(StrikethroughStyle {
                            color: None,
                            thickness: px(1.),
                        });
                    }
                }
            }
            if look.hidden == 0 && cut[1] <= look.prefix {
                run.color = theme.text_muted;
                bold = false;
            }
            if selected.as_ref().is_some_and(within) {
                run.background_color = Some(theme.accent.opacity(0.25));
            }
            if marked.as_ref().is_some_and(within) {
                run.underline = Some(line(look.color));
            }
            (run, bold)
        });
        (text.to_owned().into(), runs.collect(), false)
    }

    /// The part of a field drawn as selected.
    fn shown_selection(&self, block: usize, field: Field) -> Option<Range<usize>> {
        if !self.shows_selection || self.page.is_whole(block) {
            return None;
        }
        let selected = self.page.selected_in(block);
        selected
            .into_iter()
            .find(|(of, _)| *of == field)
            .map(|(_, range)| range)
    }

    fn shape(&self, block: usize, field: Field, look: Look, window: &Window, cx: &App) -> Shaped {
        let (text, runs, placeholder) = self.runs(block, field, &look, cx);
        let shape = |runs: Vec<TextRun>| {
            window
                .text_system()
                .shape_text(text.clone(), look.size, &runs, Some(look.width), None)
                .map(|lines| lines.into_vec())
                .unwrap_or_default()
        };
        // The same rows, with only what is bold to be seen.
        let bold = if runs.iter().any(|(_, bold)| *bold) {
            let only_bold = runs.iter().map(|(run, bold)| TextRun {
                color: if *bold { run.color } else { transparent_black() },
                background_color: None,
                underline: None,
                strikethrough: None,
                ..run.clone()
            });
            shape(only_bold.collect())
        } else {
            Vec::new()
        };
        Shaped {
            lines: shape(runs.into_iter().map(|(run, _)| run).collect()),
            bold,
            placeholder,
            look,
        }
    }

    /// The text of a field as it is now, even when a key or the IME comes before the next paint.
    pub(super) fn painted(&mut self, block: usize, field: Field, window: &Window, cx: &App) -> Option<&Painted> {
        let look = self.look(block, field, cx)?;
        let text = self.page.text_of(block, field);
        let before = self.painted.get(&(block, field));
        if !before.is_some_and(|painted| painted.look == look && painted.text == text) {
            let text = text.to_owned().into();
            let Shaped {
                look,
                lines,
                placeholder,
                ..
            } = self.shape(block, field, look, window, cx);
            let origin = before.map_or_else(
                || {
                    point(
                        self.block_frame(block).map_or(px(0.), |frame| frame.left) + look.left,
                        px(0.),
                    )
                },
                |painted| painted.layout.origin,
            );
            let painted = Painted {
                placed: before.is_some_and(|painted| painted.placed),
                layout: Layout {
                    lines,
                    origin,
                    line_height: look.line_height,
                    placeholder,
                },
                look,
                text,
            };
            self.painted.insert((block, field), painted);
        }
        self.painted.get(&(block, field))
    }
}

/// The text of a field of a row.
pub(super) struct FieldElement {
    pub editor: Entity<PageEditor>,
    pub block: usize,
    pub field: Field,
}

pub(super) struct Shaped {
    look: Look,
    lines: Vec<WrappedLine>,
    /// What is painted again for what is bold.
    bold: Vec<WrappedLine>,
    placeholder: bool,
}

impl Element for FieldElement {
    type RequestLayoutState = Option<Shaped>;
    type PrepaintState = (Option<Layout>, Vec<PaintQuad>);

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
        let editor = self.editor.read(cx);
        let shaped = editor
            .look(self.block, self.field, cx)
            .map(|look| editor.shape(self.block, self.field, look, window, cx));
        let mut style = Style::default();
        if let Some(shaped) = &shaped {
            let rows: usize = shaped.lines.iter().map(|line| line.wrap_boundaries().len() + 1).sum();
            style.flex_shrink = 0.;
            style.size.width = shaped.look.width.into();
            style.size.height = (shaped.look.line_height * rows.max(1) as f32).into();
        }
        (window.request_layout(style, [], cx), shaped)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        shaped: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let Some(shaped) = shaped else {
            return (None, Vec::new());
        };
        let layout = Layout {
            lines: std::mem::take(&mut shaped.lines),
            origin: bounds.origin,
            line_height: shaped.look.line_height,
            placeholder: shaped.placeholder,
        };
        let editor = self.editor.read(cx);
        let mut quads = Vec::new();
        // An empty row that is selected with others shows that it is.
        if editor.page.text_of(self.block, self.field).is_empty()
            && editor.page.selection().is_across()
            && editor.shown_selection(self.block, self.field).is_some()
        {
            quads.push(fill(
                Bounds::new(bounds.origin, size(px(4.), layout.line_height)),
                cx.theme().accent.opacity(0.25),
            ));
        }
        let head = editor.page.head();
        if head.is_in(self.block, self.field) {
            let at = layout
                .position_with_row(head.offset.saturating_sub(shaped.look.hidden), editor.visual_row)
                .0
                + layout.origin;
            if editor.follow {
                window.request_autoscroll(Bounds::new(at, size(px(1.), layout.line_height)));
            }
            if editor.caret_shown
                && editor.page.selection().is_empty()
                && !editor.read_only
                && editor.focus.is_focused(window)
            {
                let height = (shaped.look.size * 1.2).min(layout.line_height);
                let at = at + point(px(0.), (layout.line_height - height) / 2.);
                quads.push(fill(Bounds::new(at, size(px(1.), height)), shaped.look.color));
            }
        }
        (Some(layout), quads)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        _: Bounds<Pixels>,
        shaped: &mut Self::RequestLayoutState,
        (layout, quads): &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (Some(shaped), Some(layout)) = (shaped.take(), layout.take()) else {
            return;
        };
        let mut at = layout.origin;
        let mut bold = shaped.bold.iter();
        for line in &layout.lines {
            line.paint_background(at, layout.line_height, TextAlign::Left, None, window, cx)
                .ok();
            // Under the text itself, which hides a second emoji: those are painted whatever their color.
            if let Some(bold) = bold.next() {
                let at = at + point(shaped.look.size * BOLD, px(0.));
                bold.paint(at, layout.line_height, TextAlign::Left, None, window, cx)
                    .ok();
            }
            line.paint(at, layout.line_height, TextAlign::Left, None, window, cx)
                .ok();
            at.y += layout.line_height * (line.wrap_boundaries().len() + 1) as f32;
        }
        for quad in quads.drain(..) {
            window.paint_quad(quad);
        }
        self.editor.update(cx, |editor, _| {
            if editor.page.head().is_in(self.block, self.field) {
                editor.follow = false;
            }
            let text = editor.page.text_of(self.block, self.field).to_owned().into();
            editor.painted.insert(
                (self.block, self.field),
                Painted {
                    layout,
                    look: shaped.look,
                    text,
                    placed: true,
                },
            );
        });
    }
}
