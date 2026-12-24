//! EasyUI's Data Table (`DataTable.tsx`): rows under a sticky header that sort by a column (a click goes ascending,
//! descending, then back to the rows' own order), a checkbox per row with select-all and Shift-click ranges, a bar of
//! bulk actions while rows are selected, a search field, "Show more" paging, and an empty state. When the order
//! changes, the rows glide to their new places. Narrower than [`DataTable::card_breakpoint`], the rows stack as
//! cards with a sort menu. [`Sparkline`] and [`DeltaPill`] are made to go in its cells.
//!
//! A table is an [`Entity`] (it owns its search field): make it with `cx.new(|cx| DataTable::new(…, window, cx))`.
//! Its rows are any type that implements [`DataTableRow`] (EasyUI's `T extends { id }`, with `row[key]` as
//! [`DataTableRow::value`]); its columns are [`DataTableColumn`]s.
//!
//! By default the rows are drawn with GPUI's `uniform_list`, so only the rows in view are built, however many there
//! are. That needs every row to be as tall as the first: the cells' text does not wrap (it is cut with "…"). For a
//! table in a scrolling page, [wrap the rows](DataTable::wrap_rows) to let the page scroll them with the text around.
//!
//! ```no_run
//! use egpui::data_table::{CellValue, DataTable, DataTableColumn, DataTableRow, RowId, Sort};
//! use gpui::{App, AppContext, Window};
//!
//! struct Product {
//!     id: i64,
//!     name: String,
//!     revenue: f64,
//! }
//!
//! impl DataTableRow for Product {
//!     fn id(&self) -> RowId {
//!         self.id.into()
//!     }
//!     fn value(&self, key: &str) -> CellValue {
//!         match key {
//!             "name" => self.name.clone().into(),
//!             "revenue" => self.revenue.into(),
//!             _ => CellValue::Null,
//!         }
//!     }
//! }
//!
//! fn table(products: Vec<Product>, window: &mut Window, cx: &mut App) {
//!     let columns = vec![
//!         DataTableColumn::new("name", "Product").primary(true),
//!         DataTableColumn::new("revenue", "Revenue").align(egpui::data_table::ColumnAlign::Right),
//!     ];
//!     let _table = cx.new(|cx| {
//!         DataTable::new("products", products, columns, window, cx).default_sort(Sort::desc("revenue"))
//!     });
//! }
//! ```
//!
//! # EasyUI との違い
//!
//! - A bounded table uses `uniform_list`, so even a custom cell must keep to one height. With [`DataTable::wrap_rows`]
//!   the table grows with the rows on the current page and they are measured individually.
//! - [`DataTable::labels`] lets the caller translate the toolbar, sort menu, empty state and paging controls.
//!   [`DataTable::show_count`] can omit the toolbar when it would only show a row count.
//! - [`GoodWhen::Neither`] keeps the arrow of a change but gives it the neutral colors.
//! - [`DataTable::background`] sets the ground of the table, its header and the cards (EasyUI's `dark:bg-background`
//!   is a page's background, which an app may not share).
//! - `toolbar`, `emptyState` and `bulkActions` are functions that build the element each frame (an element is drawn
//!   once in GPUI, and the table draws every frame).
//! - `getRowLabel`, `ariaLabel` and the screen reader's announcements are left out: EGPUI fills no accessibility tree.
//!   `className` is left out too: put the table in an element of your own to size or space it.
//! - A row with `onRowClick` takes no click that a checkbox or another of the table's buttons took. EasyUI also skips
//!   clicks on any `<button>`, `<a>`, `<input>`, `<select>` or `<label>` in a cell; in a cell of your own, stop the
//!   click's propagation for that.
//! - The table's rounded corners do not clip the rows (GPUI clips to rectangles only): the rows have no ground of
//!   their own except when hovered or selected, and the header and the last row round their own corners. A hovered or
//!   selected row cut at the bottom edge of the scrolled list keeps its square corners.
//! - The rows scroll below the header rather than under it, so the header's 90% ground and `backdrop-blur` never
//!   show a row through it. Its shadow while scrolled is drawn below it, as in EasyUI.
//! - The scrollbar of the rows is drawn by the table as easyui.site styles every `::-webkit-scrollbar`: 6px wide at
//!   the right edge (the rows are 6px narrower while it shows), a round thumb of `border` (`border-hover` under the
//!   pointer) on a track of `bg`, cut by the card's rounded corner. Dragging the thumb and pressing the track scroll
//!   the rows; the OS's overlay scrollbars and its setting to hide them are not followed.
//! - `min-w-[560px]` and the sideways scrolling it gives a narrow table are left out: below the card breakpoint
//!   (640px by default) the rows are cards anyway.
//! - The native `<select>` of the card mode's sort menu is a field that opens a list of its options below it.
//! - `active:scale-[…]` shrinks a button's ground; its label keeps its size (GPUI has no `transform`).
//! - Text colors that change on hover change at once (`transition-colors` moves the grounds only).
//! - A row that leaves the view while gliding is drawn until it is out of view; a [`Sparkline`] draws its line again
//!   when its row comes back into view (GPUI builds only the rows in view).
//! - Dates show as `M/D/YYYY` in UTC (`toLocaleDateString()` uses the browser's locale and time zone), and sort and
//!   search as EasyUI does. Text sorts as `localeCompare(…, { numeric: true, sensitivity: "base" })` for Latin
//!   letters, digits, spaces and punctuation; other scripts sort by code point.
//! - The letter spacing the texts take from easyui.site's `body` (-0.011em) is left out, so they are about 2% longer.
//! - `useReducedMotion` is not followed: GPUI does not read the system's setting.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::ops::Range;
use std::rc::Rc;
use web_time::Instant;

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Div, ElementId, Entity, FontWeight, Hsla, IntoElement, KeyDownEvent,
    ListSizingBehavior, MouseButton, ParentElement, Pixels, Point, Render, RenderOnce, SharedString, Stateful, Styled,
    Subscription, UniformListDecoration, UniformListScrollHandle, WeakEntity, Window, canvas, div, prelude::*, px,
    relative, uniform_list,
};

use crate::data::{self, EASE_OUT, NativeSelect, PathIcon, child_id, hex};
use crate::motion::{self, Spring, Tween, transition_color};
use crate::scrollbar::{self, Scrollbar};
use crate::tailwind::{
    BREAKPOINT_SM, EMERALD_400, EMERALD_500, EMERALD_600, NEUTRAL_50, NEUTRAL_100, NEUTRAL_200, NEUTRAL_300,
    NEUTRAL_400, NEUTRAL_500, NEUTRAL_600, NEUTRAL_700, NEUTRAL_800, NEUTRAL_900, ROSE_400, ROSE_500, ROSE_600,
};
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{ActiveTheme, Theme};
use crate::truncate::TruncatedText;
use crate::vector::{self, P, Paint};
use {crate::canvas_2d, crate::focus::keyed_focus, crate::layout, crate::tailwind::TailwindText};

/// The height of the header row: `h-11` and its 1px bottom border.
const HEADER_HEIGHT: f32 = 45.;
/// `exit={{ opacity: 0, transition: { duration: 0.15 } }}` of a row.
const EXIT: Tween = Tween::ease_in_out(0.15);
const BAR_ENTER: Tween = Tween::new(0.2, EASE_OUT);
const BAR_EXIT: Tween = Tween::ease_in_out(0.12);

// ---------------------------------------------------------------------------------------------------------------
// Rows and values

/// A row's `id`: a number or a string.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RowId {
    /// A number.
    Number(i64),
    /// A string.
    Text(SharedString),
}

impl RowId {
    fn key(&self) -> String {
        match self {
            RowId::Number(n) => format!("n{n}"),
            RowId::Text(text) => format!("s{text}"),
        }
    }
}

impl fmt::Display for RowId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RowId::Number(n) => write!(f, "{n}"),
            RowId::Text(text) => f.write_str(text),
        }
    }
}

macro_rules! row_id_from_int {
    ($($t:ty),*) => {$(
        impl From<$t> for RowId {
            fn from(n: $t) -> Self {
                RowId::Number(n as i64)
            }
        }
    )*};
}
row_id_from_int!(i32, i64, u32, u64, usize);

impl From<&'static str> for RowId {
    fn from(text: &'static str) -> Self {
        RowId::Text(text.into())
    }
}

impl From<String> for RowId {
    fn from(text: String) -> Self {
        RowId::Text(text.into())
    }
}

impl From<SharedString> for RowId {
    fn from(text: SharedString) -> Self {
        RowId::Text(text)
    }
}

/// A value a column reads from a row, which it sorts and searches by (EasyUI's `Primitive`).
#[derive(Clone, Debug, Default, PartialEq)]
pub enum CellValue {
    /// `null` or `undefined`: shown as "—", sorted last either way, never matched by a search.
    #[default]
    Null,
    /// A boolean: sorted as 0 and 1.
    Bool(bool),
    /// A number.
    Number(f64),
    /// A string.
    Text(SharedString),
    /// A `Date`, in milliseconds since 1970-01-01 UTC.
    Date(i64),
}

impl CellValue {
    /// The number it sorts as, if it sorts as a number: a number, a date's time, a boolean's 0 or 1.
    fn as_number(&self) -> Option<f64> {
        match self {
            CellValue::Number(n) => Some(*n),
            CellValue::Date(ms) => Some(*ms as f64),
            CellValue::Bool(b) => Some(if *b { 1. } else { 0. }),
            _ => None,
        }
    }

    /// `String(v)` after `compareValues` turned dates and booleans into numbers.
    fn sort_text(&self) -> String {
        match self {
            CellValue::Text(text) => text.to_string(),
            CellValue::Null => "null".into(),
            value => js_number(value.as_number().unwrap_or_default()),
        }
    }

    /// What a search matches it by: `String(v)`, a date's `toISOString()`.
    fn search_text(&self) -> Option<String> {
        match self {
            CellValue::Null => None,
            CellValue::Bool(b) => Some(b.to_string()),
            CellValue::Number(n) => Some(js_number(*n)),
            CellValue::Text(text) => Some(text.to_string()),
            CellValue::Date(ms) => Some(iso_date(*ms)),
        }
    }

    /// What a cell without a `cell` shows: `String(v)`, a date's `toLocaleDateString()`.
    fn display(&self) -> Option<String> {
        match self {
            CellValue::Date(ms) => {
                let (y, m, d) = civil(ms.div_euclid(86_400_000));
                Some(format!("{m}/{d}/{y}"))
            }
            value => value.search_text(),
        }
    }
}

macro_rules! cell_from_number {
    ($($t:ty),*) => {$(
        impl From<$t> for CellValue {
            fn from(n: $t) -> Self {
                CellValue::Number(n as f64)
            }
        }
    )*};
}
cell_from_number!(f32, f64, i32, i64, u32, u64, usize);

impl From<bool> for CellValue {
    fn from(b: bool) -> Self {
        CellValue::Bool(b)
    }
}

impl From<&str> for CellValue {
    fn from(text: &str) -> Self {
        CellValue::Text(SharedString::from(text.to_string()))
    }
}

impl From<String> for CellValue {
    fn from(text: String) -> Self {
        CellValue::Text(text.into())
    }
}

impl From<SharedString> for CellValue {
    fn from(text: SharedString) -> Self {
        CellValue::Text(text)
    }
}

impl<V: Into<CellValue>> From<Option<V>> for CellValue {
    fn from(value: Option<V>) -> Self {
        value.map_or(CellValue::Null, Into::into)
    }
}

/// A row of a [`DataTable`].
pub trait DataTableRow: 'static {
    /// The row's `id`, which tells it apart from the others.
    fn id(&self) -> RowId;

    /// `row[key]`: what a column of `key` without an [`DataTableColumn::accessor`] reads.
    fn value(&self, key: &str) -> CellValue {
        let _ = key;
        CellValue::Null
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Columns

/// Where a column puts its header and its cells' content.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ColumnAlign {
    /// `left` (the default).
    #[default]
    Left,
    /// `right`.
    Right,
    /// `center`.
    Center,
}

