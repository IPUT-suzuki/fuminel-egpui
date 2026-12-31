//! A page written row by row, each row of a kind of its own: text, headings, lists, things to do, quotations, dividers,
//! properties, tables and images. It is not one of EasyUI's components; it was made for Fuminel's materials.
//!
//! # Making one
//!
//! An editor is an entity that fills its parent and scrolls by itself. It holds the rows as [`Block`]s and knows
//! nothing of how they are saved: read them with [`PageEditor::blocks`] when it says that they changed.
//!
//! ```no_run
//! use egpui::{Block, BlockKind, PageEditor, PageEditorEvent};
//! use gpui::{Context, Entity, Window, prelude::*, px};
//!
//! struct Page {
//!     editor: Entity<PageEditor>,
//! }
//!
//! impl Page {
//!     fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
//!         let editor = cx.new(|cx| {
//!             let mut editor = PageEditor::new(window, cx).max_width(px(720.));
//!             editor.set_blocks(vec![Block::new(BlockKind::Heading(1), "Characters"), Block::text("…")], cx);
//!             editor
//!         });
//!         cx.subscribe(&editor, |_, editor, event, cx| match event {
//!             PageEditorEvent::Change if !editor.read(cx).is_composing() => println!("{:?}", editor.read(cx).blocks()),
//!             PageEditorEvent::OpenLink(target) => println!("go to {target}"),
//!             _ => {}
//!         })
//!         .detach();
//!         Self { editor }
//!     }
//! }
//!
//! impl Render for Page {
//!     fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
//!         gpui::div().size_full().child(self.editor.clone())
//!     }
//! }
//! ```
//!
//! The text inherits the font, the size, the line height and the color of the element the editor is in, unless it is
//! given its own. The menus are worded by [`PageWords`].
//!
//! # Changes from elsewhere
//!
//! [`PageEditor::set_blocks`] takes in what the page became by other hands: the rows that did not change stay, the
//! cursor stays with its text, and Undo takes back only what the user did. It can be called while the IME composes; if
//! what came does not have the text being composed, the composition ends. To keep it, wait until
//! [`PageEditor::is_composing`] is false.
//!
//! # Writing
//!
//! - `/` (or `／`) lists what can be put in. What is written after it narrows the list, ↑ and ↓ move along it, Enter
//!   chooses and Escape closes it. After a letter or a digit, as in `1/2`, a slash is only a slash.
//! - At the start of a row, `# `, `## `, `### `, `- `, `1. `, `[] `, `> ` and `---` change what the row is, in letters of
//!   either width.
//! - Enter goes on in a new row, of the same kind in a list and a quotation, and out of them on an empty row. Backspace
//!   at the start of a row first makes it a text, then joins it to the row before.
//! - In a form, Tab and Shift+Tab move between values with hints, skipping labels and headings.
//!   Elsewhere they indent a list, go through table cells and properties, or move
//!   the focus ([`focus::tab`](crate::focus::tab)).
//! - What is selected can go over several rows. It is copied as Markdown, and what is pasted is read as such.
//! - The handle at the left of a row moves it, or opens its menu when it is only pressed. When several rows are selected
//!   and it is one of them, it is of them all.
//! - Over what is selected is a band with its looks. ⌘B (Ctrl+B elsewhere) is bold: an app that has
//!   another use for it leaves it to the editor while [`PageEditor::has_selection`].
//! - [`PageEditor::block_commands`] offers a filterable menu, six heading levels and a button to insert
//!   a paragraph under a row. [`PageEditor::document_title`] places the owner's title above the first row.
//! - [`PageEditor::live_markdown`] groups slash commands, lets the active heading prefix be edited inline, and turns
//!   completed bold, strikethrough and link syntax into marks as you type. A `[[name]]` link opens `wiki:name`.
//! - Bold text and the headings are the same font painted twice, a little apart: they look alike in every script, and
//!   need no bold font.

mod content;
mod crop;
mod diff;
mod element;
mod grid;
mod history;
mod input;
mod markdown;
mod page;
mod view;
mod words;

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Context, DefiniteLength, EventEmitter, FocusHandle, Focusable, IntoElement, ListAlignment,
    ListState, Pixels, Point, ScrollHandle, SharedString, Subscription, Task, Window, px,
};

use crate::text_input::BLINK;

