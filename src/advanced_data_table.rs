//! EasyUI's Advanced Data Table (`AdvancedDataTable.tsx`): a table with a toolbar (a title, the count of selected
//! rows, a search field, a switch between table and cards, and a menu of the columns to show), a bar of bulk actions
//! while rows are selected, a row of filter chips, sortable headers, rows that open a drawer of details, and pages.
//!
//! A table is an [`Entity`] (it owns its search field): make it with `cx.new(|cx| AdvancedDataTable::new(…, window,
//! cx))`. Its rows are any type that implements [`AdvancedDataTableRow`]; its columns are [`ColumnDef`]s.
//!
//! ```no_run
//! use egpui::advanced_data_table::{AdvancedDataTable, AdvancedDataTableRow, ColumnDef};
//! use egpui::data_table::CellValue;
//! use gpui::{App, AppContext, SharedString, Window};
//!
//! struct Record {
//!     id: &'static str,
//!     name: &'static str,
//! }
//!
//! impl AdvancedDataTableRow for Record {
//!     fn id(&self) -> Option<SharedString> {
//!         Some(self.id.into())
//!     }
//!     fn value(&self, key: &str) -> CellValue {
//!         match key {
//!             "name" => self.name.into(),
//!             _ => CellValue::Null,
//!         }
//!     }
//!     fn values(&self) -> Vec<CellValue> {
//!         vec![self.id.into(), self.name.into()]
//!     }
//! }
//!
//! fn table(records: Vec<Record>, window: &mut Window, cx: &mut App) {
//!     let columns = vec![ColumnDef::new("name", "Name").accessor_key("name").sortable(true)];
//!     let _table = cx.new(|cx| AdvancedDataTable::new("records", records, columns, window, cx).title("Records"));
//! }
//! ```
//!
//! # EasyUI との違い
//!
//! - It is EasyUI's `AdvancedDataTable`: the toolbar, the filters, the content and the pagination in that order. The
//!   parts (`DataTableToolbar`, `DataTableFilters`, `DataTableContent`, `DataTablePagination`) cannot be put together
//!   in another order, and `useDataTable` is left out. Their props are the table's: [`AdvancedDataTable::empty_title`],
//!   [`AdvancedDataTable::empty_description`], [`AdvancedDataTable::page_size_options`].
//! - The rows of a page are all drawn, without `uniform_list`: a page holds at most the largest page size (50 in
//!   EasyUI), the table has no scrolling area of its own, and rows differ in height (an open drawer, a "New" pill).
//! - The columns' widths follow the browser's table layout (each column as wide as its widest cell, the room left
//!   shared in proportion to those widths) from the widths measured in the frame before: the first frame of new
//!   content can draw with the widths of the content before it.
//! - The checkboxes and the rows-per-page `<select>` are drawn like Chrome's own controls on macOS, in the scheme
//!   easyui.site sets on its page (`color-scheme: dark` in the dark theme): the checkbox white with a gray edge (dark
//!   gray with a light gray edge), its edge darker (lighter) under the pointer, filled with `accent-color` (the text
//!   color) when checked; the `<select>` as wide as its longest option with Chrome's chevron. Other browsers and
//!   systems draw them otherwise. The `<select>` opens a list of its options below it.
//! - The column menu draws over everything and is not cut by the table's rounded edge.
//! - `whileTap={{ scale: 0.96 }}` shrinks a button's ground and edge; its icon and label keep their size.
//! - `title` tooltips, `aria-*`, `accentColor` (EasyUI sets a CSS variable that nothing reads), `priority` (EasyUI
//!   reads it nowhere) and `className` are left out.
//! - The letter spacing the texts take from easyui.site's `body` (-0.011em) is left out, so they are about 2% longer.
//!   The title's `tracking-tight` is drawn with `text::TrackedText`.
//! - `useReducedMotion` is not followed: GPUI does not read the system's setting.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Anchor, Animation, AnimationExt, AnyElement, App, ClickEvent, Context, Div, ElementId, Entity, FocusHandle,
    FontWeight, Hsla, IntoElement, KeyDownEvent, KeyboardButton, MouseButton, ParentElement, Pixels, Render,
    SharedString, Stateful, Styled, Subscription, Window, div, point, prelude::*, px, relative,
};

use crate::data::{self, ButtonLook, Ground, NativeSelect, PathIcon, child_id};
use crate::data_table::CellValue;
use crate::focus::keyed_focus;
use crate::icon::{Icon, IconName};
use crate::motion::{self, Easing, Spring, Tween, transition_color};
use crate::tailwind::TailwindText;
use crate::tailwind::{BREAKPOINT_SM, ROSE_500};
use crate::text::TrackedText;
use crate::text_input::{InputFrame, TextInput, TextInputEvent};
use crate::theme::{ActiveTheme, Theme};
use crate::truncate::TruncatedText;
use {crate::layout, crate::pointer::Pointer};

/// `SPRING_PHYSICS`.
const SPRING: Spring = Spring::new(300., 32., 0.6);

// ---------------------------------------------------------------------------------------------------------------
// Rows and columns

/// A row of an [`AdvancedDataTable`].
pub trait AdvancedDataTableRow: 'static {
    /// `row.id`. A row without one is `row-<its index on the page>`, as in EasyUI.
    fn id(&self) -> Option<SharedString> {
        None
    }

    /// `row[key]`: what a column's [`ColumnDef::accessor_key`] reads.
    fn value(&self, key: &str) -> CellValue {
        let _ = key;
        CellValue::Null
    }

    /// The row's own strings and numbers (`Object.values(row)` without the rest), which the search matches.
    fn values(&self) -> Vec<CellValue> {
        Vec::new()
    }
}

/// Where a column puts its header and its cells' content.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ColumnAlign {
    /// `left` (the default).
    #[default]
    Left,
    /// `center`.
    Center,
    /// `right`: tabular figures, too.
    Right,
}

/// Which way the rows sort.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SortDirection {
    /// `asc`.
    Asc,
    /// `desc`.
    Desc,
}

/// How the rows show (EasyUI's `DataTableViewMode`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ViewMode {
    /// Cards in a window narrower than 640px, the table otherwise, again whenever the window is resized (the default).
    #[default]
    Auto,
    /// The table.
    Table,
    /// Cards.
    Cards,
}

/// A chip of a column's filter: its label, and the value it keeps the rows of (`String(value)`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilterOption {
    /// What the chip says.
    pub label: SharedString,
    /// The value it matches.
    pub value: SharedString,
}

impl FilterOption {
    /// A chip `label` for the value `value`.
    pub fn new(label: impl Into<SharedString>, value: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
        }
    }
}

type Accessor<T> = Rc<dyn Fn(&T) -> CellValue>;
type CellFn<T> = Rc<dyn Fn(&T, &CellValue, &mut Window, &mut App) -> AnyElement>;

/// A column of an [`AdvancedDataTable`] (EasyUI's `ColumnDef<T>`).
pub struct ColumnDef<T> {
    id: SharedString,
    header: SharedString,
    accessor_key: Option<SharedString>,
    accessor: Option<Accessor<T>>,
    cell: Option<CellFn<T>>,
    sortable: bool,
    filterable: bool,
    filter_options: Vec<FilterOption>,
    width: Option<Pixels>,
    align: ColumnAlign,
}

impl<T> Clone for ColumnDef<T> {
    fn clone(&self) -> Self {
        Self {
            id: self.id.clone(),
            header: self.header.clone(),
            accessor_key: self.accessor_key.clone(),
            accessor: self.accessor.clone(),
            cell: self.cell.clone(),
            sortable: self.sortable,
            filterable: self.filterable,
            filter_options: self.filter_options.clone(),
            width: self.width,
            align: self.align,
        }
    }
}