/// A column's grid track (EasyUI's `width`).
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum ColumnWidth {
    /// `"120px"`.
    Px(f32),
    /// `"minmax(0, 2fr)"`: a share of the width left by the fixed columns.
    Fr(f32),
}

/// Which way a column sorts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SortDirection {
    /// `asc`.
    Asc,
    /// `desc`.
    Desc,
}

/// The column the rows sort by, and which way (EasyUI's `SortState` when not `null`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Sort {
    /// The column's `key`.
    pub key: SharedString,
    /// Which way.
    pub dir: SortDirection,
}

impl Sort {
    /// Ascending by the column `key`.
    pub fn asc(key: impl Into<SharedString>) -> Self {
        Self {
            key: key.into(),
            dir: SortDirection::Asc,
        }
    }

    /// Descending by the column `key`.
    pub fn desc(key: impl Into<SharedString>) -> Self {
        Self {
            key: key.into(),
            dir: SortDirection::Desc,
        }
    }
}

/// How tall the rows are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Density {
    /// At least 60px, 14px above and below the cells (the default).
    #[default]
    Comfortable,
    /// At least 44px, 8px above and below.
    Compact,
}

type Accessor<T> = Rc<dyn Fn(&T) -> CellValue>;
type CellFn<T> = Rc<dyn Fn(&T, &mut Window, &mut App) -> AnyElement>;

/// A column of a [`DataTable`] (EasyUI's `DataTableColumn<T>`).
pub struct DataTableColumn<T> {
    key: SharedString,
    header: SharedString,
    accessor: Option<Accessor<T>>,
    cell: Option<CellFn<T>>,
    align: ColumnAlign,
    sortable: bool,
    width: Option<ColumnWidth>,
    primary: bool,
    hide_on_mobile: bool,
    mobile_label: Option<SharedString>,
    full_width_on_mobile: bool,
}

impl<T> Clone for DataTableColumn<T> {
    fn clone(&self) -> Self {
        Self {
            key: self.key.clone(),
            header: self.header.clone(),
            accessor: self.accessor.clone(),
            cell: self.cell.clone(),
            align: self.align,
            sortable: self.sortable,
            width: self.width,
            primary: self.primary,
            hide_on_mobile: self.hide_on_mobile,
            mobile_label: self.mobile_label.clone(),
            full_width_on_mobile: self.full_width_on_mobile,
        }
    }
}