pub use content::{Block, BlockKind, Line, LineColor, LineStyle, PageColumn};
pub use crop::{CropArea, PictureView};
pub use view::MarkdownLabels;
pub use words::PageWords;

use content::Field;
use element::{Frame, Painted};
use page::Page;

/// What a [`PageEditor`] tells its owner. Subscribe to it with `cx.subscribe(&editor, …)`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PageEditorEvent {
    /// The user changed the page, by Undo too. While the IME composes it comes for each step, and what is composed is in
    /// [`PageEditor::blocks`]: [`PageEditor::is_composing`] tells. [`PageEditor::set_blocks`] does not send it.
    Change,
    /// The editor got the focus.
    Focus,
    /// The editor lost the focus.
    Blur,
    /// A link was pressed: what it was given to [`PageEditor::set_link`] with.
    OpenLink(String),
    /// The user asked to fill an empty slot or replace a picture. Pass the request number to [`PageEditor::fill_image`] after choosing.
    FillImage(u64),
    /// The user wants to make what is selected a link: let them choose where to, and call [`PageEditor::set_link`].
    PickLink,
}

/// Draws the image of a key.
type DrawImage = Rc<dyn Fn(&str, &mut Window, &mut App) -> AnyElement>;

/// A template slot occupies a share of its column, even on narrow screens.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ImageSize {
    /// An empty frame uses this as its key. Filling the frame appends it to the chosen picture's key.
    pub suffix: &'static str,
    /// Percentage of the available width.
    pub percent: u8,
}

/// An inline picture or its enlarged version. The owner decides how image keys encode display options.
pub struct PageImage {
    /// Drawn within the available width.
    pub content: AnyElement,
    /// Width of the clickable area, excluding any empty space to the right.
    pub width: Pixels,
    /// Height of the displayed image.
    pub height: Pixels,
    /// Stored crop in the original picture. None disables cropping (e.g. while loading).
    pub crop: Option<CropArea>,
}

/// Rewrites display metadata only. The underlying image stays the same.
pub type ImageResize = fn(&str, Option<u8>) -> String;

struct ImageSlot {
    block: usize,
    /// Only an explicit replacement can overwrite a picture. Paste and drop still insert.
    replacing: Option<String>,
}

#[derive(Clone, Copy)]
struct PictureSizing {
    percent: fn(&str) -> Option<u8>,
    resize: ImageResize,
}

struct PictureDrag {
    block: usize,
    key: String,
    resize: ImageResize,
    start: Pixels,
    width: Pixels,
    direction: f32,
    preview: String,
}

type Picture = Rc<dyn Fn(&str, PictureView, &mut Window, &mut App) -> PageImage>;

/// Rows held by the handle of one.
struct Grip {
    rows: Range<usize>,
    from: Point<Pixels>,
    /// The row they would go before, once they are dragged.
    to: Option<grid::Landing>,
}

enum Menu {
    /// Cut, copy and paste.
    Text,
    /// What can be done with these rows.
    Rows(Range<usize>),
    TextStyle(usize),
    Add {
        block: usize,
        expanded: bool,
    },
}

/// The list of what can be put in, opened by the slash at `start` of the row `block`.
struct Slash {
    query_len: usize,
    block: usize,
    start: usize,
    current: usize,
    expanded: bool,
    child: Option<usize>,
    linger: Option<Task<()>>,
    scroll: ScrollHandle,
}