impl<T: AdvancedDataTableRow> ColumnDef<T> {
    /// A column `id` under `header`.
    pub fn new(id: impl Into<SharedString>, header: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            header: header.into(),
            accessor_key: None,
            accessor: None,
            cell: None,
            sortable: false,
            filterable: false,
            filter_options: Vec::new(),
            width: None,
            align: ColumnAlign::Left,
        }
    }

    /// `accessorKey`: the column reads `row[key]` ([`AdvancedDataTableRow::value`]).
    pub fn accessor_key(mut self, key: impl Into<SharedString>) -> Self {
        self.accessor_key = Some(key.into());
        self
    }

    /// `accessorFn`: the column reads this (when it has no [`ColumnDef::accessor_key`]).
    pub fn accessor(mut self, accessor: impl Fn(&T) -> CellValue + 'static) -> Self {
        self.accessor = Some(Rc::new(accessor));
        self
    }

    /// What its cells show, from the row and the value the column read (by default the value as text).
    pub fn cell<E: IntoElement>(mut self, cell: impl Fn(&T, &CellValue, &mut Window, &mut App) -> E + 'static) -> Self {
        self.cell = Some(Rc::new(move |row, value, window, cx| {
            cell(row, value, window, cx).into_any_element()
        }));
        self
    }

    /// Whether its header sorts the rows (off by default).
    pub fn sortable(mut self, sortable: bool) -> Self {
        self.sortable = sortable;
        self
    }

    /// Whether the filters row has its chips (with [`ColumnDef::filter_options`]).
    pub fn filterable(mut self, filterable: bool) -> Self {
        self.filterable = filterable;
        self
    }

    /// The chips of its filter.
    pub fn filter_options(mut self, options: impl IntoIterator<Item = FilterOption>) -> Self {
        self.filter_options = options.into_iter().collect();
        self
    }

    /// Its width (at least as wide as its widest cell, as a table cell's `width` is).
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }

    /// Where its header and cells put their content.
    pub fn align(mut self, align: ColumnAlign) -> Self {
        self.align = align;
        self
    }

    /// The value a cell shows: `row[accessorKey]`, `accessorFn(row)`, or nothing.
    fn read(&self, row: &T) -> Option<CellValue> {
        match (&self.accessor_key, &self.accessor) {
            (Some(key), _) => Some(row.value(key)),
            (None, Some(accessor)) => Some(accessor(row)),
            (None, None) => None,
        }
    }

    /// The value the sort and the filters read: as [`ColumnDef::read`], with `''` for nothing.
    fn key_value(&self, row: &T) -> CellValue {
        self.read(row)
            .unwrap_or_else(|| CellValue::Text(SharedString::default()))
    }
}

/// `String(v)`.
fn js_string(value: &CellValue) -> String {
    match value {
        CellValue::Null => "null".into(),
        CellValue::Bool(b) => b.to_string(),
        CellValue::Number(n) => js_number(*n),
        CellValue::Text(text) => text.to_string(),
        CellValue::Date(ms) => ms.to_string(),
    }
}