impl<T: 'static> DataTableColumn<T> {
    /// A column of `key` (its id, and what it reads from a row by default) under `header`.
    pub fn new(key: impl Into<SharedString>, header: impl Into<SharedString>) -> Self {
        Self {
            key: key.into(),
            header: header.into(),
            accessor: None,
            cell: None,
            align: ColumnAlign::Left,
            sortable: true,
            width: None,
            primary: false,
            hide_on_mobile: false,
            mobile_label: None,
            full_width_on_mobile: false,
        }
    }

    /// The value it sorts and searches by (by default [`DataTableRow::value`] of its key).
    pub fn accessor(mut self, accessor: impl Fn(&T) -> CellValue + 'static) -> Self {
        self.accessor = Some(Rc::new(accessor));
        self
    }

    /// What its cells show (by default the value as text).
    pub fn cell<E: IntoElement>(mut self, cell: impl Fn(&T, &mut Window, &mut App) -> E + 'static) -> Self {
        self.cell = Some(Rc::new(move |row, window, cx| cell(row, window, cx).into_any_element()));
        self
    }

    /// Where its header and cells put their content.
    pub fn align(mut self, align: ColumnAlign) -> Self {
        self.align = align;
        self
    }

    /// Whether its header sorts the rows (on by default).
    pub fn sortable(mut self, sortable: bool) -> Self {
        self.sortable = sortable;
        self
    }

    /// Its track. By default `minmax(0, 1.8fr)` for the primary column and `minmax(0, 1fr)` for the others.
    pub fn width(mut self, width: ColumnWidth) -> Self {
        self.width = Some(width);
        self
    }

    /// Makes it the cards' title (by default the first column is).
    pub fn primary(mut self, primary: bool) -> Self {
        self.primary = primary;
        self
    }

    /// Leaves it out of the cards.
    pub fn hide_on_mobile(mut self, hide: bool) -> Self {
        self.hide_on_mobile = hide;
        self
    }

    /// Its label on the cards (by default its header).
    pub fn mobile_label(mut self, label: impl Into<SharedString>) -> Self {
        self.mobile_label = Some(label.into());
        self
    }

    /// Gives its cell the whole width of a card.
    pub fn full_width_on_mobile(mut self, full: bool) -> Self {
        self.full_width_on_mobile = full;
        self
    }

    fn read(&self, row: &T) -> CellValue
    where
        T: DataTableRow,
    {
        match &self.accessor {
            Some(accessor) => accessor(row),
            None => row.value(&self.key),
        }
    }

    fn track(&self, primary: bool) -> ColumnWidth {
        self.width.unwrap_or(if primary {
            ColumnWidth::Fr(1.8)
        } else {
            ColumnWidth::Fr(1.)
        })
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The table

type SortHandler = Rc<dyn Fn(&Option<Sort>, &mut Window, &mut App)>;
type SelectionHandler = Rc<dyn Fn(&[RowId], &mut Window, &mut App)>;
type IdsElement = Rc<dyn Fn(&[RowId], &mut Window, &mut App) -> AnyElement>;
type Element = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;
type RowHandler<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;
type SearchText<T> = Rc<dyn Fn(&T) -> String>;
type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The colors of the table, in the light or the dark theme.
#[derive(Clone, Copy)]
struct Colors {
    dark: bool,
    /// `bg-white`, `dark:bg-[#0b0b0c]`.
    surface: Hsla,
    /// `border-black/[0.06]`, `dark:border-white/[0.07]`.
    hairline: Hsla,
    /// `text-neutral-900`, `dark:text-neutral-100`.
    strong: Hsla,
    /// `text-neutral-700`, `dark:text-neutral-300`.
    body: Hsla,
    /// `text-neutral-500`.
    muted: Hsla,
    /// `text-neutral-400`.
    faint: Hsla,
    /// `bg-black/[0.04]`, `dark:bg-white/[0.05]`.
    field: Hsla,
    /// `bg-black/[0.05]`, `dark:bg-white/[0.07]`.
    soft: Hsla,
}

impl Colors {
    fn of(theme: &Theme) -> Self {
        let dark = theme.is_dark();
        let pick = |light: Hsla, dark_color: Hsla| if dark { dark_color } else { light };
        let black = gpui::black();
        let white = gpui::white();
        Self {
            dark,
            surface: pick(white, hex(0x0b0b0c)),
            hairline: pick(black.opacity(0.06), white.opacity(0.07)),
            strong: pick(hex(NEUTRAL_900), hex(NEUTRAL_100)),
            body: pick(hex(NEUTRAL_700), hex(NEUTRAL_300)),
            muted: hex(NEUTRAL_500),
            faint: hex(NEUTRAL_400),
            field: pick(black.opacity(0.04), white.opacity(0.05)),
            soft: pick(black.opacity(0.05), white.opacity(0.07)),
        }
    }

    fn pick(&self, light: Hsla, dark: Hsla) -> Hsla {
        if self.dark { dark } else { light }
    }
}

/// A row placed in the order last drawn: where its layout put it (from the top of the rows).
struct Placed<T> {
    id: RowId,
    row: Rc<T>,
    top: f32,
}

/// A row on its way from where it was drawn to its place: its offset from the place when it set off.
struct Glide {
    from: f32,
    started: Instant,
}

/// A row that left (a search hid it, the page got shorter), fading where it was.
struct Leaving<T> {
    id: RowId,
    row: Rc<T>,
    top: f32,
    started: Instant,
}

/// framer-motion's `layout="position"` and `AnimatePresence mode="popLayout"` for the rows.
struct RowMotion<T> {
    spring: Spring,
    settle: f32,
    order: Vec<Placed<T>>,
    cards: bool,
    glides: HashMap<RowId, Glide>,
    leaving: Vec<Leaving<T>>,
    /// The table rows' height, as `uniform_list` measured it.
    row_height: f32,
    /// The heights of the cards or wrapping rows, as they were last drawn.
    heights: HashMap<RowId, f32>,
}

impl<T> RowMotion<T> {
    fn new(row_height: f32) -> Self {
        let spring = Spring::from_duration(0.55, 0.04);
        Self {
            spring,
            settle: spring.duration().as_secs_f32(),
            order: Vec::new(),
            cards: false,
            glides: HashMap::new(),
            leaving: Vec::new(),
            row_height,
            heights: HashMap::new(),
        }
    }

    fn offset(&self, id: &RowId, now: Instant) -> f32 {
        self.glides.get(id).map_or(0., |glide| {
            let t = now.saturating_duration_since(glide.started).as_secs_f32();
            self.spring.at(glide.from, 0., 0., t).0
        })
    }

    /// Takes the rows' new order: those that were drawn glide from where they are drawn now, and those that are gone
    /// fade where they are.
    fn reorder(&mut self, next: Vec<Placed<T>>, cards: bool, now: Instant) {
        let same = cards == self.cards
            && next.len() == self.order.len()
            && next.iter().zip(&self.order).all(|(a, b)| a.id == b.id);
        if cards != self.cards {
            self.glides.clear();
            self.leaving.clear();
        } else if !same {
            let drawn: HashMap<RowId, f32> = self
                .order
                .iter()
                .map(|placed| (placed.id.clone(), placed.top + self.offset(&placed.id, now)))
                .collect();
            let present: HashSet<&RowId> = next.iter().map(|placed| &placed.id).collect();
            self.leaving.retain(|leaving| !present.contains(&leaving.id));
            for placed in &self.order {
                if !present.contains(&placed.id) {
                    self.leaving.push(Leaving {
                        id: placed.id.clone(),
                        row: placed.row.clone(),
                        top: drawn[&placed.id],
                        started: now,
                    });
                }
            }
            for placed in &next {
                match drawn.get(&placed.id) {
                    Some(at) if (at - placed.top).abs() > 0.5 => {
                        self.glides.insert(
                            placed.id.clone(),
                            Glide {
                                from: at - placed.top,
                                started: now,
                            },
                        );
                    }
                    _ => {
                        self.glides.remove(&placed.id);
                    }
                }
            }
        }
        self.order = next;
        self.cards = cards;
        let settle = self.settle;
        self.glides
            .retain(|_, glide| now.saturating_duration_since(glide.started).as_secs_f32() < settle);
        self.leaving
            .retain(|leaving| now.saturating_duration_since(leaving.started).as_secs_f32() < EXIT.duration);
    }

    fn moving(&self) -> bool {
        !self.glides.is_empty() || !self.leaving.is_empty()
    }
}

fn fade(leaving: &Leaving<impl Sized>, now: Instant) -> f32 {
    let t = now.saturating_duration_since(leaving.started).as_secs_f32() / EXIT.duration;
    1. - EXIT.easing.apply(t.min(1.))
}

/// Which bar the toolbar shows, and whether it is on its way out (`AnimatePresence mode="wait"`).
struct Bar {
    selection: bool,
    leaving: bool,
    started: Instant,
    /// The selection the selection bar shows, kept while it leaves.
    ids: Vec<RowId>,
}

struct Cache {
    key: (u64, String, Option<Sort>),
    processed: Rc<Vec<usize>>,
}

/// What a click, Enter or Space on a row or card does.
type RowClick = Rc<dyn Fn(&mut Window, &mut App)>;

/// The words used by a [`DataTable`]. Edit the defaults with [`DataTable::labels`].
#[non_exhaustive]
pub struct DataTableLabels {
    /// The number of rows after filtering.
    pub count: fn(usize) -> String,
    /// The number of selected rows.
    pub selected: fn(usize) -> String,
    /// Clear the selection.
    pub clear_selection: SharedString,
    /// The card menu's option for the original order.
    pub default_order: SharedString,
    /// The card menu's option for a sortable column, given its header.
    pub sort_by: fn(&str) -> String,
    /// The heading when there are no rows to show.
    pub no_results: SharedString,
    /// The explanation when the table has no rows.
    pub empty: SharedString,
    /// The explanation when no rows match the search, given the query.
    pub no_matches: fn(&str) -> String,
    /// Clear the search.
    pub clear_search: SharedString,
    /// The footer's count, given the number shown and the total after filtering.
    pub showing: fn(usize, usize) -> String,
    /// The button to show the next page, given how many more rows it will show.
    pub show_more: fn(usize) -> String,
}

impl Default for DataTableLabels {
    fn default() -> Self {
        Self {
            count: |n| format!("{n} rows"),
            selected: |n| format!("{n} selected"),
            clear_selection: "Clear".into(),
            default_order: "Sort: default order".into(),
            sort_by: |header| format!("Sort: {header}"),
            no_results: "No results".into(),
            empty: "There's nothing to show yet.".into(),
            no_matches: |query| format!("Nothing matches “{query}”."),
            clear_search: "Clear search".into(),
            showing: |shown, total| format!("Showing {shown} of {total}"),
            show_more: |n| format!("Show {n} more"),
        }
    }
}

/// A data table. See the [module](self).
pub struct DataTable<T: DataTableRow> {
    id: ElementId,
    rows: Vec<Rc<T>>,
    rows_version: u64,
    columns: Vec<DataTableColumn<T>>,
    selectable: bool,
    searchable: bool,
    show_count: bool,
    labels: DataTableLabels,
    background: Option<Hsla>,
    search_placeholder: SharedString,
    search_text: Option<SearchText<T>>,
    controlled_sort: Option<Option<Sort>>,
    inner_sort: Option<Sort>,
    on_sort_change: Option<SortHandler>,
    controlled_selected: Option<Vec<RowId>>,
    inner_selected: Vec<RowId>,
    on_selection_change: Option<SelectionHandler>,
    bulk_actions: Option<IdsElement>,
    toolbar: Option<Element>,
    page_size: usize,
    max_height: Option<f32>,
    density: Density,
    card_breakpoint: f32,
    on_row_click: Option<RowHandler<T>>,
    empty_state: Option<Element>,

    search: Entity<TextInput>,
    placeholder_shown: SharedString,
    query: String,
    limit: usize,
    last_clicked: Option<usize>,
    hovered_row: Option<RowId>,
    width: f32,
    scroll: UniformListScrollHandle,
    cache: Option<Cache>,
    visible: Rc<Vec<usize>>,
    selected_set: HashSet<RowId>,
    footer: bool,
    motion: RowMotion<T>,
    bar: Bar,
    _subscription: Subscription,
}

impl<T: DataTableRow> DataTable<T> {
    /// A table `id` of `rows` in `columns`.
    pub fn new(
        id: impl Into<ElementId>,
        rows: impl IntoIterator<Item = T>,
        columns: impl IntoIterator<Item = DataTableColumn<T>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder: SharedString = "Search…".into();
        let search = cx.new(|cx| TextInput::new(window, cx).placeholder(placeholder.clone()));
        let subscription = cx.subscribe(
            &search,
            |this: &mut Self, input, event: &TextInputEvent, cx| match event {
                TextInputEvent::Change => {
                    this.query = input.read(cx).value().to_string();
                    this.limit = this.page_size;
                    cx.notify();
                }
                // A `type="search"` field clears on Escape.
                TextInputEvent::Escape => this.clear_search(cx),
                _ => {}
            },
        );
        let long_ago = Instant::now()
            .checked_sub(std::time::Duration::from_secs(1))
            .unwrap_or_else(Instant::now);
        Self {
            id: id.into(),
            rows: rows.into_iter().map(Rc::new).collect(),
            rows_version: 0,
            columns: columns.into_iter().collect(),
            selectable: true,
            searchable: true,
            show_count: true,
            labels: DataTableLabels::default(),
            background: None,
            search_placeholder: placeholder.clone(),
            search_text: None,
            controlled_sort: None,
            inner_sort: None,
            on_sort_change: None,
            controlled_selected: None,
            inner_selected: Vec::new(),
            on_selection_change: None,
            bulk_actions: None,
            toolbar: None,
            page_size: 20,
            max_height: Some(520.),
            density: Density::Comfortable,
            card_breakpoint: 640.,
            on_row_click: None,
            empty_state: None,
            search,
            placeholder_shown: placeholder,
            query: String::new(),
            limit: 20,
            last_clicked: None,
            hovered_row: None,
            width: 960.,
            scroll: UniformListScrollHandle::new(),
            cache: None,
            visible: Rc::new(Vec::new()),
            selected_set: HashSet::new(),
            footer: false,
            motion: RowMotion::new(61.),
            bar: Bar {
                selection: false,
                leaving: false,
                started: long_ago,
                ids: Vec::new(),
            },
            _subscription: subscription,
        }
    }

    /// Whether to keep a toolbar that would only show the row count (on by default).
    pub fn show_count(mut self, show: bool) -> Self {
        self.show_count = show;
        self
    }

    /// Edit the words of the table. Set the search field's placeholder with [`Self::search_placeholder`].
    pub fn labels(mut self, edit: impl FnOnce(&mut DataTableLabels)) -> Self {
        edit(&mut self.labels);
        self
    }

    /// The ground of the table, its header and the cards.
    pub fn background(mut self, color: impl Into<Hsla>) -> Self {
        self.background = Some(color.into());
        self
    }

    /// Whether the rows have checkboxes (on by default).
    pub fn selectable(mut self, selectable: bool) -> Self {
        self.selectable = selectable;
        self
    }

    /// Whether the toolbar has a search field (on by default).
    pub fn searchable(mut self, searchable: bool) -> Self {
        self.searchable = searchable;
        self
    }

    /// The search field's placeholder ("Search…" by default).
    pub fn search_placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.search_placeholder = placeholder.into();
        self
    }

    /// More text of a row for a search to match.
    pub fn search_text(mut self, text: impl Fn(&T) -> String + 'static) -> Self {
        self.search_text = Some(Rc::new(text));
        self
    }

    /// The sort it starts with (none by default).
    pub fn default_sort(mut self, sort: impl Into<Option<Sort>>) -> Self {
        self.inner_sort = sort.into();
        self
    }

    /// Makes the parent keep the sort: the table sorts by `sort`, and asks [`DataTable::on_sort_change`] to change
    /// it. Change it later with [`DataTable::set_sort`].
    pub fn sort(mut self, sort: impl Into<Option<Sort>>) -> Self {
        self.controlled_sort = Some(sort.into());
        self
    }

    /// Runs `handler` with the sort a header, or the card mode's sort menu, picked.
    pub fn on_sort_change(mut self, handler: impl Fn(&Option<Sort>, &mut Window, &mut App) + 'static) -> Self {
        self.on_sort_change = Some(Rc::new(handler));
        self
    }

    /// Makes the parent keep the selection: the table shows `ids` selected, and asks
    /// [`DataTable::on_selection_change`] to change it. Change it later with [`DataTable::set_selected`].
    pub fn selected(mut self, ids: impl IntoIterator<Item = RowId>) -> Self {
        self.controlled_selected = Some(ids.into_iter().collect());
        self
    }

    /// Runs `handler` with the ids of the rows selected after a checkbox or "Clear" changed them.
    pub fn on_selection_change(mut self, handler: impl Fn(&[RowId], &mut Window, &mut App) + 'static) -> Self {
        self.on_selection_change = Some(Rc::new(handler));
        self
    }

    /// The buttons of the bar shown while rows are selected, built from their ids.
    pub fn bulk_actions<E: IntoElement>(
        mut self,
        actions: impl Fn(&[RowId], &mut Window, &mut App) -> E + 'static,
    ) -> Self {
        self.bulk_actions = Some(Rc::new(move |ids, window, cx| {
            actions(ids, window, cx).into_any_element()
        }));
        self
    }

    /// The right side of the toolbar.
    pub fn toolbar<E: IntoElement>(mut self, toolbar: impl Fn(&mut Window, &mut App) -> E + 'static) -> Self {
        self.toolbar = Some(Rc::new(move |window, cx| toolbar(window, cx).into_any_element()));
        self
    }

    /// The rows shown at first, and how many more "Show more" shows each time (20 by default; `usize::MAX` for all).
    pub fn page_size(mut self, page_size: usize) -> Self {
        self.page_size = page_size.max(1);
        self.limit = self.page_size;
        self
    }

    /// Let cell text wrap and the table grow to the height of all rows shown, for use in a scrolling page.
    /// This builds every row revealed by paging. [`Self::max_height`] restores fixed-height, virtualized rows.
    pub fn wrap_rows(mut self) -> Self {
        self.max_height = None;
        self
    }

    /// The height of the table, header included, past which its rows scroll (520px by default).
    pub fn max_height(mut self, height: Pixels) -> Self {
        self.max_height = Some(f32::from(height));
        self
    }

    /// How tall the rows are.
    pub fn density(mut self, density: Density) -> Self {
        self.density = density;
        self.motion.row_height = match density {
            Density::Comfortable => 61.,
            Density::Compact => 45.,
        };
        self
    }

    /// The width below which the rows are cards (640px by default).
    pub fn card_breakpoint(mut self, width: Pixels) -> Self {
        self.card_breakpoint = f32::from(width);
        self
    }

    /// Runs `handler` with a row clicked (or focused and given Enter or Space). The rows become tab stops.
    pub fn on_row_click(mut self, handler: impl Fn(&T, &mut Window, &mut App) + 'static) -> Self {
        self.on_row_click = Some(Rc::new(handler));
        self
    }

    /// What shows when no row is left, in place of "No results".
    pub fn empty_state<E: IntoElement>(mut self, empty: impl Fn(&mut Window, &mut App) -> E + 'static) -> Self {
        self.empty_state = Some(Rc::new(move |window, cx| empty(window, cx).into_any_element()));
        self
    }

    /// Replaces the rows.
    pub fn set_rows(&mut self, rows: impl IntoIterator<Item = T>, cx: &mut Context<Self>) {
        self.rows = rows.into_iter().map(Rc::new).collect();
        self.rows_version += 1;
        cx.notify();
    }

    /// The sort the parent keeps (see [`DataTable::sort`]).
    pub fn set_sort(&mut self, sort: Option<Sort>, cx: &mut Context<Self>) {
        self.controlled_sort = Some(sort);
        cx.notify();
    }

    /// The selection the parent keeps (see [`DataTable::selected`]).
    pub fn set_selected(&mut self, ids: impl IntoIterator<Item = RowId>, cx: &mut Context<Self>) {
        self.controlled_selected = Some(ids.into_iter().collect());
        cx.notify();
    }

    /// The sort it shows.
    pub fn current_sort(&self) -> Option<&Sort> {
        match &self.controlled_sort {
            Some(sort) => sort.as_ref(),
            None => self.inner_sort.as_ref(),
        }
    }

    /// The ids of the rows it shows selected.
    pub fn selected_ids(&self) -> &[RowId] {
        self.controlled_selected.as_deref().unwrap_or(&self.inner_selected)
    }

    /// The theme's colors, on [`Self::background`].
    fn colors(&self, cx: &App) -> Colors {
        let mut colors = Colors::of(cx.theme());
        if let Some(background) = self.background {
            colors.surface = background;
        }
        colors
    }

    fn has_toolbar(&self) -> bool {
        self.show_count || self.searchable || self.selectable || self.toolbar.is_some()
    }

    fn primary_index(&self) -> usize {
        self.columns.iter().position(|column| column.primary).unwrap_or(0)
    }

    /// The rows the search keeps, in the sort's order: indices into `rows`.
    fn processed(&mut self) -> Rc<Vec<usize>> {
        let key = (self.rows_version, self.query.clone(), self.current_sort().cloned());
        if let Some(cache) = &self.cache
            && cache.key == key
        {
            return cache.processed.clone();
        }
        let q = self.query.trim().to_lowercase();
        let mut list: Vec<usize> = (0..self.rows.len()).collect();
        if !q.is_empty() {
            list.retain(|&index| {
                let row = &*self.rows[index];
                if let Some(text) = &self.search_text
                    && text(row).to_lowercase().contains(&q)
                {
                    return true;
                }
                self.columns.iter().any(|column| {
                    column
                        .read(row)
                        .search_text()
                        .is_some_and(|text| text.to_lowercase().contains(&q))
                })
            });
        }
        if let Some(sort) = self.current_sort()
            && let Some(column) = self.columns.iter().find(|column| column.key == sort.key)
        {
            let values: Vec<CellValue> = list.iter().map(|&index| column.read(&self.rows[index])).collect();
            list = sort_order(&values, sort.dir).into_iter().map(|at| list[at]).collect();
        }
        let processed = Rc::new(list);
        self.cache = Some(Cache {
            key,
            processed: processed.clone(),
        });
        processed
    }

    fn set_sort_from_ui(&mut self, sort: Option<Sort>, window: &mut Window, cx: &mut Context<Self>) {
        if self.controlled_sort.is_none() {
            self.inner_sort = sort.clone();
        }
        if let Some(handler) = self.on_sort_change.clone() {
            window.defer(cx, move |window, cx| handler(&sort, window, cx));
        }
        cx.notify();
    }

    fn select(&mut self, ids: Vec<RowId>, window: &mut Window, cx: &mut Context<Self>) {
        if self.controlled_selected.is_none() {
            self.inner_selected = ids.clone();
        }
        if let Some(handler) = self.on_selection_change.clone() {
            window.defer(cx, move |window, cx| handler(&ids, window, cx));
        }
        cx.notify();
    }

    fn click_header(&mut self, key: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let next = match self.current_sort() {
            Some(sort) if sort.key == key => match sort.dir {
                SortDirection::Asc => Some(Sort::desc(key)),
                SortDirection::Desc => None,
            },
            _ => Some(Sort::asc(key)),
        };
        self.set_sort_from_ui(next, window, cx);
    }

    fn toggle_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let processed = self.processed();
        let all = !processed.is_empty()
            && processed
                .iter()
                .all(|&index| self.selected_set.contains(&self.rows[index].id()));
        let mut ids: Vec<RowId> = self.selected_ids().to_vec();
        if all {
            let drop: HashSet<RowId> = processed.iter().map(|&index| self.rows[index].id()).collect();
            ids.retain(|id| !drop.contains(id));
        } else {
            let mut have: HashSet<RowId> = ids.iter().cloned().collect();
            for &index in processed.iter() {
                let id = self.rows[index].id();
                if have.insert(id.clone()) {
                    ids.push(id);
                }
            }
        }
        self.last_clicked = None;
        self.select(ids, window, cx);
    }

    fn toggle_row(&mut self, id: RowId, index: usize, shift: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut ids: Vec<RowId> = self.selected_ids().to_vec();
        match self.last_clicked {
            Some(last) if shift => {
                let (a, b) = (last.min(index), last.max(index));
                let turn_on = !self.selected_set.contains(&id);
                let visible = self.visible.clone();
                let mut have: HashSet<RowId> = ids.iter().cloned().collect();
                for &row in visible.iter().take(b + 1).skip(a) {
                    let row_id = self.rows[row].id();
                    if turn_on {
                        if have.insert(row_id.clone()) {
                            ids.push(row_id);
                        }
                    } else {
                        have.remove(&row_id);
                        ids.retain(|other| *other != row_id);
                    }
                }
            }
            _ => {
                if let Some(at) = ids.iter().position(|other| *other == id) {
                    ids.remove(at);
                } else {
                    ids.push(id);
                }
            }
        }
        self.last_clicked = Some(index);
        self.select(ids, window, cx);
    }

    fn clear_search(&mut self, cx: &mut Context<Self>) {
        self.search.update(cx, |input, cx| input.clear(cx));
        self.query.clear();
        self.limit = self.page_size;
        cx.notify();
    }

    fn row_click(&self, row: &Rc<T>) -> Option<RowClick> {
        let handler = self.on_row_click.clone()?;
        let row = row.clone();
        Some(Rc::new(move |window: &mut Window, cx: &mut App| {
            let (handler, row) = (handler.clone(), row.clone());
            window.defer(cx, move |window, cx| handler(&row, window, cx));
        }))
    }

    /// A row or a card that `onRowClick` makes a tab stop (`tabIndex={0}`): a press focuses it, a click on it (and not
    /// on a checkbox in it) or Enter or Space going down on the row itself runs `click`, and it shows EasyUI's `focus`
    /// ring while focus-visible.
    fn clickable(
        &self,
        element: Stateful<Div>,
        key: &str,
        radius: Pixels,
        click: RowClick,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        let theme = cx.theme().clone();
        let focus = keyed_focus(window, cx, child_id(&self.id, format!("focus-{key}")), true);
        let focused = crate::focus::is_focus_visible(&focus, window, cx);
        let on_key = click.clone();
        let own = focus.clone();
        element
            .track_focus(&focus)
            .cursor_pointer()
            // EasyUI's `onKeyDown`, on the key going down; GPUI's click on the key coming up is left out below.
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                if own.is_focused(window) && matches!(key, "enter" | "space") && !event.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    on_key(window, cx);
                }
            })
            .on_click(move |event, window, cx| {
                if event.mouse_position().is_some() {
                    click(window, cx);
                }
            })
            .when(focused, |element| {
                element.children(data::focus_rings(radius, data::focus_ring_color(&theme), &theme))
            })
    }

    fn render_cell(
        &self,
        row: &T,
        column: &DataTableColumn<T>,
        colors: Colors,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        if let Some(cell) = &column.cell {
            return cell(row, window, cx);
        }
        match column.read(row).display() {
            None => div().text_color(colors.faint).child("—").into_any_element(),
            Some(text) if self.max_height.is_none() => div().whitespace_normal().child(text).into_any_element(),
            Some(text) => div().truncate().child(TruncatedText::new(text)).into_any_element(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn checkbox(
        &self,
        name: String,
        checked: bool,
        indeterminate: bool,
        colors: Colors,
        on_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        checkbox(
            child_id(&self.id, name),
            checked,
            indeterminate,
            colors,
            Rc::new(on_toggle),
            window,
            cx,
        )
    }

    fn row_checkbox(
        &self,
        id: &RowId,
        index: usize,
        colors: Colors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let selected = self.selected_set.contains(id);
        let row_id = id.clone();
        let toggle = cx.listener(move |this, event: &ClickEvent, window, cx| {
            this.toggle_row(row_id.clone(), index, event.modifiers().shift, window, cx)
        });
        self.checkbox(
            format!("check-{}", id.key()),
            selected,
            false,
            colors,
            toggle,
            window,
            cx,
        )
    }

    fn all_checkbox(&self, colors: Colors, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let processed = self
            .cache
            .as_ref()
            .map(|cache| cache.processed.clone())
            .unwrap_or_default();
        let all = !processed.is_empty()
            && processed
                .iter()
                .all(|&index| self.selected_set.contains(&self.rows[index].id()));
        let some = processed
            .iter()
            .any(|&index| self.selected_set.contains(&self.rows[index].id()));
        let toggle = cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_all(window, cx));
        self.checkbox("check-all".into(), all, !all && some, colors, toggle, window, cx)
    }

    /// The cells of a table row (or the header's), in their tracks.
    fn tracked(&self, column: &DataTableColumn<T>, primary: bool, element: Div) -> Div {
        match column.track(primary) {
            ColumnWidth::Px(width) => element.w(px(width)).flex_none(),
            ColumnWidth::Fr(share) => {
                // `minmax(0, <share>fr)` shares the room padding and all; a flex item's basis of 0 keeps its padding,
                // which would add 24px to every column before sharing. So the cell fills a track of its own.
                let mut track = div().flex().flex_basis(px(0.)).min_w_0();
                track.style().flex_grow = Some(share);
                track.style().flex_shrink = Some(1.);
                track.child(element.flex_1().min_w_0())
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn table_row(
        &self,
        index: usize,
        row: &Rc<T>,
        offset: f32,
        live: bool,
        colors: Colors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = row.id();
        let key = id.key();
        let selected = self.selected_set.contains(&id);
        let hovered = self.hovered_row.as_ref() == Some(&id);
        let last = index + 1 == self.visible.len();
        let target = if selected {
            colors.pick(hex(NEUTRAL_50), gpui::white().opacity(0.045))
        } else if hovered {
            colors.pick(hex(NEUTRAL_50).opacity(0.7), gpui::white().opacity(0.025))
        } else {
            gpui::transparent_white()
        };
        let bg = transition_color(
            window,
            cx,
            child_id(&self.id, format!("bg-{key}")),
            target,
            Tween::tailwind(0.15),
        );
        let (min_height, pad) = match self.density {
            Density::Comfortable => (60., 14.),
            Density::Compact => (44., 8.),
        };
        let primary = self.primary_index();
        // Rows that wrap are as tall as their cells: their tops follow the heights they were drawn at.
        let measure = (live && self.max_height.is_none()).then(|| {
            let entity = cx.entity().downgrade();
            let id = id.clone();
            layout::on_bounds(move |bounds, _, cx| {
                entity
                    .update(cx, |this, _| {
                        this.motion.heights.insert(id, f32::from(bounds.size.height));
                    })
                    .ok();
            })
        });
        let selector = format!("data-table-row-{key}");
        let mut element = div()
            .id(child_id(&self.id, format!("row-{key}")))
            .debug_selector(move || selector)
            .relative()
            .top(px(offset))
            .w_full()
            .flex()
            .items_center()
            .min_h(px(min_height))
            .border_b_1()
            .border_color(if last {
                gpui::transparent_black()
            } else {
                colors.hairline
            })
            .bg(bg)
            .children(measure)
            .when(last && !self.footer, |element| {
                element.rounded_b(cx.theme().rounded_2xl())
            });
        if self.selectable {
            let checkbox = if live {
                self.row_checkbox(&id, index, colors, window, cx)
            } else {
                self.checkbox(
                    format!("check-{key}"),
                    selected,
                    false,
                    colors,
                    |_, _, _| {},
                    window,
                    cx,
                )
            };
            element = element.child(div().w(px(44.)).flex_none().flex().justify_center().child(checkbox));
        }
        for (at, column) in self.columns.iter().enumerate() {
            let is_primary = at == primary;
            let cell = div()
                .flex()
                .items_center()
                .px_3()
                .py(px(pad))
                // `uniform_list` measures the first row at its narrowest; text that wrapped there would make every
                // row taller.
                .map(|cell| {
                    if self.max_height.is_some() {
                        cell.whitespace_nowrap()
                    } else {
                        cell.whitespace_normal()
                    }
                })
                .text_size(px(13.5))
                .map(|cell| align(cell, column.align))
                .text_color(if is_primary { colors.strong } else { colors.body })
                .when(is_primary, |cell| cell.font_weight(FontWeight::MEDIUM))
                .child(
                    div()
                        .min_w_0()
                        .max_w_full()
                        .child(self.render_cell(row, column, colors, window, cx)),
                );
            element = element.child(self.tracked(column, is_primary, cell));
        }
        if live {
            let hover_id = id.clone();
            element = element.on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    if this.hovered_row.as_ref() != Some(&hover_id) {
                        this.hovered_row = Some(hover_id.clone());
                        cx.notify();
                    }
                } else if this.hovered_row.as_ref() == Some(&hover_id) {
                    this.hovered_row = None;
                    cx.notify();
                }
            }));
            if let Some(click) = self.row_click(row) {
                element = self.clickable(element, &key, px(0.), click, window, cx);
            }
        }
        element
    }

    fn render_rows(&mut self, range: Range<usize>, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let now = Instant::now();
        let colors = self.colors(cx);
        let visible = self.visible.clone();
        range
            .filter_map(|index| {
                let row = self.rows.get(*visible.get(index)?)?.clone();
                let offset = self.motion.offset(&row.id(), now);
                Some(
                    div()
                        .w_full()
                        .child(self.table_row(index, &row, offset, true, colors, window, cx))
                        .into_any_element(),
                )
            })
            .collect()
    }

    /// What `uniform_list` does not draw: rows gliding into the view from places out of it, and rows fading out.
    fn render_floating(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        scroll: Point<Pixels>,
        row_height: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let now = Instant::now();
        let height = f32::from(row_height);
        if (height - self.motion.row_height).abs() > 0.01 && height > 0. {
            self.motion.row_height = height;
            for (index, placed) in self.motion.order.iter_mut().enumerate() {
                placed.top = index as f32 * height;
            }
            cx.notify();
        }
        let colors = self.colors(cx);
        let view_top = -f32::from(scroll.y);
        let view_bottom = view_top + f32::from(bounds.size.height);
        let mut layer = div().w(bounds.size.width).h(bounds.size.height);
        let floating: Vec<(usize, Rc<T>, f32)> = self
            .motion
            .order
            .iter()
            .enumerate()
            .filter(|(index, placed)| !range.contains(index) && self.motion.glides.contains_key(&placed.id))
            .map(|(index, placed)| {
                (
                    index,
                    placed.row.clone(),
                    placed.top + self.motion.offset(&placed.id, now),
                )
            })
            .filter(|(_, _, top)| top + height > view_top && *top < view_bottom)
            .collect();
        for (index, row, top) in floating {
            layer = layer.child(
                div()
                    .absolute()
                    .top(px(top))
                    .left_0()
                    .w_full()
                    .child(self.table_row(index, &row, 0., false, colors, window, cx)),
            );
        }
        let leaving: Vec<(Rc<T>, f32, f32)> = self
            .motion
            .leaving
            .iter()
            .map(|leaving| (leaving.row.clone(), leaving.top, fade(leaving, now)))
            .collect();
        for (row, top, opacity) in leaving {
            layer = layer.child(
                div()
                    .absolute()
                    .top(px(top))
                    .left_0()
                    .w_full()
                    .opacity(opacity)
                    .child(self.table_row(usize::MAX - 1, &row, 0., false, colors, window, cx)),
            );
        }
        layer.into_any_element()
    }

    fn header(&self, colors: Colors, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let primary = self.primary_index();
        let header_bg = data::over(colors.surface, colors.surface.opacity(0.9));
        let mut header = div()
            .w_full()
            .flex()
            .items_center()
            .border_b_1()
            .border_color(colors.hairline)
            .bg(header_bg)
            .rounded_t(theme.rounded_2xl())
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM);
        if self.selectable {
            header = header.child(
                div()
                    .w(px(44.))
                    .h_11()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(self.all_checkbox(colors, window, cx)),
            );
        }
        let sort = self.current_sort().cloned();
        for (at, column) in self.columns.iter().enumerate() {
            let state = sort.as_ref().filter(|sort| sort.key == column.key).map(|sort| sort.dir);
            let content: AnyElement = if column.sortable {
                let button_id = child_id(&self.id, format!("sort-{}", column.key));
                let (button, pointer) =
                    data::button(window, cx, button_id.clone(), true, theme.rounded_lg(), 1., |_| {
                        gpui::transparent_black()
                    });
                let color = if state.is_some() || pointer.hovered {
                    colors.strong
                } else {
                    colors.muted
                };
                let color = transition_color(window, cx, child_id(&button_id, "color"), color, Tween::tailwind(0.15));
                let key = column.key.clone();
                button
                    .mx(px(-8.))
                    .h_8()
                    .px_2()
                    .gap(px(6.))
                    .min_w_0()
                    .when(column.align == ColumnAlign::Right, |button| button.flex_row_reverse())
                    .text_color(color)
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(TruncatedText::new(column.header.clone())),
                    )
                    .child(sort_icon(window, cx, child_id(&button_id, "icon"), state, color))
                    .on_click(
                        cx.listener(move |this, _: &ClickEvent, window, cx| this.click_header(key.clone(), window, cx)),
                    )
                    .into_any_element()
            } else {
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(colors.muted)
                    .child(TruncatedText::new(column.header.clone()))
                    .into_any_element()
            };
            let cell = div()
                .h_11()
                .flex()
                .items_center()
                .px_3()
                .map(|cell| align(cell, column.align))
                .child(content);
            header = header.child(self.tracked(column, at == primary, cell));
        }
        header
    }

    fn cards_header(&self, colors: Colors, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let sort = self.current_sort().cloned();
        let options = std::iter::once((SharedString::default(), self.labels.default_order.clone())).chain(
            self.columns.iter().filter(|column| column.sortable).map(|column| {
                (
                    column.key.clone(),
                    SharedString::from((self.labels.sort_by)(&column.header)),
                )
            }),
        );
        let select = NativeSelect::new(
            child_id(&self.id, "sort-menu"),
            options,
            sort.as_ref().map(|sort| sort.key.clone()).unwrap_or_default(),
        )
        .on_change({
            let entity = cx.entity().downgrade();
            move |value: &SharedString, window, cx| {
                let value = value.clone();
                entity
                    .update(cx, |this, cx| {
                        let dir = this.current_sort().map_or(SortDirection::Desc, |sort| sort.dir);
                        let next = (!value.is_empty()).then_some(Sort { key: value, dir });
                        this.set_sort_from_ui(next, window, cx);
                    })
                    .ok();
            }
        })
        .focus_ring(data::focus_ring_color(&theme))
        .w_full()
        .h_10()
        .rounded(theme.rounded_xl())
        .bg(colors.field)
        .pl_3()
        .pr_8()
        .text_size(px(16.))
        .text_color(colors.strong)
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right_3()
                .flex()
                .items_center()
                .child(
                    PathIcon::new(24., 24.)
                        .size(px(14.))
                        .stroke("m6 9 6 6 6-6", 2., colors.muted),
                ),
        );
        let enabled = sort.is_some();
        let (direction, _) = data::button(
            window,
            cx,
            child_id(&self.id, "sort-direction"),
            enabled,
            theme.rounded_xl(),
            0.96,
            |_| colors.field,
        );
        let opacity = motion::animate(
            window,
            cx,
            child_id(&self.id, "sort-direction-opacity"),
            if enabled { 1. } else { 0.4 },
            Tween::tailwind(0.15),
        );
        let icon_color = colors.pick(hex(NEUTRAL_600), hex(NEUTRAL_300));
        let direction = direction
            .size_10()
            .opacity(opacity)
            .child(sort_icon(
                window,
                cx,
                child_id(&self.id, "sort-direction-icon"),
                sort.as_ref().map(|sort| sort.dir),
                icon_color,
            ))
            .when(enabled, |button| {
                button.on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    if let Some(sort) = this.current_sort().cloned() {
                        let dir = match sort.dir {
                            SortDirection::Asc => SortDirection::Desc,
                            SortDirection::Desc => SortDirection::Asc,
                        };
                        this.set_sort_from_ui(Some(Sort { key: sort.key, dir }), window, cx);
                    }
                }))
            });
        div()
            .flex()
            .items_center()
            .gap_3()
            .px_1()
            .pb_3()
            .when(self.selectable, |header| {
                header.child(self.all_checkbox(colors, window, cx))
            })
            .child(div().ml_1().flex().min_w_0().flex_1().items_center().child(select))
            .child(direction)
    }

    #[allow(clippy::too_many_arguments)]
    fn card(
        &self,
        index: usize,
        row: &Rc<T>,
        offset: f32,
        live: bool,
        colors: Colors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme().clone();
        let id = row.id();
        let key = id.key();
        let selected = self.selected_set.contains(&id);
        let primary = self.primary_index();
        let radius = theme.rounded_2xl();
        let (bg, ring) = if selected {
            (
                colors.pick(hex(NEUTRAL_50), gpui::white().opacity(0.04)),
                colors.pick(hex(NEUTRAL_900).opacity(0.25), gpui::white().opacity(0.25)),
            )
        } else {
            (
                colors.surface,
                colors.pick(gpui::black().opacity(0.07), gpui::white().opacity(0.07)),
            )
        };
        let checkbox = self.selectable.then(|| {
            let checkbox = if live {
                self.row_checkbox(&id, index, colors, window, cx)
            } else {
                self.checkbox(
                    format!("check-{key}"),
                    selected,
                    false,
                    colors,
                    |_, _, _| {},
                    window,
                    cx,
                )
            };
            div().pt(px(2.)).child(checkbox)
        });
        let rest: Vec<AnyElement> = self
            .columns
            .iter()
            .enumerate()
            .filter(|(at, column)| *at != primary && !column.hide_on_mobile)
            .map(|(_, column)| {
                div()
                    .min_w_0()
                    .when(column.full_width_on_mobile, |cell| cell.col_span(2))
                    .child(
                        div()
                            .mb_1()
                            .text_size(px(11.5))
                            .text_color(colors.muted)
                            .child(column.mobile_label.clone().unwrap_or_else(|| column.header.clone())),
                    )
                    .child(
                        div()
                            .text_size(px(13.5))
                            .text_color(colors.pick(hex(NEUTRAL_800), hex(NEUTRAL_200)))
                            .child(self.render_cell(row, column, colors, window, cx)),
                    )
                    .into_any_element()
            })
            .collect();
        let primary_cell = self.columns.get(primary).map(|column| {
            div()
                .min_w_0()
                .flex_1()
                .text_size(px(14.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.strong)
                .child(self.render_cell(row, column, colors, window, cx))
        });
        let measure = {
            let entity = cx.entity().downgrade();
            let id = id.clone();
            layout::on_bounds(move |bounds, _, cx| {
                entity
                    .update(cx, |this, _| {
                        this.motion.heights.insert(id, f32::from(bounds.size.height));
                    })
                    .ok();
            })
        };
        let mut card = div()
            .id(child_id(&self.id, format!("card-{key}")))
            .relative()
            .top(px(offset))
            .rounded(radius)
            .bg(bg)
            .p_4()
            .child(measure)
            .child(crate::focus::outline(radius, 1., 0., ring))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_3()
                    .children(checkbox)
                    .children(primary_cell),
            )
            .when(!rest.is_empty(), |card| {
                card.child(
                    div()
                        .mt(px(14.))
                        .grid()
                        .grid_cols(2)
                        .gap_x_4()
                        .gap_y(px(14.))
                        .children(rest),
                )
            });
        if live && let Some(click) = self.row_click(row) {
            card = self.clickable(card, &key, radius, click, window, cx);
        }
        card
    }

    fn toolbar_bar(
        &mut self,
        processed: usize,
        colors: Colors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let now = Instant::now();
        let want = self.selectable && !self.selected_ids().is_empty();
        if self.bar.leaving {
            if want == self.bar.selection {
                // The bar is wanted again before it is gone: it comes back in.
                self.bar.leaving = false;
                self.bar.started = now;
            } else if now.saturating_duration_since(self.bar.started).as_secs_f32() >= BAR_EXIT.duration {
                self.bar = Bar {
                    selection: want,
                    leaving: false,
                    started: now,
                    ids: Vec::new(),
                };
            }
        } else if want != self.bar.selection {
            self.bar.leaving = true;
            self.bar.started = now;
        }
        if self.bar.selection && !self.bar.leaving {
            self.bar.ids = self.selected_ids().to_vec();
        }
        let t = now.saturating_duration_since(self.bar.started).as_secs_f32();
        let (opacity, y) = if self.bar.leaving {
            let p = BAR_EXIT.easing.apply((t / BAR_EXIT.duration).min(1.));
            (1. - p, -6. * p)
        } else {
            let p = BAR_ENTER.easing.apply((t / BAR_ENTER.duration).min(1.));
            (p, 6. * (1. - p))
        };
        if opacity < 1. || self.bar.leaving {
            window.request_animation_frame();
        }
        let content = if self.bar.selection {
            self.selection_bar(colors, window, cx)
        } else {
            self.normal_bar(processed, colors, window, cx)
        };
        div()
            .relative()
            .top(px(y))
            .size_full()
            .opacity(opacity)
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .children(content)
            .into_any_element()
    }

    fn selection_bar(&self, colors: Colors, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        let ids = self.bar.ids.clone();
        let actions = self.bulk_actions.as_ref().map(|actions| actions(&ids, window, cx));
        let clear_id = child_id(&self.id, "clear");
        let hover = colors.pick(gpui::black().opacity(0.05), gpui::white().opacity(0.07));
        let (clear, pointer) = data::button(window, cx, clear_id.clone(), true, theme.rounded_xl(), 1., |pointer| {
            if pointer.hovered {
                hover
            } else {
                gpui::transparent_black()
            }
        });
        let ground = transition_color(
            window,
            cx,
            child_id(&clear_id, "ground"),
            if pointer.hovered { hover } else { hover.opacity(0.) },
            Tween::tailwind(0.15),
        );
        let text = transition_color(
            window,
            cx,
            child_id(&clear_id, "text"),
            if pointer.hovered { colors.strong } else { colors.muted },
            Tween::tailwind(0.15),
        );
        let clear = clear
            .h_9()
            .px_3()
            .text_size(px(12.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(text)
            .child(div().absolute().inset_0().rounded(theme.rounded_xl()).bg(ground))
            .child(div().relative().child(self.labels.clear_selection.clone()))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.select(Vec::new(), window, cx)));
        vec![
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.strong)
                .child((self.labels.selected)(ids.len()))
                .into_any_element(),
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .children(actions)
                .child(clear)
                .into_any_element(),
        ]
    }

    fn normal_bar(
        &mut self,
        processed: usize,
        colors: Colors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        let sm = window.viewport_size().width >= BREAKPOINT_SM;
        let rows = (self.labels.count)(processed);
        let left = if self.searchable {
            if self.placeholder_shown != self.search_placeholder {
                let placeholder = self.search_placeholder.clone();
                self.search
                    .update(cx, |input, cx| input.set_placeholder(placeholder, cx));
                self.placeholder_shown = self.search_placeholder.clone();
            }
            self.search
                .update(cx, |input, _| input.set_placeholder_color(colors.faint));
            let focused = self.search.read(cx).is_focused(window);
            let ring = motion::animate(
                window,
                cx,
                child_id(&self.id, "search-ring"),
                if focused { 1. } else { 0. },
                Tween::tailwind(0.15),
            );
            let ring_color = colors.pick(hex(NEUTRAL_400).opacity(0.5), gpui::white().opacity(0.25));
            let radius = theme.rounded_xl();
            let input = self.search.clone();
            div()
                .relative()
                .flex()
                .min_w_0()
                .max_w(px(320.))
                .flex_1()
                .items_center()
                .child(
                    div()
                        .id(child_id(&self.id, "search"))
                        .w_full()
                        .h(px(if sm { 36. } else { 40. }))
                        .rounded(radius)
                        .bg(colors.field)
                        .pl_9()
                        .pr_3()
                        .flex()
                        .items_center()
                        .text_size(px(if sm { 13.5 } else { 16. }))
                        .text_color(colors.strong)
                        .cursor_text()
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            input.update(cx, |input, cx| input.focus(window, cx))
                        })
                        .child(div().flex_1().min_w_0().child(self.search.clone())),
                )
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left_3()
                        .flex()
                        .items_center()
                        .child(
                            PathIcon::new(24., 24.)
                                .size(px(16.))
                                .stroke("M17.5 11a6.5 6.5 0 1 1-13 0a6.5 6.5 0 1 1 13 0", 1.8, colors.faint)
                                .stroke("m16 16 4 4", 1.8, colors.faint),
                        ),
                )
                .when(ring > 0., |field| {
                    field.child(crate::focus::outline(radius, 2., 0., ring_color.opacity(ring)))
                })
                .when(focused, |field| {
                    field.child(crate::focus::focus_visible(radius, theme.indicator_active))
                })
                .into_any_element()
        } else {
            div()
                .text_size(px(13.))
                .text_color(colors.muted)
                .child(rows.clone())
                .into_any_element()
        };
        let toolbar = self.toolbar.as_ref().map(|toolbar| toolbar(window, cx));
        vec![
            left,
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .when(self.searchable && sm, |right| {
                    right.child(
                        div()
                            .text_size(px(12.5))
                            .text_color(colors.muted)
                            .child(rows)
                            .tw_tabular_nums(),
                    )
                })
                .children(toolbar)
                .into_any_element(),
        ]
    }

    fn soft_button(
        &self,
        name: &'static str,
        label: String,
        hover: bool,
        colors: Colors,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        let theme = cx.theme().clone();
        let hovered_bg = colors.pick(gpui::black().opacity(0.08), gpui::white().opacity(0.11));
        let (button, _) = data::button(
            window,
            cx,
            child_id(&self.id, name),
            true,
            theme.rounded_xl(),
            0.97,
            |pointer| {
                if hover && pointer.hovered {
                    hovered_bg
                } else {
                    colors.soft
                }
            },
        );
        button
            .h_9()
            .px(px(14.))
            .text_size(px(12.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(colors.pick(hex(NEUTRAL_700), hex(NEUTRAL_200)))
            .child(div().relative().child(label))
    }

    fn empty(&self, colors: Colors, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let content: Vec<AnyElement> = match &self.empty_state {
            Some(empty) => vec![empty(window, cx)],
            None => {
                let mut parts = vec![
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.strong)
                        .child(self.labels.no_results.clone())
                        .into_any_element(),
                    div()
                        .text_size(px(13.))
                        .text_color(colors.muted)
                        .child(if self.query.is_empty() {
                            self.labels.empty.to_string()
                        } else {
                            (self.labels.no_matches)(&self.query)
                        })
                        .into_any_element(),
                ];
                if !self.query.is_empty() {
                    parts.push(
                        self.soft_button(
                            "clear-search",
                            self.labels.clear_search.to_string(),
                            false,
                            colors,
                            window,
                            cx,
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.clear_search(cx)))
                        .into_any_element(),
                    );
                }
                parts
            }
        };
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .px_6()
            .py(px(56.))
            .text_center()
            .children(content)
    }

    fn footer(
        &self,
        processed: usize,
        cards: bool,
        colors: Colors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let more = self.page_size.min(processed - self.limit);
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .px_4()
            .py_3()
            .text_size(px(12.5))
            .when(!cards, |footer| footer.border_t_1().border_color(colors.hairline))
            .when(cards, |footer| footer.pt_4())
            .child(
                div()
                    .text_color(colors.muted)
                    .child((self.labels.showing)(self.visible.len(), processed))
                    .tw_tabular_nums(),
            )
            .child(
                self.soft_button("show-more", (self.labels.show_more)(more), true, colors, window, cx)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.limit = this.limit.saturating_add(this.page_size);
                        cx.notify();
                    })),
            )
    }
}