/// A page written row by row. See the [module](self) for how to make one and what it does.
pub struct PageEditor {
    focus: FocusHandle,
    page: Page,
    read_only: bool,
    markdown: Option<MarkdownLabels>,
    local_only: bool,
    embedded: bool,
    canvas_scale: f32,
    title: Option<gpui::Entity<crate::TextInput>>,
    /// Parsed rows for clients of the live editor. Only changed rows need parsing.
    live_blocks: Vec<Block>,
    hint_editing: bool,
    placeholder: SharedString,
    font_family: Option<SharedString>,
    text_size: Option<Pixels>,
    line_height: Option<DefiniteLength>,
    max_width: Option<Pixels>,
    /// The room above the first row and below the last.
    padding: (Pixels, Pixels),
    image: Option<DrawImage>,
    picture: Option<Picture>,
    picture_sizing: Option<PictureSizing>,
    crop: Option<crop::CropEditor>,
    apply_crop: Option<fn(&str, CropArea) -> String>,
    preview: Option<String>,
    /// A file picker can return after the cursor or the rows have moved.
    image_request: u64,
    image_slot: Option<ImageSlot>,
    drop_area: Option<gpui::Hitbox>,
    simple_image_slot: bool,
    picture_drag: Option<PictureDrag>,
    grid: grid::Grid,
    block_bounds: HashMap<usize, Bounds<Pixels>>,
    resizing: Option<(usize, u8)>,
    /// Block, original left edge and preview width. Commit once on release.
    sizing_part: Option<(usize, Pixels, u8)>,
    list: ListState,
    /// The number of each row that is in a numbered list; empty until counted again.
    numbers: Vec<u32>,
    frame: Option<Frame>,
    /// The texts in view as last painted, to find a place in them by the mouse or for the IME.
    painted: HashMap<(usize, Field), Painted>,
    /// Where the IME was last told that it writes.
    ime_bounds: Option<Bounds<Pixels>>,
    /// The visual row the cursor is on, where the end of one wrapped row and the start of the next are one offset.
    visual_row: Option<usize>,
    /// Where ↑ and ↓ keep the cursor.
    goal_x: Option<Pixels>,
    /// Whether the cursor moved since the last paint: the page then scrolls to it.
    follow: bool,
    /// Where the mouse went down, while it selects.
    selecting: Option<Point<Pixels>>,
    pressed_link: Option<String>,
    grip: Option<Grip>,
    pointer: Point<Pixels>,
    slash: Option<Slash>,
    menu: Option<(Point<Pixels>, Menu)>,
    /// Whether the band shows the colors.
    coloring: bool,
    /// Whether the owner was asked where a link goes: what is selected shows without the focus too.
    linking: bool,
    /// Where the band or the list of what can be put in is.
    floating: Rc<Cell<Bounds<Pixels>>>,
    shows_selection: bool,
    caret_shown: bool,
    blink: Option<Task<()>>,
    /// Whether text chosen to be pasted from the menu is on its way.
    pasting: bool,
    /// Whether the editor lost the focus to its menu, which its owner was not told.
    blur_held: bool,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<PageEditorEvent> for PageEditor {}

impl Focusable for PageEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl PageEditor {
    /// An editor of a page with one empty row.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle().tab_stop(true);
        let subscriptions = [
            cx.on_focus(&focus, window, |this, _, cx| {
                this.linking = false;
                this.start_blink(cx);
                if !std::mem::take(&mut this.blur_held) {
                    cx.emit(PageEditorEvent::Focus);
                }
                cx.notify();
            }),
            cx.on_blur(&focus, window, |this, window, cx| {
                this.commit(cx);
                if this.markdown.is_some() {
                    this.change(cx, |page| {
                        page.finish_style();
                    });
                }
                this.blink = None;
                this.selecting = None;
                this.grip = None;
                this.slash = None;
                this.blur_held = true;
                this.tell_blur(window, cx);
                cx.notify();
            }),
        ];
        Self {
            focus,
            page: Page::new(),
            read_only: false,
            markdown: None,
            local_only: false,
            embedded: false,
            canvas_scale: 1.,
            title: None,
            live_blocks: Vec::new(),
            hint_editing: false,
            placeholder: SharedString::default(),
            font_family: None,
            text_size: None,
            line_height: None,
            max_width: None,
            padding: (px(0.), px(0.)),
            image: None,
            picture: None,
            picture_sizing: None,
            crop: None,
            apply_crop: None,
            preview: None,
            image_request: 0,
            image_slot: None,
            drop_area: None,
            simple_image_slot: false,
            picture_drag: None,
            grid: grid::Grid::default(),
            block_bounds: HashMap::new(),
            resizing: None,
            sizing_part: None,
            list: ListState::new(1, ListAlignment::Top, px(200.)).with_uniform_item_height(px(28.)),
            numbers: Vec::new(),
            frame: None,
            painted: HashMap::new(),
            ime_bounds: None,
            visual_row: None,
            goal_x: None,
            follow: false,
            selecting: None,
            pressed_link: None,
            grip: None,
            pointer: Point::default(),
            slash: None,
            menu: None,
            coloring: false,
            linking: false,
            floating: Rc::default(),
            shows_selection: false,
            caret_shown: true,
            blink: None,
            pasting: false,
            blur_held: false,
            _subscriptions: subscriptions,
        }
    }