fn js_number(n: f64) -> String {
    if n == n.trunc() && n.abs() < 1e21 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

fn as_number(value: &CellValue) -> Option<f64> {
    match value {
        CellValue::Number(n) => Some(*n),
        CellValue::Bool(b) => Some(if *b { 1. } else { 0. }),
        CellValue::Date(ms) => Some(*ms as f64),
        CellValue::Text(text) => text.trim().parse().ok(),
        CellValue::Null => None,
    }
}

/// The table's sort: equal values tie, empty values go last either way, the rest by JavaScript's `>` (strings by
/// their characters, numbers by value). Values `>` cannot order (a word against a number) tie.
fn compare(a: &CellValue, b: &CellValue, dir: SortDirection) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }
    match (a == &CellValue::Null, b == &CellValue::Null) {
        (true, _) => return Ordering::Greater,
        (_, true) => return Ordering::Less,
        _ => {}
    }
    let order = match (a, b) {
        (CellValue::Text(x), CellValue::Text(y)) => {
            let (x, y): (Vec<u16>, Vec<u16>) = (x.encode_utf16().collect(), y.encode_utf16().collect());
            x.cmp(&y)
        }
        _ => match (as_number(a), as_number(b)) {
            (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
            _ => Ordering::Equal,
        },
    };
    if dir == SortDirection::Desc {
        order.reverse()
    } else {
        order
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The table

type IdsHandler = Rc<dyn Fn(&[SharedString], &mut Window, &mut App)>;
type RowIdFn<T> = Rc<dyn Fn(&T, usize) -> SharedString>;
type SubComponent<T> = Rc<dyn Fn(&T, &mut Window, &mut App) -> AnyElement>;

/// The colors of EasyUI's shadcn names, from the theme.
#[derive(Clone, Copy)]
struct Colors {
    dark: bool,
    /// `foreground`.
    fg: Hsla,
    /// `muted-foreground`.
    muted: Hsla,
    /// `border`.
    border: Hsla,
    /// `surface-raised`.
    raised: Hsla,
    /// `surface`.
    surface: Hsla,
    /// `surface-hover` (and `muted`).
    hover: Hsla,
    /// `background`.
    bg: Hsla,
}

impl Colors {
    fn of(theme: &Theme) -> Self {
        Self {
            dark: theme.is_dark(),
            fg: theme.text_primary,
            muted: theme.text_secondary,
            border: theme.border,
            raised: theme.surface_raised,
            surface: theme.surface,
            hover: theme.surface_hover,
            bg: theme.bg,
        }
    }
}

/// The spacings that change at Tailwind's `sm:` (a window at least 640px wide).
#[derive(Clone, Copy)]
struct Sizes {
    sm: bool,
}

impl Sizes {
    fn pick(self, narrow: f32, wide: f32) -> Pixels {
        px(if self.sm { wide } else { narrow })
    }
}

/// An advanced data table. See the [module](self).
pub struct AdvancedDataTable<T: AdvancedDataTableRow> {
    id: ElementId,
    data: Vec<Rc<T>>,
    columns: Vec<ColumnDef<T>>,
    get_row_id: Option<RowIdFn<T>>,
    default_view_mode: ViewMode,
    render_sub_component: Option<SubComponent<T>>,
    is_loading: bool,
    error: Option<SharedString>,
    title: Option<SharedString>,
    search_placeholder: SharedString,
    on_bulk_delete: Option<IdsHandler>,
    on_bulk_export: Option<IdsHandler>,
    empty_title: SharedString,
    empty_description: SharedString,
    page_size_options: Vec<usize>,

    search: Entity<TextInput>,
    placeholder_shown: SharedString,
    search_term: String,
    view_mode: Option<ViewMode>,
    viewport_width: Option<Pixels>,
    sort: Option<(SharedString, SortDirection)>,
    filters: Vec<(SharedString, Vec<SharedString>)>,
    selected: Vec<SharedString>,
    expanded: HashSet<SharedString>,
    hidden: HashSet<SharedString>,
    page: usize,
    page_size: usize,
    picker_open: bool,
    hovered_row: Option<SharedString>,
    bulk_count: usize,
    /// The widest cell of each column (its content), as measured in the frame before.
    natural: HashMap<SharedString, f32>,
    measuring: Rc<RefCell<HashMap<SharedString, f32>>>,
    table_width: f32,
    _subscription: Subscription,
}

impl<T: AdvancedDataTableRow> AdvancedDataTable<T> {
    /// A table `id` of `data` in `columns`.
    pub fn new(
        id: impl Into<ElementId>,
        data: impl IntoIterator<Item = T>,
        columns: impl IntoIterator<Item = ColumnDef<T>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder: SharedString = "Search...".into();
        let search = cx.new(|cx| TextInput::new(window, cx).placeholder(placeholder.clone()));
        let subscription = cx.subscribe(&search, |this: &mut Self, input, event: &TextInputEvent, cx| {
            if *event == TextInputEvent::Change {
                this.search_term = input.read(cx).value().to_string();
                cx.notify();
            }
        });
        Self {
            id: id.into(),
            data: data.into_iter().map(Rc::new).collect(),
            columns: columns.into_iter().collect(),
            get_row_id: None,
            default_view_mode: ViewMode::Auto,
            render_sub_component: None,
            is_loading: false,
            error: None,
            title: None,
            search_placeholder: placeholder.clone(),
            on_bulk_delete: None,
            on_bulk_export: None,
            empty_title: "No matching records found".into(),
            empty_description: "Try adjusting your search criteria or filters to locate what you are looking for."
                .into(),
            page_size_options: vec![5, 10, 20, 50],
            search,
            placeholder_shown: placeholder,
            search_term: String::new(),
            view_mode: None,
            viewport_width: None,
            sort: None,
            filters: Vec::new(),
            selected: Vec::new(),
            expanded: HashSet::new(),
            hidden: HashSet::new(),
            page: 1,
            page_size: 10,
            picker_open: false,
            hovered_row: None,
            bulk_count: 0,
            natural: HashMap::new(),
            measuring: Rc::new(RefCell::new(HashMap::new())),
            table_width: 0.,
            _subscription: subscription,
        }
    }

    /// `getRowId`: a row's id from the row and its index on the page (by default `row.id`, else `row-<index>`).
    pub fn get_row_id(mut self, get: impl Fn(&T, usize) -> SharedString + 'static) -> Self {
        self.get_row_id = Some(Rc::new(get));
        self
    }

    /// The rows per page it starts with (10 by default).
    pub fn default_page_size(mut self, size: usize) -> Self {
        self.page_size = size.max(1);
        self
    }

    /// How the rows show at first.
    pub fn default_view_mode(mut self, mode: ViewMode) -> Self {
        self.default_view_mode = mode;
        self
    }

    /// The drawer a row opens, built from the row. Rows get a chevron to open it.
    pub fn render_sub_component<E: IntoElement>(
        mut self,
        render: impl Fn(&T, &mut Window, &mut App) -> E + 'static,
    ) -> Self {
        self.render_sub_component = Some(Rc::new(move |row, window, cx| {
            render(row, window, cx).into_any_element()
        }));
        self
    }

    /// Shows five pulsing bars in place of the rows.
    pub fn is_loading(mut self, loading: bool) -> Self {
        self.is_loading = loading;
        self
    }

    /// Shows "Failed to load data" with `error` in place of the rows.
    pub fn error(mut self, error: impl Into<SharedString>) -> Self {
        self.error = Some(error.into());
        self
    }

    /// The toolbar's title.
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// The search field's placeholder ("Search..." by default).
    pub fn search_placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.search_placeholder = placeholder.into();
        self
    }

    /// Puts a Delete button in the bulk bar, which runs `handler` with the ids selected.
    pub fn on_bulk_delete(mut self, handler: impl Fn(&[SharedString], &mut Window, &mut App) + 'static) -> Self {
        self.on_bulk_delete = Some(Rc::new(handler));
        self
    }

    /// Puts an Export button in the bulk bar, which runs `handler` with the ids selected.
    pub fn on_bulk_export(mut self, handler: impl Fn(&[SharedString], &mut Window, &mut App) + 'static) -> Self {
        self.on_bulk_export = Some(Rc::new(handler));
        self
    }

    /// The empty state's title ("No matching records found" by default).
    pub fn empty_title(mut self, title: impl Into<SharedString>) -> Self {
        self.empty_title = title.into();
        self
    }

    /// The empty state's text.
    pub fn empty_description(mut self, description: impl Into<SharedString>) -> Self {
        self.empty_description = description.into();
        self
    }

    /// The choices of "Rows per page" (5, 10, 20 and 50 by default).
    pub fn page_size_options(mut self, options: impl IntoIterator<Item = usize>) -> Self {
        self.page_size_options = options.into_iter().collect();
        self
    }

    /// Replaces the rows (the page, the selection and the open drawers stay as they are, as in EasyUI).
    pub fn set_data(&mut self, data: impl IntoIterator<Item = T>, cx: &mut Context<Self>) {
        self.data = data.into_iter().map(Rc::new).collect();
        cx.notify();
    }

    /// Changes whether it shows the loading bars.
    pub fn set_loading(&mut self, loading: bool, cx: &mut Context<Self>) {
        self.is_loading = loading;
        cx.notify();
    }

    /// Changes the error it shows (`None` for none).
    pub fn set_error(&mut self, error: Option<SharedString>, cx: &mut Context<Self>) {
        self.error = error;
        cx.notify();
    }

    /// The ids of the rows selected, in the order they were selected.
    pub fn selected_ids(&self) -> &[SharedString] {
        &self.selected
    }

    fn row_id(&self, row: &T, index: usize) -> SharedString {
        match &self.get_row_id {
            Some(get) => get(row, index),
            None => row
                .id()
                .filter(|id| !id.is_empty())
                .unwrap_or_else(|| format!("row-{index}").into()),
        }
    }

    fn view_mode(&mut self, window: &Window) -> ViewMode {
        let width = window.viewport_size().width;
        let mobile = width < BREAKPOINT_SM;
        match self.view_mode {
            None => {
                let mode = match self.default_view_mode {
                    ViewMode::Auto if mobile => ViewMode::Cards,
                    ViewMode::Auto => ViewMode::Table,
                    mode => mode,
                };
                self.view_mode = Some(mode);
                self.viewport_width = Some(width);
            }
            // The resize listener of `defaultViewMode="auto"`.
            Some(mode) if self.default_view_mode == ViewMode::Auto && self.viewport_width != Some(width) => {
                self.viewport_width = Some(width);
                self.view_mode = Some(match mode {
                    ViewMode::Table if mobile => ViewMode::Cards,
                    ViewMode::Cards if !mobile => ViewMode::Table,
                    mode => mode,
                });
            }
            _ => {}
        }
        self.view_mode.unwrap_or(ViewMode::Table)
    }

    /// The rows the search and the filters keep, in the sort's order.
    fn filtered(&self) -> Vec<Rc<T>> {
        let mut rows: Vec<Rc<T>> = self.data.clone();
        if !self.search_term.trim().is_empty() {
            let query = self.search_term.to_lowercase();
            rows.retain(|row| {
                row.values().iter().any(|value| match value {
                    CellValue::Text(_) | CellValue::Number(_) => js_string(value).to_lowercase().contains(&query),
                    _ => false,
                })
            });
        }
        for (column, values) in &self.filters {
            if values.is_empty() {
                continue;
            }
            let Some(column) = self.columns.iter().find(|c| c.id == *column) else {
                continue;
            };
            rows.retain(|row| {
                let value = js_string(&column.key_value(row));
                values.iter().any(|kept| kept.as_ref() == value)
            });
        }
        if let Some((key, dir)) = &self.sort
            && let Some(column) = self.columns.iter().find(|c| c.id == *key)
        {
            let mut keyed: Vec<(CellValue, Rc<T>)> =
                rows.into_iter().map(|row| (column.key_value(&row), row)).collect();
            keyed.sort_by(|a, b| compare(&a.0, &b.0, *dir));
            rows = keyed.into_iter().map(|(_, row)| row).collect();
        }
        rows
    }

    fn handle_sort(&mut self, column: SharedString, cx: &mut Context<Self>) {
        self.sort = match &self.sort {
            Some((key, SortDirection::Asc)) if *key == column => Some((column, SortDirection::Desc)),
            Some((key, SortDirection::Desc)) if *key == column => None,
            _ => Some((column, SortDirection::Asc)),
        };
        cx.notify();
    }

    fn toggle_filter(&mut self, column: SharedString, value: SharedString, cx: &mut Context<Self>) {
        match self.filters.iter_mut().find(|(id, _)| *id == column) {
            Some((_, values)) => {
                if let Some(at) = values.iter().position(|v| *v == value) {
                    values.remove(at);
                } else {
                    values.push(value);
                }
            }
            None => self.filters.push((column, vec![value])),
        }
        self.page = 1;
        cx.notify();
    }

    fn clear_filters(&mut self, cx: &mut Context<Self>) {
        self.filters.clear();
        self.search_term.clear();
        self.search.update(cx, |input, cx| input.clear(cx));
        self.page = 1;
        cx.notify();
    }

    fn toggle(set: &mut Vec<SharedString>, id: SharedString) {
        if let Some(at) = set.iter().position(|other| *other == id) {
            set.remove(at);
        } else {
            set.push(id);
        }
    }

    fn bulk(&self, handler: &Option<IdsHandler>, window: &mut Window, cx: &mut App) {
        if let Some(handler) = handler.clone() {
            let ids = self.selected.clone();
            window.defer(cx, move |window, cx| handler(&ids, window, cx));
        }
    }

    // -----------------------------------------------------------------------------------------------------------
    // Toolbar

    fn toolbar(
        &mut self,
        view: ViewMode,
        colors: Colors,
        sizes: Sizes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme().clone();
        let count = self.selected.len();
        if count > 0 {
            self.bulk_count = count;
        }
        let pill = (count > 0).then(|| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .px(px(10.))
                .py(px(2.))
                .rounded_full()
                .bg(colors.hover.opacity(0.4))
                .border_1()
                .border_color(colors.border.opacity(0.4))
                .tw_text_xs()
                .text_color(colors.fg)
                .child(div().size(px(6.)).rounded_full().bg(colors.fg))
                .child(format!("{count} selected"))
        });
        let left = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .min_w_0()
            .children(self.title.clone().map(|title| {
                div()
                    .min_w_0()
                    .tw_text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.fg)
                    // `truncate tracking-tight`
                    .child(TrackedText::new(title, -0.025).truncate())
            }))
            .children(pill);

        let search = self.search_field(colors, sizes, window, cx);
        let (view_button, _) = self.tool_button("view-mode", colors, sizes, window, cx);
        let view_button = view_button
            .child(self.tool_icon(
                "view-mode",
                if view == ViewMode::Cards {
                    IconName::List
                } else {
                    IconName::LayoutGrid
                },
                colors,
                window,
                cx,
            ))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                let mode = this.view_mode(window);
                this.view_mode = Some(if mode == ViewMode::Cards {
                    ViewMode::Table
                } else {
                    ViewMode::Cards
                });
                cx.notify();
            }));
        let (picker_button, _) = self.tool_button("columns", colors, sizes, window, cx);
        let picker_button = picker_button
            .child(self.tool_icon("columns", IconName::SlidersHorizontal, colors, window, cx))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.picker_open = !this.picker_open;
                cx.notify();
            }));
        let picker = self.picker_open.then(|| self.column_picker(colors, &theme, window, cx));
        // The menu's checkboxes follow the button in EasyUI's DOM; GPUI puts what the menu draws last.
        let picker_focus = keyed_focus(window, cx, child_id(&child_id(&self.id, "columns"), "focus"), true);
        let picker_stops: Vec<FocusHandle> = if self.picker_open {
            self.columns
                .iter()
                .map(|column| {
                    let row = child_id(&self.id, format!("picker-{}", column.id));
                    checkbox_focus(window, cx, &child_id(&row, "check"))
                })
                .collect()
        } else {
            Vec::new()
        };
        let right = div()
            .flex()
            .items_center()
            .gap(sizes.pick(6., 10.))
            .when(!sizes.sm, |right| right.w_full())
            .child(search)
            .child(view_button)
            .child(
                div()
                    .relative()
                    .flex_none()
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        crate::focus::popover_tab(event, &picker_focus, &picker_stops, window, cx);
                    })
                    .child(picker_button)
                    .children(picker),
            );

        let head = div()
            .flex()
            .justify_between()
            .gap(sizes.pick(10., 16.))
            .map(|head| {
                if sizes.sm {
                    head.flex_row().items_center()
                } else {
                    head.flex_col()
                }
            })
            .child(left)
            .child(right);

        let shown = count > 0;
        let bar = motion::presence(window, cx, child_id(&self.id, "bulk"), shown, SPRING).map(|progress| {
            let content = self.bulk_bar(self.bulk_count, colors, sizes, window, cx);
            layout::auto_height(window, cx, child_id(&self.id, "bulk-height"), progress, content)
                .opacity(progress.clamp(0., 1.))
        });

        div()
            .px(sizes.pick(14., 28.))
            .py(sizes.pick(12., 20.))
            .border_b_1()
            .border_color(colors.border.opacity(0.5))
            .flex()
            .flex_col()
            .gap(sizes.pick(12., 16.))
            .child(head)
            .children(bar)
    }

    fn search_field(&mut self, colors: Colors, sizes: Sizes, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        if self.placeholder_shown != self.search_placeholder {
            let placeholder = self.search_placeholder.clone();
            self.search
                .update(cx, |input, cx| input.set_placeholder(placeholder, cx));
            self.placeholder_shown = self.search_placeholder.clone();
        }
        self.search
            .update(cx, |input, _| input.set_placeholder_color(colors.muted));
        let focused = self.search.read(cx).is_focused(window);
        let radius = theme.rounded_lg();
        let border = transition_color(
            window,
            cx,
            child_id(&self.id, "search-border"),
            if focused {
                colors.border
            } else {
                colors.border.opacity(0.6)
            },
            Tween::tailwind(0.15),
        );
        let clear = (!self.search_term.is_empty()).then(|| {
            let hovered = Pointer::of(window, cx, &child_id(&self.id, "search-clear"));
            let color = if hovered.hovered { colors.fg } else { colors.muted };
            // A `<button>` with no focus classes: the page's outline, square, after Tab.
            let focus = keyed_focus(window, cx, child_id(&self.id, "search-clear-focus"), true);
            let focused = crate::focus::is_focus_visible(&focus, window, cx);
            let button = div()
                .id(child_id(&self.id, "search-clear"))
                .relative()
                .p(px(2.))
                .cursor_pointer()
                .child(Icon::new(IconName::X).size(px(12.)).color(color))
                .when(focused, |button| {
                    button.child(crate::focus::focus_visible(px(0.), theme.indicator_active))
                })
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.search_term.clear();
                    this.search.update(cx, |input, cx| input.clear(cx));
                    cx.notify();
                }));
            let button = data::tab_button(button, &focus);
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right(sizes.pick(8., 10.))
                .flex()
                .items_center()
                .child(hovered.track(button))
        });
        div()
            .relative()
            .min_w_0()
            .map(|field| {
                if sizes.sm {
                    field.w(px(256.)).flex_none()
                } else {
                    field.flex_1()
                }
            })
            .child(
                div()
                    .id(child_id(&self.id, "search"))
                    .w_full()
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .pl(sizes.pick(32., 36.))
                    .pr(sizes.pick(28., 32.))
                    .rounded(radius)
                    .border_1()
                    .border_color(border)
                    .bg(colors.raised.opacity(0.2))
                    .tw_text_xs()
                    .text_color(colors.fg)
                    .input_frame(&self.search, cx)
                    .child(div().flex_1().min_w_0().child(self.search.clone())),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(sizes.pick(10., 12.))
                    .flex()
                    .items_center()
                    .child(Icon::new(IconName::Search).size(px(14.)).color(colors.muted)),
            )
            .children(clear)
            .when(focused, |field| {
                field.child(crate::focus::outline(radius, 2., 0., theme.indicator_active))
            })
    }

    /// The view-mode and columns buttons: `p-1.5 sm:p-2 rounded-lg border bg-surface-raised/20`, tapped to 0.96.
    fn tool_button(
        &self,
        name: &'static str,
        colors: Colors,
        sizes: Sizes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Stateful<Div>, bool) {
        let radius = cx.theme().rounded_lg();
        let id = child_id(&self.id, name);
        let hovered = Pointer::of(window, cx, &id);
        let border = transition_color(
            window,
            cx,
            child_id(&id, "border"),
            if hovered.hovered {
                colors.border
            } else {
                colors.border.opacity(0.6)
            },
            Tween::tailwind(0.15),
        );
        let (button, pointer) = ButtonLook::tap(radius, 0.96).build(window, cx, id, |_| Ground {
            bg: colors.raised.opacity(0.2),
            border: Some(border),
            ring: None,
        });
        (button.size(sizes.pick(28., 32.)), pointer.hovered)
    }

    fn tool_icon(&self, name: &'static str, icon: IconName, colors: Colors, window: &mut Window, cx: &mut App) -> Icon {
        let id = child_id(&self.id, name);
        let hovered = Pointer::of(window, cx, &id).hovered;
        let color = transition_color(
            window,
            cx,
            child_id(&id, "icon"),
            if hovered { colors.fg } else { colors.muted },
            Tween::tailwind(0.15),
        );
        Icon::new(icon).size(px(14.)).color(color)
    }

    fn column_picker(&self, colors: Colors, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let last = self.columns.len().saturating_sub(1);
        let rows: Vec<AnyElement> = self
            .columns
            .iter()
            .enumerate()
            .map(|(index, column)| {
                let visible = !self.hidden.contains(&column.id);
                let id = child_id(&self.id, format!("picker-{}", column.id));
                let pointer = Pointer::of(window, cx, &id);
                let hovered = pointer.hovered;
                let key = column.id.clone();
                let toggle = {
                    let key = key.clone();
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if !this.hidden.remove(&key) {
                            this.hidden.insert(key.clone());
                        }
                        cx.notify();
                    })
                };
                let check_id = child_id(&id, "check");
                // A press on the `<label>` focuses its checkbox, as a press on the checkbox does.
                let check_focus = checkbox_focus(window, cx, &check_id);
                let check = native_checkbox(check_id, visible, false, 13., colors, hovered, toggle, window, cx);
                let row = div()
                    .id(id)
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py(px(6.))
                    .rounded(theme.rounded_md())
                    .when(index < last, |row| {
                        row.border_b_1().border_color(colors.border.opacity(0.4))
                    })
                    .when(hovered, |row| row.bg(colors.hover.opacity(0.5)))
                    .tw_text_xs()
                    .text_color(if hovered { colors.fg } else { colors.fg.opacity(0.8) })
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        window.focus(&check_focus, cx);
                        window.prevent_default();
                    })
                    .child(check)
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(TruncatedText::new(column.header.clone())),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if !this.hidden.remove(&key) {
                            this.hidden.insert(key.clone());
                        }
                        cx.notify();
                    }));
                pointer.track(row).into_any_element()
            })
            .collect();
        let panel = div()
            .id(child_id(&self.id, "picker"))
            .w(px(192.))
            .max_h(px(240.))
            .overflow_y_scroll()
            .rounded(theme.rounded_xl())
            .border_1()
            .border_color(colors.border.opacity(0.7))
            .bg(colors.surface)
            .p_2()
            .shadow(theme.shadow_elevated.clone())
            .occlude()
            .child(
                div()
                    .px_2()
                    .py_1()
                    .tw_text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.muted)
                    .child("Columns"),
            )
            .children(rows);
        div().absolute().top_full().right_0().child(crate::overlay::popover(
            Anchor::TopRight,
            point(px(0.), px(8.)),
            panel,
        ))
    }

    fn bulk_bar(&self, count: usize, colors: Colors, sizes: Sizes, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let radius = theme.rounded_md();
        let export = self.on_bulk_export.is_some().then(|| {
            let id = child_id(&self.id, "export");
            let bg = hover_color(window, cx, &id, colors.hover.opacity(0.), colors.hover);
            let (button, _) = ButtonLook::tap(radius, 0.96).build(window, cx, id, |_| Ground {
                bg,
                border: Some(colors.border.opacity(0.6)),
                ring: None,
            });
            // `px-2.5 py-1` and the 1px border, which `ButtonLook` draws on the ground only.
            button
                .gap(px(6.))
                .px(px(11.))
                .py(px(5.))
                .text_color(colors.fg)
                .child(Icon::new(IconName::Download).size(px(12.)).color(colors.fg))
                .child(div().relative().child("Export"))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    let handler = this.on_bulk_export.clone();
                    this.bulk(&handler, window, cx)
                }))
        });
        let delete = self.on_bulk_delete.is_some().then(|| {
            let rose = data::hex(ROSE_500);
            let id = child_id(&self.id, "delete");
            let bg = hover_color(window, cx, &id, rose.opacity(0.1), rose.opacity(0.2));
            let (button, _) = ButtonLook::tap(radius, 0.96).build(window, cx, id, |_| Ground {
                bg,
                border: Some(rose.opacity(0.2)),
                ring: None,
            });
            button
                .gap(px(6.))
                .px(px(11.))
                .py(px(5.))
                .text_color(rose)
                .child(Icon::new(IconName::Trash2).size(px(12.)).color(rose))
                .child(div().relative().child("Delete"))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    let handler = this.on_bulk_delete.clone();
                    this.bulk(&handler, window, cx)
                }))
        });
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .p(sizes.pick(8., 10.))
            .rounded(theme.rounded_lg())
            .bg(colors.raised.opacity(0.3))
            .border_1()
            .border_color(colors.border.opacity(0.5))
            .tw_text_xs()
            .child(
                div()
                    .text_color(colors.muted)
                    .child(format!("{count} item{} selected:", if count == 1 { "" } else { "s" })),
            )
            .child(div().flex().items_center().gap_2().children(export).children(delete))
    }

    // -----------------------------------------------------------------------------------------------------------
    // Filters

    fn filters_row(
        &self,
        colors: Colors,
        sizes: Sizes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let filterable: Vec<&ColumnDef<T>> = self
            .columns
            .iter()
            .filter(|column| column.filterable && !column.filter_options.is_empty())
            .collect();
        if filterable.is_empty() {
            return None;
        }
        let theme = cx.theme().clone();
        let active: usize = self.filters.iter().map(|(_, values)| values.len()).sum();
        let mut row = div()
            .id(child_id(&self.id, "filters"))
            .px(sizes.pick(16., 28.))
            .py(sizes.pick(8., 10.))
            .border_b_1()
            .border_color(colors.border.opacity(0.5))
            .bg(colors.raised.opacity(0.15))
            .flex()
            .items_center()
            .gap(sizes.pick(8., 10.))
            .tw_text_xs()
            .map(|row| {
                if sizes.sm {
                    row.flex_wrap()
                } else {
                    row.overflow_x_scroll()
                }
            })
            .child(div().flex_none().text_color(colors.muted).child("Filters:"));
        for column in filterable {
            let selected: Vec<SharedString> = self
                .filters
                .iter()
                .find(|(id, _)| *id == column.id)
                .map(|(_, values)| values.clone())
                .unwrap_or_default();
            let mut group = div()
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .bg(colors.raised.opacity(0.3))
                .border_1()
                .border_color(colors.border.opacity(0.5))
                .p(px(2.))
                .rounded(theme.rounded_lg())
                .child(
                    div()
                        .px_2()
                        .text_color(colors.muted)
                        .child(format!("{}:", column.header)),
                );
            for option in &column.filter_options {
                let on = selected.contains(&option.value);
                let id = child_id(&self.id, format!("filter-{}-{}", column.id, option.value));
                let pointer = Pointer::of(window, cx, &id);
                let bg = transition_color(
                    window,
                    cx,
                    child_id(&id, "bg"),
                    if on {
                        colors.fg
                    } else if pointer.hovered {
                        colors.hover.opacity(0.5)
                    } else {
                        colors.hover.opacity(0.)
                    },
                    Tween::tailwind(0.15),
                );
                let text = transition_color(
                    window,
                    cx,
                    child_id(&id, "text"),
                    if on {
                        colors.bg
                    } else if pointer.hovered {
                        colors.fg
                    } else {
                        colors.muted
                    },
                    Tween::tailwind(0.15),
                );
                let (button, _) = ButtonLook::tap(theme.rounded_md(), 1.).build(window, cx, id, |_| Ground::from(bg));
                let column_id = column.id.clone();
                let value = option.value.clone();
                group = group.child(
                    button
                        .px_2()
                        .py(px(2.))
                        .text_color(text)
                        .when(on, |button| button.font_weight(FontWeight::MEDIUM))
                        .child(div().relative().child(option.label.clone()))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.toggle_filter(column_id.clone(), value.clone(), cx)
                        })),
                );
            }
            row = row.child(group);
        }
        if active > 0 {
            let id = child_id(&self.id, "reset");
            let (button, pointer) =
                ButtonLook::tap(px(0.), 1.).build(window, cx, id.clone(), |_| gpui::transparent_black().into());
            let text = transition_color(
                window,
                cx,
                child_id(&id, "text"),
                if pointer.hovered { colors.fg } else { colors.muted },
                Tween::tailwind(0.15),
            );
            // `ml-auto` as a box that takes the room left on its line: taffy 0.9 drops the line's `gap` when an auto
            // margin takes that room, and packs the chips together.
            row = row.child(
                div().flex_grow_1().flex().justify_end().child(
                    button
                        .text_color(text)
                        .child(format!("Reset ({active})"))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.clear_filters(cx))),
                ),
            );
        }
        Some(row)
    }

    // -----------------------------------------------------------------------------------------------------------
    // Content

    fn content(
        &mut self,
        view: ViewMode,
        page: &[Rc<T>],
        colors: Colors,
        sizes: Sizes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        if let Some(error) = &self.error {
            return div()
                .py_12()
                .px_6()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .text_center()
                .child(
                    Icon::new(IconName::CircleAlert)
                        .size(px(20.))
                        .color(data::hex(ROSE_500)),
                )
                .child(
                    div()
                        .tw_text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.fg)
                        .child("Failed to load data"),
                )
                .child(
                    div()
                        .max_w(px(384.))
                        .tw_text_xs()
                        .text_color(colors.muted)
                        .child(error.clone()),
                )
                .into_any_element();
        }
        if self.is_loading {
            return div()
                .p_6()
                .flex()
                .flex_col()
                .gap_3()
                .children((0..5).map(|i| {
                    div()
                        .h_9()
                        .rounded(theme.rounded_lg())
                        .bg(colors.raised.opacity(0.3))
                        .with_animation(
                            child_id(&self.id, format!("pulse-{i}")),
                            Animation::new(Duration::from_secs(2)).repeat(),
                            |bar, t| {
                                bar.opacity(motion::keyframes(
                                    &[1., 0.5, 1.],
                                    t,
                                    Easing::CubicBezier(0.4, 0., 0.6, 1.),
                                ))
                            },
                        )
                }))
                .into_any_element();
        }
        if page.is_empty() {
            let id = child_id(&self.id, "clear-filters");
            let bg = hover_color(window, cx, &id, colors.hover.opacity(0.), colors.hover);
            let (button, _) = ButtonLook::tap(theme.rounded_md(), 1.).build(window, cx, id, |_| Ground {
                bg,
                border: Some(colors.border.opacity(0.6)),
                ring: None,
            });
            return div()
                .py(sizes.pick(48., 64.))
                .px_6()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .text_center()
                .child(
                    div()
                        .mb_1()
                        .size_9()
                        .rounded_full()
                        .bg(colors.raised.opacity(0.4))
                        .border_1()
                        .border_color(colors.border.opacity(0.5))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(IconName::Search).size(px(16.)).color(colors.muted)),
                )
                .child(
                    div()
                        .tw_text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.fg)
                        .child(self.empty_title.clone()),
                )
                .child(
                    div()
                        .max_w(px(320.))
                        .tw_text_xs()
                        .text_color(colors.muted)
                        .child(self.empty_description.clone()),
                )
                .child(
                    // `px-3 py-1` and the 1px border, which `ButtonLook` draws on the ground only.
                    button
                        .mt_2()
                        .px(px(13.))
                        .py(px(5.))
                        .tw_text_xs()
                        .text_color(colors.fg)
                        .child(div().relative().child("Clear filters"))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.clear_filters(cx))),
                )
                .into_any_element();
        }
        if view == ViewMode::Cards {
            self.cards(page, colors, sizes, window, cx).into_any_element()
        } else {
            self.table(page, colors, sizes, window, cx).into_any_element()
        }
    }

    fn visible_columns(&self) -> Vec<ColumnDef<T>> {
        self.columns
            .iter()
            .filter(|column| !self.hidden.contains(&column.id))
            .cloned()
            .collect()
    }

    fn page_ids(&self, page: &[Rc<T>]) -> Vec<SharedString> {
        page.iter().enumerate().map(|(i, row)| self.row_id(row, i)).collect()
    }

    fn select_all_checkbox(
        &self,
        page: &[Rc<T>],
        colors: Colors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let ids = self.page_ids(page);
        let on_page = ids.iter().filter(|id| self.selected.contains(id)).count();
        let all = !ids.is_empty() && on_page == ids.len();
        let indeterminate = on_page > 0 && !all;
        let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| {
            if all {
                this.selected.retain(|id| !ids.contains(id));
            } else {
                for id in &ids {
                    if !this.selected.contains(id) {
                        this.selected.push(id.clone());
                    }
                }
            }
            cx.notify();
        });
        native_checkbox(
            child_id(&self.id, "check-all"),
            all,
            indeterminate,
            16.,
            colors,
            false,
            toggle,
            window,
            cx,
        )
    }

    fn row_checkbox(
        &self,
        id: &SharedString,
        colors: Colors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let selected = self.selected.contains(id);
        let row_id = id.clone();
        native_checkbox(
            child_id(&self.id, format!("check-{id}")),
            selected,
            false,
            16.,
            colors,
            false,
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                Self::toggle(&mut this.selected, row_id.clone());
                cx.notify();
            }),
            window,
            cx,
        )
    }

    fn expand_button(
        &self,
        id: &SharedString,
        colors: Colors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let expanded = self.expanded.contains(id);
        let button_id = child_id(&self.id, format!("expand-{id}"));
        let (button, pointer) = ButtonLook::tap(cx.theme().rounded(), 1.)
            .build(window, cx, button_id.clone(), |_| gpui::transparent_black().into());
        let color = transition_color(
            window,
            cx,
            child_id(&button_id, "color"),
            if pointer.hovered { colors.fg } else { colors.muted },
            Tween::tailwind(0.15),
        );
        let angle = motion::animate(
            window,
            cx,
            child_id(&button_id, "angle"),
            if expanded { 90. } else { 0. },
            SPRING,
        );
        let row_id = id.clone();
        button
            .p_1()
            .child(
                Icon::new(IconName::ChevronRight)
                    .size(px(14.))
                    .color(color)
                    .rotate(gpui::Radians(angle.to_radians())),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if !this.expanded.remove(&row_id) {
                    this.expanded.insert(row_id.clone());
                }
                cx.notify();
            }))
    }

    /// A row's drawer, whose padding and border add up to `floor`: `height: 0` to `auto` and opacity 0 to 1 on
    /// `SPRING_PHYSICS` as it opens.
    fn drawer(
        &self,
        id: &SharedString,
        floor: Pixels,
        content: impl IntoElement,
        window: &mut Window,
        cx: &mut App,
    ) -> Div {
        let progress = motion::animate_from(window, cx, child_id(&self.id, format!("drawer-{id}")), 0., 1., SPRING);
        layout::auto_height(
            window,
            cx,
            child_id(&self.id, format!("drawer-height-{id}")),
            progress,
            content,
        )
        // `height: 0` cannot take away the padding and border of a `box-sizing: border-box` box.
        .min_h(floor)
        .opacity(progress.clamp(0., 1.))
    }

    /// A cell's content, laid out at its own width, which it writes down for its column's width.
    fn measured(&self, column: &SharedString, content: impl IntoElement) -> Div {
        let measuring = self.measuring.clone();
        let column = column.clone();
        div()
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .whitespace_nowrap()
            .child(content)
            .child(layout::on_bounds(move |bounds, _, _| {
                let width = f32::from(bounds.size.width);
                let mut measuring = measuring.borrow_mut();
                let widest = measuring.entry(column).or_insert(0.);
                *widest = widest.max(width);
            }))
    }

    /// The table's column widths (the select and drawer columns, then the data columns), and its width.
    fn widths(&self, columns: &[ColumnDef<T>], sizes: Sizes) -> (f32, Option<f32>, Vec<f32>, f32) {
        let pad = if sizes.sm { 48. } else { 28. };
        // `w-12` with `px-6` (`w-10`, `px-3.5`) cannot hold the 16px checkbox: the column takes the checkbox's width.
        let select = if sizes.sm { 64. } else { 44. };
        let expand = self
            .render_sub_component
            .is_some()
            .then_some(if sizes.sm { 38. } else { 34. });
        let natural: Vec<f32> = columns
            .iter()
            .map(|column| {
                let content = self.natural.get(&column.id).copied().unwrap_or(0.) + pad;
                column.width.map_or(content, |width| content.max(f32::from(width)))
            })
            .collect();
        let fixed = select + expand.unwrap_or(0.);
        let room = self.table_width.max(if sizes.sm { 0. } else { 500. });
        let used = fixed + natural.iter().sum::<f32>();
        let extra = (room - used).max(0.);
        let auto: Vec<usize> = (0..columns.len()).filter(|&i| columns[i].width.is_none()).collect();
        let sharing: Vec<usize> = if auto.is_empty() {
            (0..columns.len()).collect()
        } else {
            auto
        };
        let weight: f32 = sharing.iter().map(|&i| natural[i]).sum();
        let mut widths = natural.clone();
        for &i in &sharing {
            widths[i] += if weight > 0. {
                extra * natural[i] / weight
            } else {
                extra / sharing.len() as f32
            };
        }
        (select, expand, widths, used.max(room))
    }

    fn table(
        &mut self,
        page: &[Rc<T>],
        colors: Colors,
        sizes: Sizes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let columns = self.visible_columns();
        let (select_width, expand_width, widths, total) = self.widths(&columns, sizes);
        let pad_x = sizes.pick(14., 24.);
        let pad_y = sizes.pick(12., 14.);
        let cell = |width: f32, align: ColumnAlign| {
            div()
                .w(px(width))
                .flex_none()
                .flex()
                .items_center()
                .px(pad_x)
                .py(pad_y)
                .whitespace_nowrap()
                .map(|cell| match align {
                    ColumnAlign::Left => cell.justify_start(),
                    ColumnAlign::Center => cell.justify_center(),
                    ColumnAlign::Right => cell.justify_end(),
                })
        };

        // The header.
        let mut header = div()
            .w(px(total))
            .flex()
            .items_center()
            .border_b_1()
            .border_color(colors.border.opacity(0.5))
            .bg(colors.raised.opacity(0.2))
            .tw_text_xs()
            .text_color(colors.muted)
            .child(
                cell(select_width, ColumnAlign::Left)
                    .child(line_box(self.select_all_checkbox(page, colors, window, cx))),
            );
        if let Some(width) = expand_width {
            header = header.child(cell(width, ColumnAlign::Left).px(sizes.pick(6., 8.)));
        }
        for (column, width) in columns.iter().zip(&widths) {
            let content: AnyElement = if column.sortable {
                let id = child_id(&self.id, format!("sort-{}", column.id));
                let (button, pointer) =
                    ButtonLook::tap(px(0.), 1.).build(window, cx, id.clone(), |_| gpui::transparent_black().into());
                let color = transition_color(
                    window,
                    cx,
                    child_id(&id, "color"),
                    if pointer.hovered { colors.fg } else { colors.muted },
                    Tween::tailwind(0.15),
                );
                let icon: AnyElement = match &self.sort {
                    Some((key, dir)) if *key == column.id => Icon::new(if *dir == SortDirection::Asc {
                        IconName::ChevronUp
                    } else {
                        IconName::ChevronDown
                    })
                    .size(px(14.))
                    .color(colors.fg)
                    .into_any_element(),
                    _ => {
                        let icon_id = child_id(&id, "icon");
                        let icon_pointer = Pointer::of(window, cx, &icon_id);
                        let lit = icon_pointer.hovered;
                        icon_pointer
                            .track(
                                div().id(icon_id).flex().child(
                                    Icon::new(IconName::ChevronsUpDown)
                                        .size(px(12.))
                                        .color(color.opacity(if lit { 1. } else { 0.3 })),
                                ),
                            )
                            .into_any_element()
                    }
                };
                let key = column.id.clone();
                button
                    .gap(px(6.))
                    .text_color(color)
                    .font_weight(FontWeight::MEDIUM)
                    .child(column.header.clone())
                    .child(icon)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.handle_sort(key.clone(), cx)))
                    .into_any_element()
            } else {
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(column.header.clone())
                    .into_any_element()
            };
            header = header.child(cell(*width, column.align).child(self.measured(&column.id, content)));
        }

        // The rows, and their drawers.
        let mut body = div().w(px(total)).flex().flex_col().tw_text_xs();
        let rows = page.len();
        for (index, row) in page.iter().enumerate() {
            let id = self.row_id(row, index);
            let selected = self.selected.contains(&id);
            let expanded = self.expanded.contains(&id);
            let hovered = self.hovered_row.as_ref() == Some(&id);
            let bg = transition_color(
                window,
                cx,
                child_id(&self.id, format!("row-bg-{id}")),
                if hovered {
                    colors.hover.opacity(0.4)
                } else if selected {
                    colors.raised.opacity(0.35)
                } else {
                    colors.raised.opacity(0.)
                },
                Tween::tailwind(0.15),
            );
            let hover_id = id.clone();
            let mut tr = div()
                .id(child_id(&self.id, format!("row-{id}")))
                .w(px(total))
                .flex()
                .items_center()
                .bg(bg)
                // `divide-y`: a border under every row of the body but its last.
                .when(index + 1 < rows || expanded, |tr| {
                    tr.border_b_1().border_color(colors.border.opacity(0.4))
                })
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if *hovered {
                        if this.hovered_row.as_ref() != Some(&hover_id) {
                            this.hovered_row = Some(hover_id.clone());
                            cx.notify();
                        }
                    } else if this.hovered_row.as_ref() == Some(&hover_id) {
                        this.hovered_row = None;
                        cx.notify();
                    }
                }))
                .child(
                    cell(select_width, ColumnAlign::Left).child(line_box(self.row_checkbox(&id, colors, window, cx))),
                );
            if let Some(width) = expand_width {
                tr = tr.child(
                    cell(width, ColumnAlign::Left)
                        .px(sizes.pick(6., 8.))
                        .child(self.expand_button(&id, colors, window, cx)),
                );
            }
            for (column, width) in columns.iter().zip(&widths) {
                let value = column.read(row);
                let content: AnyElement = match &column.cell {
                    Some(render) => render(row, &value.clone().unwrap_or_default(), window, cx),
                    None => js_display(value.as_ref(), "").into_any_element(),
                };
                let content = self.measured(&column.id, content).text_color(colors.fg.opacity(0.8));
                let content = if column.align == ColumnAlign::Right {
                    content.tw_tabular_nums()
                } else {
                    content
                };
                tr = tr.child(cell(*width, column.align).child(content));
            }
            body = body.child(tr);
            if expanded && let Some(render) = self.render_sub_component.clone() {
                let sub = render(row, window, cx);
                let pad = sizes.pick(14., 24.);
                let drawer = self.drawer(
                    &id,
                    pad * 2. + px(1.),
                    div()
                        .p(pad)
                        .border_t_1()
                        .border_color(colors.border.opacity(0.4))
                        .child(sub),
                    window,
                    cx,
                );
                // The cell's own `border-b` wins over the row's `divide-y` border where they meet.
                body = body.child(
                    div()
                        .w(px(total))
                        .border_b_1()
                        .border_color(colors.border.opacity(0.5))
                        .bg(colors.raised.opacity(0.15))
                        .child(drawer),
                );
            }
        }

        let entity = cx.entity().downgrade();
        let measuring = self.measuring.clone();
        let commit = layout::on_bounds(move |bounds, window, cx| {
            let width = f32::from(bounds.size.width);
            let measured = std::mem::take(&mut *measuring.borrow_mut());
            let changed = entity
                .update(cx, |this, _| {
                    let changed = (this.table_width - width).abs() > 0.5
                        || measured
                            .iter()
                            .any(|(column, w)| this.natural.get(column).is_none_or(|old| (old - w).abs() > 0.5));
                    this.table_width = width;
                    this.natural.extend(measured);
                    changed
                })
                .unwrap_or(false);
            if changed {
                window.request_animation_frame();
            }
        });
        div()
            .id(child_id(&self.id, "table"))
            .relative()
            .w_full()
            .overflow_x_scroll()
            .child(header)
            .child(body)
            .child(commit)
    }

    fn cards(
        &mut self,
        page: &[Rc<T>],
        colors: Colors,
        sizes: Sizes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme().clone();
        let columns = self.visible_columns();
        let mut list = div()
            .p(sizes.pick(14., 24.))
            .flex()
            .flex_col()
            .gap(sizes.pick(10., 12.));
        for (index, row) in page.iter().enumerate() {
            let id = self.row_id(row, index);
            let selected = self.selected.contains(&id);
            let expanded = self.expanded.contains(&id);
            let bg = transition_color(
                window,
                cx,
                child_id(&self.id, format!("card-bg-{id}")),
                if selected {
                    colors.raised.opacity(0.4)
                } else {
                    colors.surface.opacity(0.3)
                },
                Tween::tailwind(0.15),
            );
            let border = transition_color(
                window,
                cx,
                child_id(&self.id, format!("card-border-{id}")),
                if selected {
                    colors.border
                } else {
                    colors.border.opacity(0.6)
                },
                Tween::tailwind(0.15),
            );
            let primary = columns.first().map(|column| {
                let value = column.read(row);
                match &column.cell {
                    Some(render) => render(row, &value.clone().unwrap_or_default(), window, cx),
                    None => js_display(value.as_ref(), "").into_any_element(),
                }
            });
            let head = div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(sizes.pick(10., 12.))
                        .min_w_0()
                        .child(self.row_checkbox(&id, colors, window, cx))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .tw_text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(colors.fg)
                                .children(primary),
                        ),
                )
                .when(self.render_sub_component.is_some(), |head| {
                    head.child(self.expand_button(&id, colors, window, cx))
                });
            let rest: Vec<AnyElement> = columns
                .iter()
                .skip(1)
                .map(|column| {
                    let value = column.read(row);
                    let content: AnyElement = match &column.cell {
                        Some(render) => render(row, &value.clone().unwrap_or_default(), window, cx),
                        None => js_display(value.as_ref(), "—").into_any_element(),
                    };
                    div()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .text_color(colors.muted)
                                .child(TruncatedText::new(column.header.clone())),
                        )
                        .child(
                            div()
                                .mt(px(2.))
                                .truncate()
                                .text_color(colors.fg.opacity(0.8))
                                .child(content),
                        )
                        .into_any_element()
                })
                .collect();
            let drawer = (expanded && self.render_sub_component.is_some()).then(|| {
                let render = self.render_sub_component.clone().expect("checked above");
                let sub = render(row, window, cx);
                let pad = sizes.pick(10., 12.);
                self.drawer(
                    &id,
                    pad + px(1.),
                    div()
                        .pt(pad)
                        .border_t_1()
                        .border_color(colors.border.opacity(0.4))
                        .child(sub),
                    window,
                    cx,
                )
            });
            list = list.child(
                div()
                    .rounded(theme.rounded_xl())
                    .border_1()
                    .border_color(border)
                    .bg(bg)
                    .p(sizes.pick(14., 16.))
                    .flex()
                    .flex_col()
                    .gap(sizes.pick(10., 12.))
                    .child(head)
                    .when(!rest.is_empty(), |card| {
                        card.child(
                            div()
                                .grid()
                                .grid_cols(2)
                                .gap(sizes.pick(10., 12.))
                                .pt(sizes.pick(10., 12.))
                                .border_t_1()
                                .border_color(colors.border.opacity(0.4))
                                .tw_text_xs()
                                .children(rest),
                        )
                    })
                    .children(drawer),
            );
        }
        list
    }

    // -----------------------------------------------------------------------------------------------------------
    // Pagination

    fn pagination(
        &self,
        total: usize,
        colors: Colors,
        sizes: Sizes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme().clone();
        let pages = total.div_ceil(self.page_size);
        let start = if total == 0 {
            0
        } else {
            (self.page - 1) * self.page_size + 1
        };
        let end = (self.page * self.page_size).min(total);
        let strong = |text: String| div().text_color(colors.fg).font_weight(FontWeight::MEDIUM).child(text);
        let count = div()
            .flex()
            .flex_wrap()
            .text_color(colors.muted)
            .child("Showing\u{a0}")
            .child(strong(format!("{start}\u{2013}{end}")))
            .child("\u{a0}of\u{a0}")
            .child(strong(total.to_string()))
            .child("\u{a0}records")
            .tw_tabular_nums();
        let select = NativeSelect::new(
            child_id(&self.id, "page-size"),
            self.page_size_options.iter().map(|size| {
                (
                    SharedString::from(size.to_string()),
                    SharedString::from(size.to_string()),
                )
            }),
            self.page_size.to_string(),
        )
        .on_change({
            let entity = cx.entity().downgrade();
            move |value: &SharedString, _, cx| {
                if let Ok(size) = value.parse::<usize>() {
                    entity
                        .update(cx, |this, cx| {
                            this.page_size = size.max(1);
                            this.page = 1;
                            cx.notify();
                        })
                        .ok();
                }
            }
        })
        .focus_ring(theme.indicator_active)
        .outline(false)
        .focus_border(colors.border)
        .native_arrow(colors.fg)
        .px_2()
        .py_1()
        .rounded(theme.rounded_md())
        .border_1()
        .border_color(colors.border.opacity(0.6))
        .bg(colors.raised.opacity(0.2))
        .tw_text_xs()
        .text_color(colors.fg);
        let size_picker = div()
            .flex()
            .items_center()
            .gap(sizes.pick(6., 8.))
            .when(sizes.sm, |picker| {
                picker.child(div().text_color(colors.muted).child("Rows per page:"))
            })
            .child(select);

        let nav = |this: &Self,
                   name: &'static str,
                   icon: IconName,
                   enabled: bool,
                   target: usize,
                   window: &mut Window,
                   cx: &mut Context<Self>| {
            let id = child_id(&this.id, name);
            let hovered = Pointer::of(window, cx, &id);
            let lit = enabled && hovered.hovered;
            let border = transition_color(
                window,
                cx,
                child_id(&id, "border"),
                if lit { colors.border } else { colors.border.opacity(0.6) },
                Tween::tailwind(0.15),
            );
            let color = transition_color(
                window,
                cx,
                child_id(&id, "color"),
                if lit { colors.fg } else { colors.muted },
                Tween::tailwind(0.15),
            );
            let (button, _) = ButtonLook {
                enabled,
                ..ButtonLook::tap(theme.rounded_md(), 0.96)
            }
            .build(window, cx, id, |_| Ground {
                bg: colors.raised.opacity(0.2),
                border: Some(border),
                ring: None,
            });
            // `p-1.5` and the 1px border, which `ButtonLook` draws on the ground only.
            button
                .p(px(7.))
                .when(!enabled, |button| button.opacity(0.25).cursor_not_allowed())
                .child(Icon::new(icon).size(px(14.)).color(color))
                .when(enabled, |button| {
                    button.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.page = target;
                        cx.notify();
                    }))
                })
        };
        let first = nav(self, "first", IconName::ChevronsLeft, self.page > 1, 1, window, cx);
        let prev = nav(
            self,
            "prev",
            IconName::ChevronLeft,
            self.page > 1,
            self.page.saturating_sub(1),
            window,
            cx,
        );
        let next = nav(
            self,
            "next",
            IconName::ChevronRight,
            self.page < pages,
            self.page + 1,
            window,
            cx,
        );
        let last = nav(
            self,
            "last",
            IconName::ChevronsRight,
            self.page < pages,
            pages,
            window,
            cx,
        );
        let controls = div()
            .flex()
            .items_center()
            .gap(sizes.pick(8., 16.))
            .map(|controls| {
                if sizes.sm {
                    controls.justify_end()
                } else {
                    controls.justify_between()
                }
            })
            .child(size_picker)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_1()
                    .child(first)
                    .child(prev)
                    .child(
                        div()
                            .px_2()
                            .text_color(colors.fg.opacity(0.9))
                            .child(format!("{}/{}", self.page, pages.max(1)))
                            .tw_tabular_nums(),
                    )
                    .child(next)
                    .child(last),
            );
        div()
            .px(sizes.pick(16., 28.))
            .py(sizes.pick(12., 16.))
            .border_t_1()
            .border_color(colors.border.opacity(0.5))
            .bg(colors.surface.opacity(0.3))
            .rounded_b(theme.rounded_2xl() - px(1.))
            .flex()
            .justify_between()
            .gap(sizes.pick(10., 12.))
            .map(|row| {
                if sizes.sm {
                    row.flex_row().items_center()
                } else {
                    row.flex_col()
                }
            })
            .tw_text_xs()
            .child(count)
            .child(controls)
    }
}