impl<T: DataTableRow> Render for DataTable<T> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let theme = cx.theme().clone();
        let colors = self.colors(cx);
        let wrap = self.max_height.is_none();
        let cards = self.width < self.card_breakpoint;
        let processed = self.processed();
        let visible: Vec<usize> = processed.iter().copied().take(self.limit).collect();
        self.visible = Rc::new(visible);
        self.selected_set = self.selected_ids().iter().cloned().collect();
        self.footer = processed.len() > self.limit;

        // Where the layout puts each row this frame, for the rows to glide from where they were drawn.
        let mut top = 0.;
        let known: Vec<f32> = self.motion.heights.values().copied().collect();
        let fallback = if known.is_empty() {
            if cards { 150. } else { self.motion.row_height }
        } else {
            known.iter().sum::<f32>() / known.len() as f32
        };
        let placed: Vec<Placed<T>> = self
            .visible
            .iter()
            .enumerate()
            .map(|(index, &row)| {
                let row = self.rows[row].clone();
                let id = row.id();
                let at = if cards || wrap {
                    let at = top;
                    let gap = if cards { 10. } else { 0. };
                    top += self.motion.heights.get(&id).copied().unwrap_or(fallback) + gap;
                    at
                } else {
                    index as f32 * self.motion.row_height
                };
                Placed { id, row, top: at }
            })
            .collect();
        self.motion.reorder(placed, cards, now);
        if self.motion.moving() {
            window.request_animation_frame();
        }

        let bar = self.has_toolbar().then(|| {
            let content = self.toolbar_bar(processed.len(), colors, window, cx);
            div().relative().mb_3().h_11().child(content)
        });
        let footer = self
            .footer
            .then(|| self.footer(processed.len(), cards, colors, window, cx));
        let empty = processed.is_empty().then(|| self.empty(colors, window, cx));

        let body = if cards {
            let mut group = div().relative().flex().flex_col().gap_2p5();
            let visible = self.visible.clone();
            for (index, &row) in visible.iter().enumerate() {
                let row = self.rows[row].clone();
                let offset = self.motion.offset(&row.id(), now);
                group = group.child(self.card(index, &row, offset, true, colors, window, cx));
            }
            let leaving: Vec<(Rc<T>, f32, f32)> = self
                .motion
                .leaving
                .iter()
                .map(|leaving| (leaving.row.clone(), leaving.top, fade(leaving, now)))
                .collect();
            for (row, top, opacity) in leaving {
                group = group.child(
                    div()
                        .absolute()
                        .top(px(top))
                        .left_0()
                        .w_full()
                        .opacity(opacity)
                        .child(self.card(usize::MAX - 1, &row, 0., false, colors, window, cx)),
                );
            }
            div()
                .child(self.cards_header(colors, window, cx))
                .child(group.children(empty))
                .children(footer)
        } else {
            let scrolled = self.scroll.0.borrow().base_handle.offset().y < px(-2.);
            let list = match self.max_height {
                Some(max_height) => uniform_list(
                    child_id(&self.id, "rows"),
                    self.visible.len(),
                    cx.processor(|this, range: Range<usize>, window, cx| this.render_rows(range, window, cx)),
                )
                .track_scroll(&self.scroll)
                .with_sizing_behavior(ListSizingBehavior::Infer)
                .w_full()
                .max_h(px((max_height - HEADER_HEIGHT).max(0.)))
                .with_decoration(Floating {
                    table: cx.entity().downgrade(),
                })
                .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
                .into_any_element(),
                // Every row of the page, as tall as its cells.
                None => {
                    let mut group = div().relative().flex().flex_col();
                    let visible = self.visible.clone();
                    for (index, &row) in visible.iter().enumerate() {
                        let row = self.rows[row].clone();
                        let offset = self.motion.offset(&row.id(), now);
                        group = group.child(self.table_row(index, &row, offset, true, colors, window, cx));
                    }
                    group.into_any_element()
                }
            };
            // The rows that left fade where they were: over the empty state when no row is left, and among the rows
            // when they are not in a `uniform_list`, which draws them itself.
            let scroll_top = -f32::from(self.scroll.0.borrow().base_handle.offset().y);
            let fading: Vec<AnyElement> = if self.visible.is_empty() || wrap {
                let leaving: Vec<(Rc<T>, f32, f32)> = self
                    .motion
                    .leaving
                    .iter()
                    .map(|leaving| (leaving.row.clone(), leaving.top, fade(leaving, now)))
                    .collect();
                leaving
                    .into_iter()
                    .map(|(row, top, opacity)| {
                        div()
                            .absolute()
                            .top(px(top - scroll_top))
                            .left_0()
                            .w_full()
                            .opacity(opacity)
                            .child(self.table_row(usize::MAX - 1, &row, 0., false, colors, window, cx))
                            .into_any_element()
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let header = self.header(colors, window, cx);
            // The scrolling box that holds the header and the rows is a tab stop (`tabIndex={0}`), and the keys scroll
            // it while it or a button in it has the focus.
            let scroller = keyed_focus(window, cx, child_id(&self.id, "scroller"), true);
            let outline = crate::focus::is_focus_visible(&scroller, window, cx) && self.footer;
            let scroll = self.scroll.0.borrow().base_handle.clone();
            // Chrome gives the overflowing box easyui.site's 6px scrollbar, past the header and the rows.
            let bar = Scrollbar::shown(&scroll, true)
                .then(|| Scrollbar::new(child_id(&self.id, "scrollbar"), &scroll, true).corner(theme.rounded_2xl()));
            let inset = if bar.is_some() { scrollbar::WIDTH } else { 0. };
            let scroll_seen = scroll.clone();
            let own = scroller.clone();
            let shadow = scrolled.then(|| {
                div()
                    .absolute()
                    .top(px(HEADER_HEIGHT))
                    .left_0()
                    .right(px(inset))
                    .h(px(24.))
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .top(px(-HEADER_HEIGHT))
                            .left_0()
                            .right_0()
                            .h(px(HEADER_HEIGHT))
                            .shadow(vec![crate::theme::shadow(
                                0.,
                                8.,
                                16.,
                                -12.,
                                gpui::black().opacity(0.25),
                            )]),
                    )
            });
            div()
                .relative()
                .rounded(theme.rounded_2xl())
                .bg(colors.surface)
                .shadow(vec![
                    crate::theme::shadow(0., 1., 2., 0., gpui::black().opacity(0.04)),
                    crate::theme::shadow(0., 24., 48., -32., gpui::black().opacity(0.2)),
                ])
                .child(
                    div()
                        .relative()
                        .track_focus(&scroller)
                        .on_key_down(cx.listener(move |_, event: &KeyDownEvent, window, cx| {
                            if crate::focus::scroll_by_key(&scroll, event, own.is_focused(window), true) {
                                cx.stop_propagation();
                                cx.notify();
                            }
                        }))
                        .pr(px(inset))
                        .child(header)
                        .child(
                            div()
                                .relative()
                                .overflow_hidden()
                                .child(list)
                                .children(fading)
                                .children(empty),
                        )
                        .children(shadow)
                        .children(bar)
                        .child(scrollbar::watch_overflow(
                            child_id(&self.id, "scrollbar"),
                            &scroll_seen,
                            true,
                            inset > 0.,
                            window,
                            cx,
                        ))
                        // The page's `:focus-visible` outline: the table's `overflow-hidden` cuts all of it but the
                        // bottom edge, which lies over the footer.
                        .when(outline, |scroller| {
                            scroller.child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .bottom(px(-4.))
                                    .h(px(2.))
                                    .bg(theme.indicator_active),
                            )
                        }),
                )
                .children(footer)
        };

        let measure = {
            let entity = cx.entity().downgrade();
            layout::on_bounds(move |bounds, _, cx| {
                let width = f32::from(bounds.size.width).round();
                entity
                    .update(cx, |this, cx| {
                        let width = if width > 0. { width } else { 960. };
                        if (this.width - width).abs() > 0.5 {
                            this.width = width;
                            cx.notify();
                        }
                    })
                    .ok();
            })
        };
        div()
            .relative()
            .w_full()
            .line_height(relative(1.5))
            .text_color(colors.body)
            .child(measure)
            .children(bar)
            .child(body)
    }
}