    /// The font, in place of the parent's.
    pub fn font_family(mut self, family: impl Into<SharedString>) -> Self {
        self.font_family = Some(family.into());
        self
    }

    /// The size of the text, in place of the parent's. The headings are sized from it.
    pub fn text_size(mut self, size: Pixels) -> Self {
        self.text_size = Some(size);
        self
    }

    /// The height of a line, in place of the parent's.
    pub fn line_height(mut self, height: impl Into<DefiniteLength>) -> Self {
        self.line_height = Some(height.into());
        self
    }

    /// The most that the rows are wide. In a wider editor they are in its middle; without it they are as wide as the
    /// editor, but for the room of the handles.
    pub fn max_width(mut self, width: Pixels) -> Self {
        self.max_width = Some(width);
        self
    }

    /// The room above the first row and below the last, which scrolls with them.
    pub fn padding(mut self, top: Pixels, bottom: Pixels) -> Self {
        self.padding = (top, bottom);
        self
    }

    /// Draws the image of a [`BlockKind::Image`] from its key. It is called as the editor is drawn, so it cannot read the
    /// editor.
    pub fn image<E: IntoElement>(mut self, draw: impl Fn(&str, &mut Window, &mut App) -> E + 'static) -> Self {
        self.image = Some(Rc::new(move |key, window, cx| draw(key, window, cx).into_any_element()));
        self
    }

    /// Insert a plain empty image from the live Image command, while recognizing existing template frames.
    pub fn simple_image_slot(mut self) -> Self {
        self.simple_image_slot = true;
        self
    }

    /// Offer these frames inside the Image slash command unless a plain slot was requested.
    pub fn image_sizes(mut self, sizes: &'static [ImageSize]) -> Self {
        self.page.image_sizes = sizes;
        self
    }

    /// Enable drag and keyboard resizing in percentages. Both functions must work outside a paint pass.
    pub fn image_resizing(mut self, percent: fn(&str) -> Option<u8>, resize: ImageResize) -> Self {
        self.picture_sizing = Some(PictureSizing { percent, resize });
        self
    }

    /// Recognize resized empty slots even when their width is between menu presets.
    pub fn image_slots(mut self, percent: fn(&str) -> Option<u8>) -> Self {
        self.page.slot_percent = Some(percent);
        self
    }

    /// Enable non-destructive cropping. Return the updated display key for this occurrence.
    pub fn image_cropping(mut self, apply: fn(&str, CropArea) -> String) -> Self {
        self.apply_crop = Some(apply);
        self
    }

    /// Draw an interactive picture for the given view. Takes precedence over [Self::image].
    pub fn interactive_image(
        mut self,
        draw: impl Fn(&str, PictureView, &mut Window, &mut App) -> PageImage + 'static,
    ) -> Self {
        self.picture = Some(Rc::new(draw));
        self
    }

    /// Whether the menu of a row can make its text the [`Block::hint`], and the hint the text: for a page that is a
    /// template. Off by default.
    pub fn hint_editing(mut self, hint_editing: bool) -> Self {
        self.hint_editing = hint_editing;
        self
    }

    /// What an empty page shows: one with a single row, a text with nothing written in it and no [`Block::hint`]. It is not
    /// in [`PageEditor::blocks`].
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Scroll an editable title with the first block. The host owns the field and handles its events.
    pub fn document_title(mut self, title: &gpui::Entity<crate::TextInput>) -> Self {
        self.title = Some(title.clone());
        self
    }

    /// The rows. There is always one, and what the IME composes is in them.
    pub fn blocks(&self) -> &[Block] {
        if self.page.live {
            &self.live_blocks
        } else {
            self.page.blocks()
        }
    }

    /// Makes the page these rows, with a change that is not the user's own (see the [module](self)). Sends no
    /// [`PageEditorEvent::Change`].
    ///
    /// The rows are put in order: line breaks in a text become spaces, a table gets a cell in every place, and the marks
    /// of a line are sorted and joined. [`PageEditor::blocks`] gives them so.
    pub fn set_blocks(&mut self, blocks: Vec<Block>, cx: &mut Context<Self>) {
        let count = self.page.blocks().len();
        self.page.set_blocks(blocks);
        if self.page.blocks().len() != count {
            // They were of rows that may be elsewhere now.
            self.grip = None;
            if matches!(
                self.menu,
                Some((_, Menu::Rows(_) | Menu::TextStyle(_) | Menu::Add { .. }))
            ) {
                self.menu = None;
            }
            self.slash = None;
        }
        self.visual_row = None;
        self.goal_x = None;
        self.take_changes();
        self.check_slash();
        cx.notify();
    }