impl<T: AdvancedDataTableRow> Render for AdvancedDataTable<T> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let colors = Colors::of(&theme);
        let sizes = Sizes {
            sm: window.viewport_size().width >= BREAKPOINT_SM,
        };
        let view = self.view_mode(window);
        let filtered = self.filtered();
        let start = ((self.page.max(1) - 1) * self.page_size).min(filtered.len());
        let page: Vec<Rc<T>> = filtered.iter().skip(start).take(self.page_size).cloned().collect();

        let toolbar = self.toolbar(view, colors, sizes, window, cx);
        let filters = self.filters_row(colors, sizes, window, cx);
        let content = self.content(view, &page, colors, sizes, window, cx);
        let pagination = self.pagination(filtered.len(), colors, sizes, window, cx);
        div()
            .w_full()
            .rounded(theme.rounded_2xl())
            .border_1()
            .border_color(colors.border.opacity(0.7))
            .bg(colors.surface.opacity(if colors.dark { 0.25 } else { 0.5 }))
            .text_color(colors.fg)
            .line_height(relative(1.5))
            .child(toolbar)
            .children(filters)
            .child(content)
            .child(pagination)
    }
}

/// `String(value ?? fallback)` as a cell's text.
fn js_display(value: Option<&CellValue>, fallback: &str) -> String {
    match value {
        None | Some(CellValue::Null) => fallback.to_string(),
        Some(value) => js_string(value),
    }
}