/// Draws a table's rows that `uniform_list` leaves out (see [`DataTable::render_floating`]).
struct Floating<T: DataTableRow> {
    table: WeakEntity<DataTable<T>>,
}

impl<T: DataTableRow> UniformListDecoration for Floating<T> {
    fn compute(
        &self,
        visible_range: Range<usize>,
        bounds: Bounds<Pixels>,
        scroll_offset: Point<Pixels>,
        item_height: Pixels,
        _item_count: usize,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        self.table
            .update(cx, |table, cx| {
                table.render_floating(visible_range, bounds, scroll_offset, item_height, window, cx)
            })
            .unwrap_or_else(|_| div().into_any_element())
    }
}

fn align(element: Div, align: ColumnAlign) -> Div {
    match align {
        ColumnAlign::Left => element.justify_start().text_left(),
        ColumnAlign::Right => element.justify_end().text_right(),
        ColumnAlign::Center => element.justify_center().text_center(),
    }
}

/// The table's checkbox: 18px, a check (or a dash) drawn in as it turns on, and a click target 12px wider all round.
fn checkbox(
    id: ElementId,
    checked: bool,
    indeterminate: bool,
    colors: Colors,
    on_toggle: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let theme = cx.theme().clone();
    let on = checked || indeterminate;
    let fill = colors.pick(hex(NEUTRAL_900), gpui::white());
    let edge = colors.pick(gpui::black().opacity(0.2), gpui::white().opacity(0.25));
    let bg = transition_color(
        window,
        cx,
        child_id(&id, "bg"),
        if on { fill } else { fill.opacity(0.) },
        Tween::tailwind(0.15),
    );
    let ring = transition_color(
        window,
        cx,
        child_id(&id, "ring"),
        if on { edge.opacity(0.) } else { edge },
        Tween::tailwind(0.15),
    );
    let drawn = motion::animate(
        window,
        cx,
        child_id(&id, "check"),
        if on { 1. } else { 0. },
        Tween::new(0.18, EASE_OUT),
    );
    let mark = colors.pick(gpui::white(), hex(NEUTRAL_900));
    let focus = keyed_focus(window, cx, child_id(&id, "focus"), true);
    let focused = crate::focus::is_focus_visible(&focus, window, cx);
    let radius = px(6.);
    let keyboard = on_toggle.clone();
    let press = focus.clone();
    let element = div()
        .id(id.clone())
        .relative()
        .size(px(18.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius)
        .bg(bg)
        .child(div().absolute().inset_0().rounded(radius).border_1().border_color(ring))
        .child(PathIcon::new(16., 16.).size(px(12.)).stroke_part(
            if indeterminate { "M4 8h8" } else { "M3.5 8.5l3 3 6-6.5" },
            2.2,
            mark.opacity(drawn),
            drawn,
        ))
        .child(
            div()
                .id(child_id(&id, "target"))
                .absolute()
                .top(px(-12.))
                .left(px(-12.))
                .right(px(-12.))
                .bottom(px(-12.))
                .cursor_pointer()
                // `before:-inset-3` is part of the button: a press on it focuses the button.
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    window.focus(&press, cx);
                    window.prevent_default();
                })
                .on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    on_toggle(event, window, cx);
                }),
        )
        .when(focused, |element| {
            element.children(data::focus_rings(radius, data::focus_ring_color(&theme), &theme))
        });
    data::tab_button(element, &focus).on_click(move |event, window, cx| {
        if event.mouse_position().is_none() {
            cx.stop_propagation();
            keyboard(event, window, cx);
        }
    })
}