    /// Start a fresh form at the first value to fill in, even if an image or a title comes first.
    pub fn start_at_first_hint(&mut self, cx: &mut Context<Self>) {
        if !self.hint_editing && !self.read_only && !self.page.is_composing() {
            let first = self.page.blocks().iter().position(Block::is_input);
            if let Some(block) = first
                && self.page.blocks()[block].line.text.is_empty()
            {
                self.act(cx, |page| page.select(page::Pos::text(block, 0), false));
            }
        }
    }

    /// Changes the size of the text, the height of a line and the font (`None` is the parent's).
    pub fn set_text_style(
        &mut self,
        size: Pixels,
        line_height: impl Into<DefiniteLength>,
        font_family: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.text_size = Some(size);
        self.line_height = Some(line_height.into());
        self.font_family = font_family;
        self.list.remeasure();
        cx.notify();
    }

    /// Changes the most that the rows are wide.
    pub fn set_max_width(&mut self, width: Option<Pixels>, cx: &mut Context<Self>) {
        self.max_width = width;
        self.list.remeasure();
        cx.notify();
    }

    /// Whether the page can only be read.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Stops the page from being edited, or lets it be again. It still takes the focus, and its text can be selected and
    /// copied; [`PageEditor::set_blocks`] still changes it.
    pub fn set_read_only(&mut self, read_only: bool, cx: &mut Context<Self>) {
        if self.read_only != read_only {
            self.commit(cx);
            self.read_only = read_only;
            self.crop = None;
            self.image_slot = None;
            self.picture_drag = None;
            self.resizing = None;
            if self.sizing_part.take().is_some()
                && let Some(frame) = &self.frame
            {
                self.layout_parts(frame.width);
            }
            self.slash = None;
            self.grip = None;
            self.menu = None;
            cx.notify();
        }
    }

    /// Whether the IME is composing text not committed yet.
    pub fn is_composing(&self) -> bool {
        self.page.is_composing()
    }

    /// Whether text that can have looks is selected: ⌘B then changes it.
    pub fn has_selection(&self) -> bool {
        self.page.has_selected_text()
    }

    /// Whether there is an edit to take back.
    pub fn can_undo(&self) -> bool {
        !self.read_only && self.page.can_undo()
    }

    /// Whether there is an edit to make again.
    pub fn can_redo(&self) -> bool {
        !self.read_only && self.page.can_redo()
    }

    /// Takes the user's last edit back, as ⌘Z does, and sends [`PageEditorEvent::Change`]. Does nothing while the IME
    /// composes or when the page can only be read.
    pub fn undo(&mut self, cx: &mut Context<Self>) {
        self.change(cx, |page| page.undo());
    }

    /// Makes the edit last taken back again, as ⇧⌘Z does.
    pub fn redo(&mut self, cx: &mut Context<Self>) {
        self.change(cx, |page| page.redo());
    }

    /// Gives the editor the focus.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    /// Whether the editor, or a menu of its own, has the focus.
    pub fn is_focused(&self, window: &Window) -> bool {
        self.menu.is_some() || self.focus.is_focused(window)
    }

    /// Boundaries between whole rows, measured from the top of the displayed viewport.
    /// A table or a row of columns can only be cut after its last block.
    pub(crate) fn split_points(&self) -> Vec<(usize, Pixels)> {
        let viewport = self.list.viewport_bounds();
        let mut points = std::collections::BTreeMap::new();
        for (&block, bounds) in &self.block_bounds {
            if block >= self.blocks().len() {
                continue;
            }
            let next = self.grid.blocks(self.grid.row(block)).end;
            if next < self.blocks().len() {
                let bottom = bounds.bottom() - viewport.top() + px(4.) * self.canvas_scale;
                let edge = points.entry(next).or_insert(bottom);
                *edge = (*edge).max(bottom);
            }
        }
        points
            .into_iter()
            .filter(|(_, y)| *y > px(0.) && *y < viewport.size.height)
            .collect()
    }