/// A color that moves from `idle` to `hover` over 150ms while the pointer is over the element `id`
/// (`transition-colors hover:…`).
fn hover_color(window: &mut Window, cx: &mut App, id: &ElementId, idle: Hsla, hover: Hsla) -> Hsla {
    let hovered = Pointer::of(window, cx, id).hovered;
    transition_color(
        window,
        cx,
        child_id(id, "ground"),
        if hovered { hover } else { idle },
        Tween::tailwind(0.15),
    )
}

/// Chrome's `<input type="checkbox">`, `size` px, in the page's `color-scheme` (easyui.site sets `dark` on `<html>` in
/// its dark theme): white with a gray edge (dark gray with a light gray edge), the edge darker (lighter) under the
/// pointer or over its `<label>` (`label_hovered`), filled with `accent-color` (the text color) when checked, a dash
/// when `indeterminate`. A click or Space runs `on_toggle` (Enter does nothing, as no form holds it); a press focuses
/// it, and Tab shows the page's outline.
#[allow(clippy::too_many_arguments)]
fn native_checkbox(
    id: ElementId,
    checked: bool,
    indeterminate: bool,
    size: f32,
    colors: Colors,
    label_hovered: bool,
    on_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let theme = cx.theme().clone();
    let on = checked || indeterminate;
    let focus = checkbox_focus(window, cx, &id);
    let focused = crate::focus::is_focus_visible(&focus, window, cx);
    let pointer = Pointer::of(window, cx, &id);
    let hovered = label_hovered || pointer.hovered;
    // Chromium's colors for a checkbox in the light and the dark scheme.
    let (ground, edge) = match (colors.dark, hovered) {
        (false, false) => (0xffffff, 0x767676),
        (false, true) => (0xffffff, 0x4f4f4f),
        (true, false) => (0x3b3b3b, 0x858585),
        (true, true) => (0x3b3b3b, 0xacacac),
    };
    let radius = px(size * 2. / 13.);
    // Chrome draws the check in black or white, whichever stands out on `accent-color`.
    let mark = if colors.fg.l > 0.5 {
        gpui::black()
    } else {
        gpui::white()
    };
    let icon = on.then(|| {
        PathIcon::new(16., 16.).size(px(size)).stroke(
            if indeterminate {
                "M4 8h8"
            } else {
                "M4 8.3l2.7 2.7L12 5.4"
            },
            2.,
            mark,
        )
    });
    let element = div()
        .id(id)
        .relative()
        .size(px(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius)
        .cursor_pointer()
        .map(|element| {
            if on {
                element.bg(colors.fg)
            } else {
                element.bg(data::hex(ground)).border_1().border_color(data::hex(edge))
            }
        })
        .children(icon)
        .when(focused, |element| {
            // The outline goes round the border, which GPUI's absolute children are placed inside.
            let border = if on { 0. } else { 1. };
            element.child(crate::focus::outline_with_border(
                radius,
                border,
                2.,
                2.,
                theme.indicator_active,
            ))
        });
    let element = pointer.track(element);
    data::tab_button(element, &focus).on_click(move |event, window, cx| {
        if crate::focus::clicked_by(event, KeyboardButton::Space) {
            cx.stop_propagation();
            on_toggle(event, window, cx);
        }
    })
}

/// The line a table cell puts a [`native_checkbox`] on: Chrome sits the checkbox on the text's baseline, so the line is
/// 20.5px high (the 12px text's 4.5px below the baseline), the checkbox at its top. The header row is that much taller
/// than its 16px buttons, and the checkbox sits 2px above the middle of a row.
fn line_box(checkbox: Stateful<Div>) -> Div {
    div().flex_none().h(px(20.5)).child(checkbox)
}

/// The focus handle of the [`native_checkbox`] `id`.
fn checkbox_focus(window: &mut Window, cx: &mut App, id: &ElementId) -> FocusHandle {
    keyed_focus(window, cx, child_id(id, "focus"), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorting_compares_as_javascript_does() {
        let text = |s: &str| CellValue::Text(s.to_string().into());
        // Strings by their characters: "14,280" before "9,830".
        assert_eq!(
            compare(&text("14,280"), &text("9,830"), SortDirection::Asc),
            Ordering::Less
        );
        assert_eq!(
            compare(&CellValue::Number(10.), &CellValue::Number(9.), SortDirection::Asc),
            Ordering::Greater
        );
        // Empty values last either way.
        assert_eq!(
            compare(&CellValue::Null, &text("a"), SortDirection::Desc),
            Ordering::Greater
        );
        assert_eq!(
            compare(&text("a"), &CellValue::Null, SortDirection::Desc),
            Ordering::Less
        );
        assert_eq!(compare(&text("a"), &text("b"), SortDirection::Desc), Ordering::Greater);
        assert_eq!(js_string(&CellValue::Number(4.0)), "4");
        assert_eq!(js_string(&CellValue::Number(4.9)), "4.9");
    }
}