/// The two chevrons of a sortable header: the one of the sort's way lit, the other dim.
fn sort_icon(window: &mut Window, cx: &mut App, id: ElementId, state: Option<SortDirection>, color: Hsla) -> PathIcon {
    let (up, down) = match state {
        Some(SortDirection::Asc) => (1., 0.2),
        Some(SortDirection::Desc) => (0.2, 1.),
        None => (0.4, 0.4),
    };
    let up = motion::animate(window, cx, child_id(&id, "up"), up, Tween::tailwind(0.15));
    let down = motion::animate(window, cx, child_id(&id, "down"), down, Tween::tailwind(0.15));
    PathIcon::new(12., 14.)
        .size(px(12.))
        .stroke("M3 5.2 6 2.2l3 3", 1.6, color.opacity(up))
        .stroke("M3 8.8l3 3 3-3", 1.6, color.opacity(down))
}

// ---------------------------------------------------------------------------------------------------------------
// Sorting

/// `sortRows`: the order (positions in `values`) that sorts them `dir`, empty values last, ties in their own order.
fn sort_order(values: &[CellValue], dir: SortDirection) -> Vec<usize> {
    let mut order: Vec<usize> = (0..values.len()).collect();
    order.sort_by(|&a, &b| {
        let (p, q) = (&values[a], &values[b]);
        match (p == &CellValue::Null, q == &CellValue::Null) {
            (true, true) => a.cmp(&b),
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => {
                let order = compare_values(p, q);
                let order = if dir == SortDirection::Desc {
                    order.reverse()
                } else {
                    order
                };
                order.then(a.cmp(&b))
            }
        }
    });
    order
}