    /// Start an edit at a window point in the rendered document.
    pub fn focus_at(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.focus(window, cx);
        if let Some((pos, row)) = self.place_at(at) {
            self.act(cx, |p| p.select(pos, false));
            self.visual_row = row;
        }
    }

    /// Move the caret to a row and scroll it into view, for instance when following a card back to the page.
    pub fn reveal_block(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.is_composing() && index < self.page.blocks().len() {
            self.act(cx, |page| page.select(page::Pos::end_of(page.blocks(), index), false));
        }
    }

    /// Enter splits a title at the cursor. ArrowDown moves into the first paragraph.
    pub fn enter_body(&mut self, suffix: Option<&str>, cx: &mut Context<Self>) {
        self.change(cx, |page| page.enter_body(suffix));
    }

    /// Hide the document header while editing the note in a canvas.
    pub fn set_embedded(&mut self, embedded: bool, cx: &mut Context<Self>) {
        self.embedded = embedded;
        if !embedded {
            self.canvas_scale = 1.;
        }
        self.frame = None;
        self.list.remeasure();
        cx.notify();
    }

    /// Match the canvas scale without changing the document's own text style.
    pub(crate) fn set_canvas_scale(&mut self, scale: f32, cx: &mut Context<Self>) {
        if self.canvas_scale != scale {
            self.canvas_scale = scale;
            self.list.remeasure();
            cx.notify();
        }
    }

    /// Add a section at the end, independently of the current cursor. Undo removes the entire insertion.
    pub fn append_blocks(&mut self, mut blocks: Vec<Block>, cx: &mut Context<Self>) {
        blocks.iter_mut().for_each(Block::tidy);
        if !blocks.is_empty() {
            self.change(cx, |page| page.append(blocks));
        }
    }

    /// Adds a part at an empty line or immediately after the current block, as a single undoable edit.
    pub fn insert_part(&mut self, mut part: Block, cx: &mut Context<Self>) {
        part.tidy();
        self.change(cx, |page| page.insert_row(part));
    }

    /// The width of the block at the cursor in quarters, or zero for a normal line.
    /// Tables and dividers always occupy a row of their own.
    pub fn part_width(&self) -> Option<u8> {
        let row = &self.page.blocks()[self.page.head().block];
        (!matches!(row.kind, BlockKind::Table { .. } | BlockKind::Divider)).then_some(row.span)
    }

    /// Sets the width of the block at the cursor. Zero returns it to the normal flow of text.
    pub fn set_part_width(&mut self, span: u8, cx: &mut Context<Self>) {
        let block = self.page.head().block;
        self.change(cx, |page| page.set_span(block..block + 1, span));
    }

    fn ask_for_image(&mut self, block: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only || self.page.is_composing() {
            return;
        }
        let Some(BlockKind::Image { key }) = self.page.blocks().get(block).map(|row| &row.kind) else {
            return;
        };
        let replacing = (!self.page.is_empty_image(block)).then(|| key.clone());
        self.focus(window, cx);
        if replacing.is_none() && self.page.head().block != block {
            self.act(cx, |page| page.select(page::Pos::text(block, 0), false));
        }
        let request = self.reserve_image(block, replacing);
        cx.emit(PageEditorEvent::FillImage(request));
    }

    fn reserve_image(&mut self, block: usize, replacing: Option<String>) -> u64 {
        self.image_request += 1;
        self.image_slot = Some(ImageSlot { block, replacing });
        self.image_request
    }

    /// Reserve the row at a drop point, or at the focused caret for a paste, before decoding starts.
    pub fn receive_image(
        &mut self,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        if self.read_only
            || self.page.is_composing()
            || self.preview.is_some()
            || self.crop.is_some()
            || self.menu.is_some()
            || !self.focus.is_rendered(window)
        {
            return None;
        }
        let block = if let Some(at) = at {
            if !self
                .drop_area
                .as_ref()
                .is_some_and(|area| area.is_hovered_at(at, window))
            {
                return None;
            }
            let (pos, _) = self.place_at(at)?;
            self.focus(window, cx);
            self.act(cx, |page| page.select(pos, false));
            pos.block
        } else {
            if !self.focus.is_focused(window) {
                return None;
            }
            self.page.head().block
        };
        self.slash = None;
        Some(self.reserve_image(block, None))
    }

    /// Complete the requested edit. A newer request or removal cancels the old one.
    pub fn fill_image(&mut self, request: u64, key: String, cx: &mut Context<Self>) {
        if self.image_request != request {
            return;
        }
        let Some(ImageSlot { block, replacing }) = self.image_slot.take() else {
            return;
        };
        if key.is_empty() {
            return;
        }
        if let Some(old) = replacing {
            // Carry over the width, never a crop tied to the previous source.
            let next = match self.picture_sizing {
                Some(sizing) => (sizing.resize)(&key, (sizing.percent)(&old)),
                None => key,
            };
            self.change(cx, |page| page.replace_image(block, &old, next));
            self.follow = false;
        } else {
            self.change(cx, |page| {
                if page.is_empty_image(block) {
                    page.fill_image(block, key);
                } else {
                    page.insert_choice(block, words::Insert::Block(BlockKind::Image { key }));
                }
            });
        }
    }

    /// Puts a known image at the cursor, as an edit of the user's.
    pub fn insert_image(&mut self, key: impl Into<String>, cx: &mut Context<Self>) {
        if !self.read_only {
            let kind = BlockKind::Image { key: key.into() };
            self.act(cx, |page| page.insert_row(Block::new(kind, "")));
        }
    }

    /// Makes what is selected a link, as an edit of the user's: what [`PageEditorEvent::PickLink`] asks for.
    pub fn set_link(&mut self, target: impl AsRef<str>, cx: &mut Context<Self>) {
        self.linking = false;
        self.change(cx, |page| page.set_link(target.as_ref()));
        cx.notify();
    }

    /// Commits what the IME composes, as it is.
    fn commit(&mut self, cx: &mut Context<Self>) {
        if self.page.is_composing() {
            self.write(cx, |page| {
                let written = page.commit().unwrap_or_default();
                page.apply_mark(written.clone());
                written
            });
        }
    }