/// `compareValues`: numbers (dates by time, booleans as 0 and 1) by value, anything else as text.
fn compare_values(a: &CellValue, b: &CellValue) -> Ordering {
    match (a.as_number(), b.as_number()) {
        (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
        _ => natural_cmp(&a.sort_text(), &b.sort_text()),
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum CollationKey {
    Space,
    Punctuation(char),
    Symbol(char),
    Digits(usize, String),
    Letter(char),
}

fn collation_keys(text: &str) -> Vec<CollationKey> {
    let mut keys = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() {
            let mut digits = String::from(c);
            while let Some(&d) = chars.peek()
                && d.is_ascii_digit()
            {
                digits.push(d);
                chars.next();
            }
            let trimmed = digits.trim_start_matches('0');
            let trimmed = if trimmed.is_empty() { "0" } else { trimmed };
            keys.push(CollationKey::Digits(trimmed.len(), trimmed.to_string()));
        } else if c.is_whitespace() {
            keys.push(CollationKey::Space);
        } else if c.is_alphanumeric() {
            keys.push(CollationKey::Letter(base_letter(c)));
        } else if c.is_ascii_punctuation() && !"$+<=>^`|~".contains(c) {
            keys.push(CollationKey::Punctuation(c));
        } else {
            keys.push(CollationKey::Symbol(c));
        }
    }
    keys
}

/// A letter without its case and its accent (Latin-1's accented letters).
fn base_letter(c: char) -> char {
    const LATIN1: &str = "aaaaaaaceeeeiiiidnooooo\u{d7}ouuuuyts";
    let lower = c.to_lowercase().next().unwrap_or(c);
    match lower as u32 {
        0xe0..=0xff => {
            let base = LATIN1.chars().nth((lower as u32 - 0xe0) as usize).unwrap_or(lower);
            if lower == '\u{f7}' { lower } else { base }
        }
        _ => lower,
    }
}

/// `a.localeCompare(b, undefined, { numeric: true, sensitivity: "base" })`: digits as numbers, case and accents
/// ignored, spaces before punctuation before symbols before digits before letters.
fn natural_cmp(a: &str, b: &str) -> Ordering {
    collation_keys(a).cmp(&collation_keys(b))
}

/// JavaScript's `String(n)` for the numbers a table meets.
fn js_number(n: f64) -> String {
    if n.is_nan() {
        "NaN".into()
    } else if n.is_infinite() {
        if n > 0. { "Infinity".into() } else { "-Infinity".into() }
    } else if n == n.trunc() && n.abs() < 1e21 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// The civil date (year, month, day) of a day count from 1970-01-01.
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// `Date.prototype.toISOString()`.
fn iso_date(ms: i64) -> String {
    let (year, month, day) = civil(ms.div_euclid(86_400_000));
    let of_day = ms.rem_euclid(86_400_000);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        of_day / 3_600_000,
        of_day / 60_000 % 60,
        of_day / 1000 % 60,
        of_day % 1000
    )
}

// ---------------------------------------------------------------------------------------------------------------
// Sparkline and DeltaPill

/// Which color a [`Sparkline`] takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum SparklineTrend {
    /// Green if it ended at least where it started, red if lower (the default).
    #[default]
    Auto,
    /// Green.
    Up,
    /// Red.
    Down,
    /// Gray.
    Neutral,
}

/// A small line chart for a cell (EasyUI's `Sparkline`): a smooth line over a fading area, drawn in from the left,
/// with a dot at its end.
#[derive(IntoElement)]
pub struct Sparkline {
    id: ElementId,
    data: Vec<f32>,
    width: f32,
    height: f32,
    fill: bool,
    trend: SparklineTrend,
    color: Option<Hsla>,
    animated: bool,
}

impl Sparkline {
    /// A sparkline `id` of `data`.
    pub fn new(id: impl Into<ElementId>, data: impl IntoIterator<Item = f32>) -> Self {
        Self {
            id: id.into(),
            data: data.into_iter().collect(),
            width: 96.,
            height: 28.,
            fill: false,
            trend: SparklineTrend::Auto,
            color: None,
            animated: true,
        }
    }

    /// Its width in px (96 by default).
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Its height in px (28 by default).
    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// Stretches it to the width of its container, without the dot.
    pub fn fill(mut self, fill: bool) -> Self {
        self.fill = fill;
        self
    }

    /// Which color it takes.
    pub fn trend(mut self, trend: SparklineTrend) -> Self {
        self.trend = trend;
        self
    }

    /// Its color, in place of the trend's.
    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = Some(color.into());
        self
    }

    /// Whether the line draws itself in (on by default).
    pub fn animated(mut self, animated: bool) -> Self {
        self.animated = animated;
        self
    }
}

impl RenderOnce for Sparkline {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let n = self.data.len();
        if n < 2 {
            return div().text_color(hex(NEUTRAL_500)).child("—").into_any_element();
        }
        let width = if self.fill { 200. } else { self.width };
        let height = self.height;
        let points = sparkline_points(&self.data, width, height);
        let line = monotone(&points);
        let up = self.data[n - 1] >= self.data[0];
        let trend = match self.trend {
            SparklineTrend::Auto if up => SparklineTrend::Up,
            SparklineTrend::Auto => SparklineTrend::Down,
            trend => trend,
        };
        let color = self.color.unwrap_or_else(|| {
            hex(match trend {
                SparklineTrend::Up => 0x10b981,
                SparklineTrend::Down => 0xf43f5e,
                _ => 0xa3a3a3,
            })
        });
        let drawn = if self.animated {
            motion::animate_from(
                window,
                cx,
                child_id(&self.id, "line"),
                0.,
                1.,
                Tween::new(0.9, EASE_OUT),
            )
        } else {
            1.
        };
        let fill = self.fill;
        let end = points[n - 1];
        let element = canvas(
            |_, _, _| {},
            move |bounds: Bounds<Pixels>, _, window, _| {
                let (ox, oy) = vector::origin_of(bounds);
                let sx = if fill { f32::from(bounds.size.width) / width } else { 1. };
                let map = |(x, y): P| (ox + x * sx, oy + y);
                let mut area: Vec<P> = line.iter().map(|&p| map(p)).collect();
                let top = area.iter().map(|p| p.1).fold(f32::MAX, f32::min);
                area.push(map((end.0, height)));
                area.push(map((points[0].0, height)));
                let stops = [(0., color.opacity(0.22)), (1., color.opacity(0.))];
                vector::fill_contours(
                    window,
                    &[area],
                    Paint::Linear {
                        from: (ox, top),
                        to: (ox, oy + height),
                        stops: &stops,
                    },
                    1.,
                );
                let stroke: Vec<P> = crate::svg_path::partial(&line, drawn).into_iter().map(map).collect();
                data::paint_round_stroke(window, &stroke, false, 1.6, color);
                if !fill {
                    canvas_2d::circle(window, canvas_2d::to_point(map(end)), 2.2, color);
                }
            },
        )
        .flex_none()
        .h(px(height));
        if self.fill {
            element.w_full().into_any_element()
        } else {
            element.w(px(self.width)).into_any_element()
        }
    }
}

/// The data's points in a box `width` by `height`, 3px in from its edges.
fn sparkline_points(data: &[f32], width: f32, height: f32) -> Vec<P> {
    let n = data.len();
    let pad = 3.;
    let min = data.iter().copied().fold(f32::MAX, f32::min);
    let max = data.iter().copied().fold(f32::MIN, f32::max);
    let span = if max - min == 0. { 1. } else { max - min };
    data.iter()
        .enumerate()
        .map(|(i, v)| {
            (
                pad + i as f32 / (n - 1) as f32 * (width - pad * 2.),
                pad + (1. - (v - min) / span) * (height - pad * 2.),
            )
        })
        .collect()
}

/// `monotonePath`: a smooth line through `points` that does not overshoot them (monotone cubic interpolation),
/// flattened.
fn monotone(points: &[P]) -> Vec<P> {
    let n = points.len();
    if n < 2 {
        return points.to_vec();
    }
    let mut dx = vec![0.; n - 1];
    let mut m = vec![0.; n - 1];
    for i in 0..n - 1 {
        dx[i] = points[i + 1].0 - points[i].0;
        m[i] = (points[i + 1].1 - points[i].1) / if dx[i] == 0. { 1e-9 } else { dx[i] };
    }
    let mut t = vec![0.; n];
    t[0] = m[0];
    t[n - 1] = m[n - 2];
    for i in 1..n - 1 {
        t[i] = if m[i - 1] * m[i] <= 0. {
            0.
        } else {
            (m[i - 1] + m[i]) / 2.
        };
    }
    for i in 0..n - 1 {
        if m[i] == 0. {
            t[i] = 0.;
            t[i + 1] = 0.;
        } else {
            let (a, b) = (t[i] / m[i], t[i + 1] / m[i]);
            let s = a * a + b * b;
            if s > 9. {
                let k = 3. / s.sqrt();
                t[i] = k * a * m[i];
                t[i + 1] = k * b * m[i];
            }
        }
    }
    let mut line = vec![points[0]];
    for i in 0..n - 1 {
        let h = dx[i] / 3.;
        let (p, q) = (points[i], points[i + 1]);
        line.extend(crate::svg_path::cubic(
            p,
            (p.0 + h, p.1 + t[i] * h),
            (q.0 - h, q.1 - t[i + 1] * h),
            q,
            16,
        ));
    }
    line
}

/// Which way of a [`DeltaPill`]'s change is good news.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum GoodWhen {
    /// A rise (the default).
    #[default]
    Up,
    /// A fall: for churn, latency, cost.
    Down,
    /// Neither direction is good or bad. Keep the arrow and use the neutral colors.
    Neither,
}

impl GoodWhen {
    fn good(self, change: f32) -> Option<bool> {
        match self {
            Self::Neither => None,
            Self::Up => (change != 0.).then_some(change > 0.),
            Self::Down => (change != 0.).then_some(change < 0.),
        }
    }
}

/// A percent change in a pill (EasyUI's `DeltaPill`): green when good news, red when bad, gray at zero.
#[derive(IntoElement)]
pub struct DeltaPill {
    value: f32,
    good_when: GoodWhen,
}

impl DeltaPill {
    /// A pill of `value` percent (12.4, −3.1).
    pub fn new(value: f32) -> Self {
        Self {
            value,
            good_when: GoodWhen::Up,
        }
    }

    /// Which way is good news.
    pub fn good_when(mut self, good_when: GoodWhen) -> Self {
        self.good_when = good_when;
        self
    }
}

impl RenderOnce for DeltaPill {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let dark = cx.theme().is_dark();
        let r = (self.value * 10. + 0.5).floor() / 10.;
        let good = self.good_when.good(r);
        let (bg, text) = match good {
            None => (
                if dark {
                    gpui::white().opacity(0.06)
                } else {
                    gpui::black().opacity(0.05)
                },
                hex(NEUTRAL_500),
            ),
            Some(true) => (
                hex(EMERALD_500).opacity(0.1),
                hex(if dark { EMERALD_400 } else { EMERALD_600 }),
            ),
            Some(false) => (hex(ROSE_500).opacity(0.1), hex(if dark { ROSE_400 } else { ROSE_600 })),
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .rounded_full()
            .px_2()
            .py(px(2.))
            .bg(bg)
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(text)
            .when(r != 0., |pill| {
                pill.child(
                    PathIcon::new(10., 10.)
                        .size(px(8.))
                        .fill("M5 1.5 9 7.5H1Z", text)
                        .flip(r < 0.),
                )
            })
            .child(format!("{:.1}%", r.abs()))
            .tw_tabular_nums()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_sorts_naturally_without_case() {
        assert_eq!(natural_cmp("item 2", "item 10"), Ordering::Less);
        assert_eq!(natural_cmp("Apple", "apple"), Ordering::Equal);
        assert_eq!(natural_cmp("éclair", "Eclair"), Ordering::Equal);
        assert_eq!(natural_cmp("a b", "ab"), Ordering::Less);
        assert_eq!(natural_cmp("9 lives", "Alpha"), Ordering::Less);
        assert_eq!(natural_cmp("007", "7"), Ordering::Equal);
    }

    #[test]
    fn sorting_keeps_empty_values_last_and_ties_in_order() {
        let values = [
            CellValue::Number(3.),
            CellValue::Null,
            CellValue::Number(1.),
            CellValue::Number(3.),
            CellValue::Text("2".into()),
        ];
        assert_eq!(sort_order(&values, SortDirection::Asc), vec![2, 4, 0, 3, 1]);
        assert_eq!(sort_order(&values, SortDirection::Desc), vec![0, 3, 4, 2, 1]);
    }

    #[test]
    fn dates_read_as_javascript_writes_them() {
        // 2026-12-13T09:05:07.042Z
        let ms = 1_797_152_707_042;
        assert_eq!(iso_date(ms), "2026-12-13T09:05:07.042Z");
        assert_eq!(CellValue::Date(ms).display().as_deref(), Some("12/13/2026"));
        assert_eq!(iso_date(-1), "1969-12-31T23:59:59.999Z");
        assert_eq!(js_number(12.0), "12");
        assert_eq!(js_number(-0.5), "-0.5");
    }

    #[test]
    fn the_monotone_line_passes_through_every_point() {
        let points = [(0., 10.), (10., 0.), (20., 5.), (30., 5.)];
        let line = monotone(&points);
        for point in points {
            assert!(
                line.iter()
                    .any(|p| (p.0 - point.0).abs() < 1e-4 && (p.1 - point.1).abs() < 1e-4)
            );
        }
        // Flat between equal points: no overshoot.
        assert!(line.iter().filter(|p| p.0 > 20.).all(|p| (p.1 - 5.).abs() < 1e-4));
    }

    struct Note(i64, String);

    impl DataTableRow for Note {
        fn id(&self) -> RowId {
            self.0.into()
        }

        fn value(&self, _: &str) -> CellValue {
            CellValue::Text(self.1.clone().into())
        }
    }

    #[gpui::test]
    fn wrapped_rows_are_as_tall_as_their_text_and_follow_each_other(cx: &mut gpui::TestAppContext) {
        let notes = vec![
            Note(1, "short".into()),
            Note(2, "a long note that wraps ".repeat(12)),
            Note(3, "short".into()),
        ];
        let (_, mut cx) = cx.add_window_view(move |window, cx| {
            DataTable::new("notes", notes, [DataTableColumn::new("text", "Text")], window, cx)
                .selectable(false)
                .searchable(false)
                .show_count(false)
                .density(Density::Compact)
                .wrap_rows()
        });
        let cx = &mut cx;
        for _ in 0..3 {
            cx.update(|window, _| window.refresh());
            cx.run_until_parked_with_frame();
        }
        let [short, long, after] = ["data-table-row-n1", "data-table-row-n2", "data-table-row-n3"]
            .map(|row| cx.debug_bounds(row).expect("drawn"));
        assert_eq!(short.size.height, px(44.), "`min-h-[44px]`");
        assert!(long.size.height > px(44.), "{:?}", long.size);
        assert_eq!(long.top(), short.bottom());
        assert_eq!(after.top(), long.bottom());
    }

    #[test]
    fn rows_glide_from_where_they_were_drawn() {
        let now = Instant::now();
        let mut motion: RowMotion<()> = RowMotion::new(60.);
        let place = |ids: &[i64]| -> Vec<Placed<()>> {
            ids.iter()
                .enumerate()
                .map(|(i, &id)| Placed {
                    id: id.into(),
                    row: Rc::new(()),
                    top: i as f32 * 60.,
                })
                .collect()
        };
        motion.reorder(place(&[1, 2, 3]), false, now);
        assert!(!motion.moving());
        motion.reorder(place(&[3, 2]), false, now);
        // 3 was at 120 and is placed at 0; 2 stays; 1 fades where it was.
        assert_eq!(motion.offset(&3.into(), now), 120.);
        assert_eq!(motion.offset(&2.into(), now), 0.);
        assert_eq!(motion.leaving.len(), 1);
        assert_eq!(motion.leaving[0].top, 0.);
    }
}