    /// An edit that does not come from a key, unless the page can only be read or the IME composes in it.
    fn change(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Page)) {
        if !self.read_only && !self.page.is_composing() {
            self.act(cx, edit);
        }
    }

    /// Something the user does to the page, or in it.
    fn act(&mut self, cx: &mut Context<Self>, act: impl FnOnce(&mut Page)) {
        let revision = self.page.revision();
        act(&mut self.page);
        self.visual_row = None;
        self.goal_x = None;
        self.take_changes();
        self.check_slash();
        self.follow = true;
        if self.page.selection().is_empty() {
            self.coloring = false;
        }
        // A browser shows the cursor again whenever it moves.
        if self.blink.is_some() {
            self.start_blink(cx);
        }
        if self.page.revision() != revision {
            cx.emit(PageEditorEvent::Change);
        }
        cx.notify();
    }

    /// Something written, which `write` gives the place of in the row the cursor is in. A slash opens the list of what can
    /// be put in.
    fn write(&mut self, cx: &mut Context<Self>, write: impl FnOnce(&mut Page) -> Range<usize>) {
        let mut written = 0..0;
        self.act(cx, |page| written = write(page));
        let head = self.page.head();
        if self.page.live && self.slash.is_some() && !self.page.is_composing() && !written.is_empty() {
            self.slash = None;
        }
        if self.slash.is_some() || head.field != Field::Text {
            return;
        }
        let before = &self.page.text_of(head.block, Field::Text)[..head.offset];
        let (start, current) = if let Some(prefix) = before.strip_suffix(is_slash) {
            (prefix.len(), 0)
        } else if self.page.commands
            && let Some(start) = before.rfind(is_slash)
            && !before[start..].contains(char::is_whitespace)
        {
            (start, 0)
        } else if self.page.live
            && !self.page.is_composing()
            && !written.is_empty()
            && let Some(prefix) = before.strip_suffix(PageWords::get(cx).image.as_ref())
            && let Some(prefix) = prefix.strip_suffix(is_slash)
            && (prefix.is_empty() || prefix.ends_with(char::is_whitespace))
        {
            (prefix.len(), view::image_index())
        } else {
            return;
        };
        let in_word = before[..start]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_ascii_alphanumeric() || is_slash(c) || c == ':');
        if (self.markdown.is_none() || !self.page.is_composing())
            && (current != 0 || written.contains(&start))
            && !in_word
        {
            self.slash = Some(Slash {
                query_len: head.offset - start,
                block: head.block,
                start,
                current,
                expanded: false,
                child: None,
                linger: None,
                scroll: ScrollHandle::new(),
            });
        }
    }

    /// Closes the list of what can be put in when the cursor is no longer after its slash.
    fn check_slash(&mut self) {
        let Some(slash) = &self.slash else { return };
        let head = self.page.head();
        let after = head.is_in(slash.block, Field::Text)
            && self.page.selection().is_empty()
            && self
                .page
                .text_of(head.block, Field::Text)
                .get(slash.start..head.offset)
                .is_some_and(|written| written.starts_with(is_slash) && !written.contains(char::is_whitespace));
        if !after {
            self.slash = None;
        } else if self.page.commands
            && let Some(slash) = &mut self.slash
            && slash.query_len != head.offset - slash.start
        {
            slash.query_len = head.offset - slash.start;
            slash.current = 0;
            slash.child = None;
            slash.linger = None;
            slash.scroll = ScrollHandle::new();
        }
    }

    /// Tells the list which rows changed.
    fn take_changes(&mut self) {
        let changes = self.page.take_changes();
        if !changes.is_empty() {
            self.picture_drag = None;
            if self.crop.as_ref().is_some_and(|crop| {
                changes.iter().any(|(range, count)| {
                    range.contains(&crop.block) || (range.start <= crop.block && range.len() != *count)
                })
            }) {
                self.crop = None;
            }
        }
        if self.page.live && !changes.is_empty() {
            // Changes are sequential, so only the final ranges are safe to read after several splices.
            let parsed = |mut row: Block| {
                markdown::restore_heading(&mut row);
                row
            };
            let rows = self.page.blocks();
            if let [(old, count)] = changes.as_slice() {
                self.live_blocks.splice(
                    old.clone(),
                    rows[old.start..old.start + count].iter().cloned().map(parsed),
                );
            } else if changes.iter().all(|(range, count)| range.len() == *count) {
                for (range, _) in &changes {
                    for i in range.clone() {
                        self.live_blocks[i] = parsed(rows[i].clone());
                    }
                }
            } else {
                self.live_blocks = rows.iter().cloned().map(parsed).collect();
            }
        }
        // Follow edits before the slot, but do not guess which image to fill if the slot itself was replaced.
        for (old, count) in &changes {
            let Some(slot) = &mut self.image_slot else { break };
            if old.contains(&slot.block) {
                self.image_slot = None;
            } else if old.end <= slot.block {
                slot.block = slot.block - old.len() + count;
            }
        }
        if self.page.take_reshaped() {
            self.resizing = None;
            self.sizing_part = None;
            self.numbers.clear();
            let width = self.frame.as_ref().map_or(px(0.), |frame| frame.width);
            if self.reflow(width, true) {
                return;
            }
        }
        for (range, count) in changes {
            if self.grid.active() {
                let start = self.grid.row(range.start);
                let end = self.grid.row(range.end.saturating_sub(1));
                self.list.remeasure_items(start..end + 1);
            } else if range.len() == count {
                self.list.remeasure_items(range);
            } else {
                // The rows after it are no longer where they were painted.
                self.painted.retain(|(block, _), _| *block < range.start);
                let start = range.start;
                self.list.splice(range, count);
                // The rows beside them may now be the first or the last, or no longer be.
                for beside in [start.checked_sub(1), Some(start + count)].into_iter().flatten() {
                    if beside < self.list.item_count() {
                        self.list.remeasure_items(beside..beside + 1);
                    }
                }
            }
        }
    }

    /// Tells the owner that the focus went, unless it is in the menu or comes back for what is to be pasted.
    fn tell_blur(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.blur_held && self.menu.is_none() && !self.pasting && !self.focus.is_focused(window) {
            self.blur_held = false;
            cx.emit(PageEditorEvent::Blur);
        }
    }

    fn start_blink(&mut self, cx: &mut Context<Self>) {
        self.caret_shown = true;
        self.blink = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(BLINK).await;
                let blinked = this.update(cx, |this, cx| {
                    this.caret_shown = !this.caret_shown;
                    cx.notify();
                });
                if blinked.is_err() {
                    break;
                }
            }
        }));
    }
}

fn is_slash(c: char) -> bool {
    matches!(c, '/' | '／')
}

#[cfg(test)]
mod tests;
