//! EasyUI's Spotlight Search (<https://easyui.site/components/spotlight-search>): a search box over the window that
//! filters EasyUI's components, docs and actions (or items of your own) as you type, and runs the one picked.
//!
//! It is a view, as its search field is a [`TextInput`]. Open it with [`SpotlightSearch::set_open`]; it closes
//! itself when it asks to close (Escape, the ESC button, a press on the backdrop, an item run) and then runs
//! [`SpotlightSearch::on_open_change`] with `false` and [`SpotlightSearch::on_close`]:
//!
//! ```no_run
//! use egpui::{SpotlightSearch, SpotlightSearchItem};
//! use gpui::{Context, Entity, Window, prelude::*};
//!
//! struct Page {
//!     search: Entity<SpotlightSearch>,
//! }
//!
//! impl Page {
//!     fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
//!         let search = cx.new(|cx| {
//!             SpotlightSearch::new(window, cx)
//!                 .items([
//!                     SpotlightSearchItem::new("new", "New file", "Actions").action(|_, _| println!("new")),
//!                     SpotlightSearchItem::new("open", "Open…", "Actions"),
//!                 ])
//!                 .on_select(|item, _, _| println!("{}", item.title()))
//!                 .enable_global_shortcut(true)
//!         });
//!         Self { search }
//!     }
//! }
//! # impl Render for Page {
//! #     fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { self.search.clone() }
//! # }
//! ```
//!
//! # Parts
//!
//! For a search whose rows, field and state are the app's own (a command palette, a picker in steps), the parts this
//! view is drawn from can be put together by the app, which keeps what is typed, which row is picked and the scroll:
//! [`SpotlightSearchBar`] (the field's row), [`SpotlightSearchHeading`], [`SpotlightSearchRow`],
//! [`SpotlightSearchHighlight`] (the one highlight under the picked row, which can glide to it) and
//! [`SpotlightSearchKeys`] (the keys of a shortcut). Their defaults are this view's look.
//!
//! ```no_run
//! use egpui::{SpotlightSearchHighlight, SpotlightSearchMark, SpotlightSearchRow};
//! use gpui::{App, IntoElement, ParentElement, Styled, Window, div};
//!
//! fn list(picked: usize, mark: &SpotlightSearchMark) -> impl IntoElement {
//!     let rows = ["New file", "Open…"].into_iter().enumerate().map(|(index, title)| {
//!         SpotlightSearchRow::new(("row", index), title)
//!             .selected(index == picked)
//!             .mark(mark)
//!             .on_click(|_: &mut Window, _: &mut App| {})
//!     });
//!     SpotlightSearchHighlight::new("highlight", div().flex().flex_col().children(rows))
//!         .mark(mark)
//!         .spring(egpui::motion::Spring::new(520., 40., 0.6))
//! }
//! ```
//!
//! # EasyUI との違い
//!
//! - `open` is [`SpotlightSearch::set_open`], and the search keeps whether it is open, with or without `open` in
//!   EasyUI. When it asks to close, it closes itself before it runs `onOpenChange(false)` and `onClose`: GPUI does not
//!   let the parent change the search from inside the search's own call. It runs them once per close; EasyUI runs
//!   them twice when one of its own items is picked (from the item's `action` and after it).
//! - `enableGlobalShortcut`'s window listener is GPUI's `intercept_keystrokes`: ⌘K (Ctrl+K) toggles the search and
//!   Escape closes it, wherever the focus is.
//! - An item's `icon` is an [`IconName`], as the crate's other items take theirs. As in EasyUI, neither the icon nor
//!   the `shortcut` is drawn, and `recentSearches` is taken and not used.
//! - The `role`, `aria-*` and `id` attributes and `className` are left out. The dialog's differences are
//!   [`Dialog`]'s (no backdrop blur).
//! - As in EasyUI, the highlight under the selected row shows at once (its `motion.div` has a transition and nothing
//!   to animate), and the list does not scroll to the selected row as ↑ and ↓ move it.
//! - The panel keeps `shadow-elevated`, which easyui.site's stylesheet leaves without a shadow.
//! - The [parts](self#parts) are not EasyUI's: a row's icon, second line, keys and the state where it cannot be used,
//!   headings, a highlight that glides and keeps the picked row in view, and the keys' chips.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ClickEvent, ContentMask, Context, Element, ElementId, Entity, FocusHandle,
    FontWeight, GlobalElementId, Hsla, InspectorElementId, IntoElement, LayoutId, ParentElement, Pixels, Render,
    RenderOnce, ScrollHandle, SharedString, Styled, Subscription, Window, canvas, div, point, prelude::*, px, relative,
    size,
};

use crate::catalog;
use crate::command_menu::GITHUB_URL;
use crate::dialog::{Dialog, DialogPlacement};
use crate::focus::{accepts_click, is_focus_visible, outline_with_border};
use crate::icon::{Icon, IconName};
use crate::motion::{self, Spring, Tween};
use crate::pressable::child_id;
use crate::scrollbar::{self, Scrollbar};
use crate::tailwind::{BREAKPOINT_SM, TailwindText};
use crate::text_input::{InputFrame, TextInput, TextInputEvent};
use crate::theme::{ActiveTheme, Theme};
use crate::truncate::TruncatedText;

type ActionHandler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;
type OpenChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App) + 'static>;
type SelectHandler = Rc<dyn Fn(&SpotlightSearchItem, &mut Window, &mut App) + 'static>;
type ComponentHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App) + 'static>;
type DocsHandler = Rc<dyn Fn(Option<&str>, &mut Window, &mut App) + 'static>;

/// The most rows the list shows.
const MAX_RESULTS: usize = 20;

/// What one of EasyUI's own items does, besides closing the search.
#[derive(Clone, Debug, PartialEq)]
enum Builtin {
    Component(SharedString),
    Docs(&'static str),
    Github,
}

/// An item of a [`SpotlightSearch`] (EasyUI's `SpotlightSearchItem`).
#[derive(Clone)]
pub struct SpotlightSearchItem {
    id: SharedString,
    title: SharedString,
    category: SharedString,
    description: Option<SharedString>,
    icon: Option<IconName>,
    shortcut: Vec<SharedString>,
    action: Option<ActionHandler>,
    builtin: Option<Builtin>,
}

impl SpotlightSearchItem {
    /// An item titled `title` in `category` (`Components`, `Documentation`, `Actions`, `Navigation` or another).
    /// `id` tells it apart from the other items.
    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>, category: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            category: category.into(),
            description: None,
            icon: None,
            shortcut: Vec::new(),
            action: None,
            builtin: None,
        }
    }

    /// More text the search finds the item by (not drawn).
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// An icon (taken and not drawn, as in EasyUI).
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Keys of a shortcut (taken and not drawn, as in EasyUI).
    pub fn shortcut(mut self, keys: impl IntoIterator<Item = impl Into<SharedString>>) -> Self {
        self.shortcut = keys.into_iter().map(Into::into).collect();
        self
    }

    /// Runs `handler` when the item is picked, before [`SpotlightSearch::on_select`].
    pub fn action(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.action = Some(Rc::new(handler));
        self
    }

    /// The id.
    pub fn id(&self) -> &SharedString {
        &self.id
    }

    /// The title.
    pub fn title(&self) -> &SharedString {
        &self.title
    }

    /// The category.
    pub fn category(&self) -> &SharedString {
        &self.category
    }

    /// The description, if any.
    pub fn description_text(&self) -> Option<&SharedString> {
        self.description.as_ref()
    }

    /// The icon, if any.
    pub fn icon_name(&self) -> Option<IconName> {
        self.icon
    }

    /// The keys of the shortcut.
    pub fn shortcut_keys(&self) -> &[SharedString] {
        &self.shortcut
    }

    /// Whether `query` (in lower case) is in the title, the category or the description.
    fn matches(&self, query: &str) -> bool {
        self.title.to_lowercase().contains(query)
            || self.category.to_lowercase().contains(query)
            || self
                .description
                .as_ref()
                .is_some_and(|description| description.to_lowercase().contains(query))
    }
}

/// EasyUI's own items: the catalog's components, the docs, then the GitHub action.
fn default_items() -> Vec<SpotlightSearchItem> {
    let builtin = |id: String, title: &'static str, category: &'static str, builtin: Builtin| SpotlightSearchItem {
        builtin: Some(builtin),
        ..SpotlightSearchItem::new(id, title, category)
    };
    let mut items: Vec<SpotlightSearchItem> = catalog::entries()
        .map(|entry| {
            builtin(
                format!("comp-{}", entry.id),
                entry.name,
                "Components",
                Builtin::Component(entry.id.into()),
            )
        })
        .collect();
    items.extend(
        [
            ("doc-intro", "Introduction & Architecture", "introduction"),
            ("doc-quickstart", "Quick Start & CLI Installation", "quick-start"),
            ("doc-architecture", "Registry Engine & Sync Automation", "architecture"),
            (
                "doc-collaboration",
                "Contributing & Collaboration Guide",
                "collaboration",
            ),
        ]
        .into_iter()
        .map(|(id, title, topic)| builtin(id.into(), title, "Documentation", Builtin::Docs(topic))),
    );
    items.push(builtin(
        "action-github".into(),
        "View GitHub Repository",
        "Actions",
        Builtin::Github,
    ));
    items
}

/// The items `query` finds, at most [`MAX_RESULTS`]: the first ones when it is blank.
fn filter<'a>(items: &'a [SpotlightSearchItem], query: &str) -> Vec<&'a SpotlightSearchItem> {
    if query.trim().is_empty() {
        return items.iter().take(MAX_RESULTS).collect();
    }
    let query = query.to_lowercase();
    items
        .iter()
        .filter(|item| item.matches(&query))
        .take(MAX_RESULTS)
        .collect()
}

/// The search. See the [module](self).
pub struct SpotlightSearch {
    open: bool,
    query: Entity<TextInput>,
    selected: usize,
    custom_items: Option<Vec<SpotlightSearchItem>>,
    default_items: Vec<SpotlightSearchItem>,
    placeholder: SharedString,
    recent_searches: Vec<SharedString>,
    enable_global_shortcut: bool,
    on_open_change: Option<OpenChangeHandler>,
    on_close: Option<ActionHandler>,
    on_select: Option<SelectHandler>,
    on_select_component: Option<ComponentHandler>,
    on_navigate_docs: Option<DocsHandler>,
    esc: FocusHandle,
    mark: SpotlightSearchMark,
    scroll: ScrollHandle,
    shortcut: Option<Subscription>,
    _subscriptions: Vec<Subscription>,
}

impl SpotlightSearch {
    /// A closed search over EasyUI's own items.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder: SharedString = "Search components, guides, documentation...".into();
        // Tab goes on to the dialog, which keeps the focus inside it.
        let query = cx.new(|cx| {
            TextInput::new(window, cx)
                .placeholder(placeholder.clone())
                .tab_navigation(false)
        });
        let esc = cx.focus_handle().tab_stop(true);
        let subscriptions = vec![
            cx.subscribe_in(&query, window, Self::on_query),
            cx.on_focus(&esc, window, |_, _, cx| cx.notify()),
            cx.on_blur(&esc, window, |_, _, cx| cx.notify()),
        ];
        Self {
            open: false,
            query,
            selected: 0,
            custom_items: None,
            default_items: default_items(),
            placeholder,
            recent_searches: Vec::new(),
            enable_global_shortcut: false,
            on_open_change: None,
            on_close: None,
            on_select: None,
            on_select_component: None,
            on_navigate_docs: None,
            esc,
            mark: SpotlightSearchMark::new(),
            scroll: ScrollHandle::new(),
            shortcut: None,
            _subscriptions: subscriptions,
        }
    }

    /// The items to search, in place of EasyUI's own (`items`).
    pub fn items(mut self, items: impl IntoIterator<Item = SpotlightSearchItem>) -> Self {
        self.custom_items = Some(items.into_iter().collect());
        self
    }

    /// The search field's placeholder.
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Recent searches (taken and not used, as in EasyUI).
    pub fn recent_searches(mut self, searches: impl IntoIterator<Item = impl Into<SharedString>>) -> Self {
        self.recent_searches = searches.into_iter().map(Into::into).collect();
        self
    }

    /// Whether ⌘K (Ctrl+K) toggles the search and Escape closes it, wherever the focus is (`false`).
    pub fn enable_global_shortcut(mut self, enable: bool) -> Self {
        self.enable_global_shortcut = enable;
        self
    }

    /// Runs `handler` with whether the search is open, each time it opens or closes itself.
    pub fn on_open_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_open_change = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` each time the search closes itself.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` with the item picked, after its own action.
    pub fn on_select(mut self, handler: impl Fn(&SpotlightSearchItem, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` with a component's id (its slug) when one of EasyUI's component items is picked.
    pub fn on_select_component(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_select_component = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` with a docs topic when one of EasyUI's docs items is picked.
    pub fn on_navigate_docs(mut self, handler: impl Fn(Option<&str>, &mut Window, &mut App) + 'static) -> Self {
        self.on_navigate_docs = Some(Rc::new(handler));
        self
    }

    /// The recent searches given.
    pub fn recent(&self) -> &[SharedString] {
        &self.recent_searches
    }

    /// Whether the search is open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens or closes the search (`open`), running no handler. Opening empties the query and focuses the field
    /// 30ms later. Call it from a click or a key, not while drawing.
    pub fn set_open(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if open == self.open {
            return;
        }
        self.open = open;
        if open {
            self.query.update(cx, |query, cx| query.clear(cx));
            self.selected = 0;
            self.scroll.set_offset(point(px(0.), px(0.)));
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(30)).await;
                this.update_in(cx, |this, window, cx| {
                    if this.open {
                        this.query.update(cx, |input, cx| input.focus(window, cx));
                    }
                })
                .ok();
            })
            .detach();
        }
        cx.notify();
    }

    /// `handleOpen`: opens the search and runs `onOpenChange(true)`.
    fn open_from_shortcut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_open(true, window, cx);
        if let Some(handler) = self.on_open_change.clone() {
            handler(&true, window, cx);
        }
    }

    /// `handleClose`: closes the search and runs `onOpenChange(false)` and `onClose`.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        self.set_open(false, window, cx);
        if let Some(handler) = self.on_open_change.clone() {
            handler(&false, window, cx);
        }
        if let Some(handler) = self.on_close.clone() {
            handler(window, cx);
        }
    }

    fn items_list(&self) -> &[SpotlightSearchItem] {
        self.custom_items.as_deref().unwrap_or(&self.default_items)
    }

    fn filtered_len(&self, cx: &App) -> usize {
        filter(self.items_list(), self.query.read(cx).value()).len()
    }

    /// Runs the item at `index` of the results: its action, `onSelect`, then closes.
    fn pick(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = filter(self.items_list(), self.query.read(cx).value())
            .get(index)
            .map(|item| (*item).clone())
        else {
            return;
        };
        if let Some(action) = item.action.clone() {
            action(window, cx);
        }
        match &item.builtin {
            Some(Builtin::Component(id)) => {
                if let Some(handler) = self.on_select_component.clone() {
                    handler(id, window, cx);
                }
            }
            Some(Builtin::Docs(topic)) => {
                if let Some(handler) = self.on_navigate_docs.clone() {
                    handler(Some(topic), window, cx);
                }
            }
            Some(Builtin::Github) => cx.open_url(GITHUB_URL),
            None => {}
        }
        if let Some(handler) = self.on_select.clone() {
            handler(&item, window, cx);
        }
        self.close(window, cx);
    }

    fn on_query(&mut self, _: &Entity<TextInput>, event: &TextInputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            TextInputEvent::Change => {
                self.selected = 0;
                cx.notify();
            }
            TextInputEvent::Escape => self.close(window, cx),
            TextInputEvent::Down | TextInputEvent::Up => {
                let len = self.filtered_len(cx);
                if len > 0 {
                    let step = if *event == TextInputEvent::Down { 1 } else { -1 };
                    self.selected = (self.selected as isize + step).rem_euclid(len as isize) as usize;
                    cx.notify();
                }
            }
            TextInputEvent::Enter => self.pick(self.selected, window, cx),
            _ => {}
        }
    }

    /// Registers or drops the window's ⌘K listener, as `enableGlobalShortcut` says.
    fn sync_shortcut(&mut self, cx: &mut Context<Self>) {
        if !self.enable_global_shortcut {
            self.shortcut = None;
            return;
        }
        if self.shortcut.is_some() {
            return;
        }
        let this = cx.entity().downgrade();
        self.shortcut = Some(cx.intercept_keystrokes(move |event, window, cx| {
            let keystroke = &event.keystroke;
            let toggle = keystroke.modifiers.secondary(cx) && keystroke.key == "k";
            let escape = keystroke.key == "escape" && !keystroke.modifiers.modified();
            if !toggle && !escape {
                return;
            }
            this.update(cx, |this, cx| {
                if toggle {
                    if this.open {
                        this.close(window, cx);
                    } else {
                        this.open_from_shortcut(window, cx);
                    }
                    cx.stop_propagation();
                } else if this.open {
                    this.close(window, cx);
                }
            })
            .ok();
        }));
    }
}

impl Render for SpotlightSearch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_shortcut(cx);
        let theme = cx.theme().clone();
        let id = cx.entity_id().as_u64() as usize;
        let placeholder = self.placeholder.clone();
        self.query.update(cx, |query, cx| {
            if query.placeholder_text() != &placeholder {
                query.set_placeholder(placeholder, cx);
            }
            query.set_placeholder_color(theme.text_muted);
        });
        let query_text = SharedString::from(self.query.read(cx).value().to_owned());
        let wide = window.viewport_size().width >= BREAKPOINT_SM;

        let this = cx.entity().downgrade();
        let search = SpotlightSearchBar::new(("spotlight-esc-button", id), self.query.clone())
            .close_focus_handle(&self.esc)
            .on_close(move |window, cx| {
                this.update(cx, |this, cx| this.close(window, cx)).ok();
            });

        let items: Vec<SpotlightSearchItem> = filter(self.items_list(), &query_text).into_iter().cloned().collect();
        let selected = self.selected;
        let list = if items.is_empty() {
            div()
                .py_10()
                .flex()
                .justify_center()
                .tw_text_xs()
                .text_color(theme.text_muted)
                .child("No results found for ")
                .child(div().text_color(theme.text_primary).child(format!("\"{query_text}\"")))
                .into_any_element()
        } else {
            let rows = items.iter().enumerate().map(|(index, item)| {
                let key = ElementId::from((ElementId::from(("spotlight-row", id)), item.id.clone()));
                let (hover, pick) = (cx.entity().downgrade(), cx.entity().downgrade());
                SpotlightSearchRow::new(key, TruncatedText::new(item.title.clone()))
                    .selected(index == selected)
                    .mark(&self.mark)
                    .on_hover(move |hovered, _, cx| {
                        if *hovered {
                            hover
                                .update(cx, |this, cx| {
                                    if this.selected != index {
                                        this.selected = index;
                                        cx.notify();
                                    }
                                })
                                .ok();
                        }
                    })
                    .on_click(move |window, cx| {
                        pick.update(cx, |this, cx| this.pick(index, window, cx)).ok();
                    })
            });
            let list = div().flex().flex_col().gap_0p5().children(rows);
            SpotlightSearchHighlight::new(("spotlight-highlight", id), list)
                .mark(&self.mark)
                .into_any_element()
        };

        let bar_id = ElementId::from(("spotlight-scrollbar", id));
        let shown = Scrollbar::shown(&self.scroll, true);
        Dialog::new(("spotlight-search", id))
            .open(self.open)
            .on_open_change(cx.listener(|this, open: &bool, window, cx| {
                if !*open {
                    this.close(window, cx);
                }
            }))
            .placement(DialogPlacement::Top {
                top: px(if wide { 96. } else { 64. }),
                side: px(16.),
            })
            .w_full()
            .max_w(px(512.))
            .rounded(theme.rounded_2xl())
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface_raised)
            .shadow(theme.shadow_elevated.clone())
            .overflow_hidden()
            .font_family(theme.font_sans.clone())
            .line_height(relative(1.5))
            .child(div().flex_none().input_frame(&self.query, cx).child(search))
            .child(
                div()
                    .relative()
                    .child(
                        div()
                            .id(("spotlight-list", id))
                            .max_h(px(340.))
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .p_1p5()
                            // Chrome takes the scrollbar's width from the list's content.
                            .when(shown, |list| list.pr(px(6. + scrollbar::WIDTH)))
                            .child(list),
                    )
                    // The list is the panel's last box: its `overflow-hidden` cuts the bar by the corner inside its
                    // border.
                    .when(shown, |parent| {
                        parent.child(
                            Scrollbar::new(bar_id.clone(), &self.scroll, true).end_corner(theme.rounded_2xl() - px(1.)),
                        )
                    })
                    .child(scrollbar::watch_overflow(bar_id, &self.scroll, true, shown, window, cx)),
            )
    }
}

/// Where the picked row of a list is, for [`SpotlightSearchHighlight`] to measure: give the same mark to the
/// highlight ([`SpotlightSearchHighlight::mark`]) and to the rows ([`SpotlightSearchRow::mark`], or
/// [`SpotlightSearchMark::probe`] in a row of the app's own). Keep it, or make one each frame.
#[derive(Clone, Default)]
pub struct SpotlightSearchMark(Rc<Cell<Option<Bounds<Pixels>>>>);

impl SpotlightSearchMark {
    /// A mark no row has reported to.
    pub fn new() -> Self {
        Self::default()
    }

    /// What to put in the picked row, which is to be `relative` and without a border: it takes no room and draws
    /// nothing, and tells the highlight where the row is.
    pub fn probe(&self) -> impl IntoElement + use<> {
        let mark = self.0.clone();
        canvas(move |bounds, _, _| mark.set(Some(bounds)), |_, (), _, _| {})
            .absolute()
            .top_0()
            .left_0()
            .size_full()
    }
}

/// Where the highlight of a list whose rows are not all laid out (a virtualized one) is to be, as
/// [`SpotlightSearchHighlight::spot`] takes it. The distances are from the top of the list's content.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpotlightSearchSpot {
    top: Pixels,
    height: Pixels,
    inset: Pixels,
    scrolled: Pixels,
}

impl SpotlightSearchSpot {
    /// The row `top` from the top of the list's content, `height` high.
    pub fn new(top: Pixels, height: Pixels) -> Self {
        Self {
            top,
            height,
            inset: px(0.),
            scrolled: px(0.),
        }
    }

    /// The room the highlight keeps from the list's sides.
    pub fn inset(mut self, inset: Pixels) -> Self {
        self.inset = inset;
        self
    }

    /// How far the list is scrolled: the highlight moves with the rows.
    pub fn scrolled(mut self, scrolled: Pixels) -> Self {
        self.scrolled = scrolled;
        self
    }
}

/// The colors of a [`SpotlightSearchHighlight`].
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct SpotlightSearchHighlightColors {
    /// The ground.
    pub background: Hsla,
    /// The 1px border, if any.
    pub border: Option<Hsla>,
}

/// The sizes of a [`SpotlightSearchHighlight`].
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct SpotlightSearchHighlightMetrics {
    /// Its corners.
    pub radius: Pixels,
    /// How far from the list's edge [`SpotlightSearchHighlight::follow`] leaves the row it scrolls to.
    pub follow_margin: Pixels,
}

type SpotOf = Box<dyn FnOnce(&mut Window, &mut App) -> Option<SpotlightSearchSpot>>;
type Edit<T> = Box<dyn Fn(&mut T)>;

/// The one highlight of a list, drawn under the row picked. It takes the list, and finds the row by a
/// [`SpotlightSearchMark`] or is told where it is ([`SpotlightSearchHighlight::spot`]). With
/// [`SpotlightSearchHighlight::spring`] it glides from row to row, keeping its speed, as framer-motion's `layoutId`
/// does; without, it is on the picked row at once, as in EasyUI. It is where its row is as it is first drawn.
pub struct SpotlightSearchHighlight {
    id: ElementId,
    list: AnyElement,
    mark: Option<SpotlightSearchMark>,
    spot: Option<SpotOf>,
    spring: Option<Spring>,
    animated: bool,
    follow: Option<ScrollHandle>,
    colors: Option<Edit<SpotlightSearchHighlightColors>>,
    metrics: Option<Edit<SpotlightSearchHighlightMetrics>>,
}

impl SpotlightSearchHighlight {
    /// The highlight of `list`.
    pub fn new(id: impl Into<ElementId>, list: impl IntoElement) -> Self {
        Self {
            id: id.into(),
            list: list.into_any_element(),
            mark: None,
            spot: None,
            spring: None,
            animated: true,
            follow: None,
            colors: None,
            metrics: None,
        }
    }

    /// The row the mark is in.
    pub fn mark(mut self, mark: &SpotlightSearchMark) -> Self {
        self.mark = Some(mark.clone());
        self
    }

    /// Where the highlight is to be, asked once the list is laid out: for a list that lays out only the rows in view.
    /// It is taken in place of [`SpotlightSearchHighlight::mark`].
    pub fn spot(mut self, spot: impl FnOnce(&mut Window, &mut App) -> Option<SpotlightSearchSpot> + 'static) -> Self {
        self.spot = Some(Box::new(spot));
        self
    }

    /// Glides to the row picked by `spring` (framer-motion's), by the app's clock.
    pub fn spring(mut self, spring: Spring) -> Self {
        self.spring = Some(spring);
        self
    }

    /// Without it (`false`), it is on the picked row at once, whatever [`SpotlightSearchHighlight::spring`] says.
    pub fn animated(mut self, animated: bool) -> Self {
        self.animated = animated;
        self
    }

    /// Scrolls `scroll`, which the list is in, as little as brings the marked row into view. Give it in the frame a key
    /// picks another row, not while the pointer does.
    pub fn follow(mut self, scroll: &ScrollHandle) -> Self {
        self.follow = Some(scroll.clone());
        self
    }

    /// Changes the theme's colors of the highlight.
    pub fn colors(mut self, edit: impl Fn(&mut SpotlightSearchHighlightColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// Changes the sizes of the highlight.
    pub fn metrics(mut self, edit: impl Fn(&mut SpotlightSearchHighlightMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }

    fn resolved(&self, theme: &Theme) -> (SpotlightSearchHighlightColors, SpotlightSearchHighlightMetrics) {
        let mut colors = SpotlightSearchHighlightColors {
            background: theme.surface_hover,
            border: Some(theme.border_hover),
        };
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        let mut metrics = SpotlightSearchHighlightMetrics {
            radius: theme.rounded_xl(),
            follow_margin: px(4.),
        };
        if let Some(edit) = &self.metrics {
            edit(&mut metrics);
        }
        (colors, metrics)
    }
}

/// How far a list scrolled `scrolled` and showing `view` is to be scrolled for the row at `top`, `height` high, to be in
/// view, `margin` from its edge: nothing when it is in view.
fn follow_to(top: f32, height: f32, scrolled: f32, view: f32, margin: f32) -> Option<f32> {
    if top < scrolled {
        Some(top - margin)
    } else if top + height > scrolled + view {
        Some(top + height - view + margin)
    } else {
        None
    }
}

impl Element for SpotlightSearchHighlight {
    type RequestLayoutState = ();
    type PrepaintState = Option<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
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
    ) -> (LayoutId, ()) {
        (self.list.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        if let Some(mark) = &self.mark {
            mark.0.set(None);
        }
        self.list.prepaint(window, cx);
        let (colors, metrics) = self.resolved(cx.theme());

        // The row's left and width in the list, its top and height in the list's content, and the scroll.
        let (x, width, top, height, scrolled) = match self.spot.take() {
            Some(spot) => {
                let spot = spot(window, cx)?;
                let width = bounds.size.width - spot.inset * 2.;
                (spot.inset, width, spot.top, spot.height, spot.scrolled)
            }
            None => {
                let row = self.mark.as_ref()?.0.get()?;
                let (x, y) = (row.left() - bounds.left(), row.top() - bounds.top());
                (x, row.size.width, y, row.size.height, px(0.))
            }
        };
        if let (Some(scroll), Some(_)) = (&self.follow, &self.mark)
            && let Some(to) = follow_to(
                f32::from(top),
                f32::from(height),
                -f32::from(scroll.offset().y),
                f32::from(scroll.bounds().size.height),
                f32::from(metrics.follow_margin),
            )
        {
            let most = f32::from(scroll.max_offset().y);
            scroll.set_offset(point(px(0.), px(-to.clamp(0., most))));
            window.refresh();
        }
        let (mut top, mut height) = (f32::from(top), f32::from(height));
        if let Some(spring) = self.spring.filter(|_| self.animated) {
            let now = cx.background_executor().now();
            let glide = |window: &mut Window, cx: &mut App, name: &'static str, to: f32| {
                motion::animate_at(window, cx, name, (to, to), spring, now)
            };
            top = glide(window, cx, "top", top);
            height = glide(window, cx, "height", height);
        }

        let mut pill = div()
            .w(width)
            .h(px(height))
            .rounded(metrics.radius)
            .bg(colors.background)
            .when_some(colors.border, |pill, border| pill.border_1().border_color(border))
            .debug_selector(|| "spotlight-search-highlight".into())
            .into_any_element();
        pill.layout_as_root(
            size(AvailableSpace::Definite(width), AvailableSpace::Definite(px(height))),
            window,
            cx,
        );
        let origin = point(bounds.left() + x, bounds.top() + px(top) - scrolled);
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            pill.prepaint_at(origin, window, cx)
        });
        Some(pill)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        pill: &mut Option<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(pill) = pill {
            window.with_content_mask(Some(ContentMask { bounds }), |window| pill.paint(window, cx));
        }
        self.list.paint(window, cx);
    }
}

/// The colors of a [`SpotlightSearchRow`].
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct SpotlightSearchRowColors {
    /// The title.
    pub title: Hsla,
    /// The title of the row picked, or under the pointer.
    pub title_selected: Hsla,
    /// The second line.
    pub description: Hsla,
}

/// The sizes of a [`SpotlightSearchRow`].
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct SpotlightSearchRowMetrics {
    /// The room at the row's sides.
    pub padding_x: Pixels,
    /// The room over and under its text.
    pub padding_y: Pixels,
    /// The room between the icon, the text and what is at the end.
    pub gap: Pixels,
    /// The width and height of the box the icon is centered in.
    pub leading_size: Pixels,
    /// The opacity of the icon and the text of a row that cannot be used.
    pub disabled_opacity: f32,
    /// The title's weight.
    pub title_weight: FontWeight,
}

type RunHandler = Box<dyn Fn(&mut Window, &mut App) + 'static>;
type HoverHandler = Box<dyn Fn(&bool, &mut Window, &mut App) + 'static>;

/// A row of a search: an icon, a title with a second line under it, and something at the end (the keys of its
/// shortcut). The text is Tailwind's `text-sm`, the second line `text-xs`, each cut with "…" where it does not fit.
/// It draws no ground of its own: that is [`SpotlightSearchHighlight`]'s.
#[derive(IntoElement)]
pub struct SpotlightSearchRow {
    id: ElementId,
    title: AnyElement,
    leading: Option<AnyElement>,
    description: Option<AnyElement>,
    trailing: Option<AnyElement>,
    selected: bool,
    disabled: bool,
    mark: Option<SpotlightSearchMark>,
    on_click: Option<RunHandler>,
    on_hover: Option<HoverHandler>,
    colors: Option<Edit<SpotlightSearchRowColors>>,
    metrics: Option<Edit<SpotlightSearchRowMetrics>>,
}

impl SpotlightSearchRow {
    /// A row titled `title` (a text, or an element of the app's own). `id` tells it apart from the other rows.
    pub fn new(id: impl Into<ElementId>, title: impl IntoElement) -> Self {
        Self {
            id: id.into(),
            title: title.into_any_element(),
            leading: None,
            description: None,
            trailing: None,
            selected: false,
            disabled: false,
            mark: None,
            on_click: None,
            on_hover: None,
            colors: None,
            metrics: None,
        }
    }

    /// What is before the text, in a box of [`SpotlightSearchRowMetrics::leading_size`].
    pub fn leading(mut self, leading: impl IntoElement) -> Self {
        self.leading = Some(leading.into_any_element());
        self
    }

    /// The second line, such as what the row does, or why it cannot be used.
    pub fn description(mut self, description: impl IntoElement) -> Self {
        self.description = Some(description.into_any_element());
        self
    }

    /// What is at the row's end, such as [`SpotlightSearchKeys`].
    pub fn trailing(mut self, trailing: impl IntoElement) -> Self {
        self.trailing = Some(trailing.into_any_element());
        self
    }

    /// Whether this is the row picked.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// A row that cannot be used now: its icon and text are faint, and it cannot be clicked. It can still be picked.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Tells the highlight where this row is while it is [`SpotlightSearchRow::selected`].
    pub fn mark(mut self, mark: &SpotlightSearchMark) -> Self {
        self.mark = Some(mark.clone());
        self
    }

    /// Runs `handler` when the row is clicked.
    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    /// Runs `handler` as the pointer comes on the row and as it leaves.
    pub fn on_hover(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Some(Box::new(handler));
        self
    }

    /// Changes the theme's colors of the row.
    pub fn colors(mut self, edit: impl Fn(&mut SpotlightSearchRowColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// Changes the sizes of the row.
    pub fn metrics(mut self, edit: impl Fn(&mut SpotlightSearchRowMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }
}

impl RenderOnce for SpotlightSearchRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let mut colors = SpotlightSearchRowColors {
            title: theme.text_secondary,
            title_selected: theme.text_primary,
            description: theme.text_muted,
        };
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        let mut metrics = SpotlightSearchRowMetrics {
            padding_x: px(14.),
            padding_y: px(10.),
            gap: px(12.),
            leading_size: px(20.),
            disabled_opacity: 0.5,
            title_weight: FontWeight::MEDIUM,
        };
        if let Some(edit) = &self.metrics {
            edit(&mut metrics);
        }
        let lit = motion::animate(
            window,
            cx,
            child_id(&self.id, "lit"),
            if self.selected { 1. } else { 0. },
            Tween::TAILWIND,
        );
        let selected = self.selected;
        let text = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(div().truncate().font_weight(metrics.title_weight).child(self.title))
            .when_some(self.description, |text, description| {
                text.child(
                    div()
                        .truncate()
                        .tw_text_xs()
                        .text_color(colors.description)
                        .child(description),
                )
            });
        div()
            .id(self.id)
            .relative()
            .w_full()
            .flex()
            .items_center()
            .gap(metrics.gap)
            .px(metrics.padding_x)
            .py(metrics.padding_y)
            .tw_text_sm()
            .text_color(motion::mix_css(colors.title, colors.title_selected, lit))
            .when(!selected, |row| {
                row.hover(move |row| row.text_color(colors.title_selected))
            })
            .when_some(self.on_hover, |row, handler| row.on_hover(handler))
            .when_some(self.on_click.filter(|_| !self.disabled), |row, handler| {
                row.on_click(move |_, window, cx| handler(window, cx))
            })
            .when(!self.disabled, |row| row.cursor_pointer())
            .when_some(self.mark.filter(|_| selected), |row, mark| row.child(mark.probe()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(metrics.gap)
                    .when(self.disabled, |inner| inner.opacity(metrics.disabled_opacity))
                    .when_some(self.leading, |inner, leading| {
                        inner.child(
                            div()
                                .size(metrics.leading_size)
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(leading),
                        )
                    })
                    .child(text),
            )
            .when_some(self.trailing, |row, trailing| {
                row.child(div().flex_none().child(trailing))
            })
    }
}

/// The colors of a [`SpotlightSearchHeading`].
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct SpotlightSearchHeadingColors {
    /// The label and what is at the end.
    pub text: Hsla,
}

/// The sizes of a [`SpotlightSearchHeading`].
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct SpotlightSearchHeadingMetrics {
    /// The room at its sides.
    pub padding_x: Pixels,
    /// The room over its line.
    pub padding_top: Pixels,
    /// The room under its line.
    pub padding_bottom: Pixels,
    /// The room between the icon, the label and what is at the end.
    pub gap: Pixels,
    /// The label's weight.
    pub weight: FontWeight,
}

/// The heading over a group of rows, in Tailwind's `text-xs`.
#[derive(IntoElement)]
pub struct SpotlightSearchHeading {
    label: AnyElement,
    leading: Option<AnyElement>,
    trailing: Option<AnyElement>,
    colors: Option<Edit<SpotlightSearchHeadingColors>>,
    metrics: Option<Edit<SpotlightSearchHeadingMetrics>>,
}

impl SpotlightSearchHeading {
    /// A heading that says `label`.
    pub fn new(label: impl IntoElement) -> Self {
        Self {
            label: label.into_any_element(),
            leading: None,
            trailing: None,
            colors: None,
            metrics: None,
        }
    }

    /// What is before the label, such as an icon.
    pub fn leading(mut self, leading: impl IntoElement) -> Self {
        self.leading = Some(leading.into_any_element());
        self
    }

    /// What is at the heading's end.
    pub fn trailing(mut self, trailing: impl IntoElement) -> Self {
        self.trailing = Some(trailing.into_any_element());
        self
    }

    /// Changes the theme's colors of the heading.
    pub fn colors(mut self, edit: impl Fn(&mut SpotlightSearchHeadingColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// Changes the sizes of the heading.
    pub fn metrics(mut self, edit: impl Fn(&mut SpotlightSearchHeadingMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }
}

impl RenderOnce for SpotlightSearchHeading {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut colors = SpotlightSearchHeadingColors {
            text: cx.theme().text_muted,
        };
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        let mut metrics = SpotlightSearchHeadingMetrics {
            padding_x: px(10.),
            padding_top: px(8.),
            padding_bottom: px(4.),
            gap: px(6.),
            weight: FontWeight::MEDIUM,
        };
        if let Some(edit) = &self.metrics {
            edit(&mut metrics);
        }
        div()
            .px(metrics.padding_x)
            .pt(metrics.padding_top)
            .pb(metrics.padding_bottom)
            .flex()
            .items_center()
            .gap(metrics.gap)
            .tw_text_xs()
            .font_weight(metrics.weight)
            .text_color(colors.text)
            .children(self.leading)
            .child(div().min_w_0().truncate().child(self.label))
            .when_some(self.trailing, |heading, trailing| {
                heading.child(div().ml_auto().flex_none().child(trailing))
            })
    }
}

/// The colors of a [`SpotlightSearchKeys`].
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct SpotlightSearchKeysColors {
    /// A chip's ground.
    pub background: Hsla,
    /// A chip's border.
    pub border: Hsla,
    /// A chip's text.
    pub text: Hsla,
}

/// The keys of a shortcut, each a chip of its own, with what they do after them when [`SpotlightSearchKeys::label`]
/// says it (the line of keys under a search's list). The label takes the text style around it.
#[derive(IntoElement)]
pub struct SpotlightSearchKeys {
    keys: Vec<SharedString>,
    label: Option<AnyElement>,
    colors: Option<Edit<SpotlightSearchKeysColors>>,
}

impl SpotlightSearchKeys {
    /// The chips of `keys`.
    pub fn new(keys: impl IntoIterator<Item = impl Into<SharedString>>) -> Self {
        Self {
            keys: keys.into_iter().map(Into::into).collect(),
            label: None,
            colors: None,
        }
    }

    /// What the keys do.
    pub fn label(mut self, label: impl IntoElement) -> Self {
        self.label = Some(label.into_any_element());
        self
    }

    /// Changes the theme's colors of the chips.
    pub fn colors(mut self, edit: impl Fn(&mut SpotlightSearchKeysColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }
}

impl RenderOnce for SpotlightSearchKeys {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let mut colors = SpotlightSearchKeysColors {
            background: theme.bg,
            border: theme.border,
            text: theme.text_muted,
        };
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        let chips = div()
            .flex_none()
            .flex()
            .items_center()
            .gap_1()
            .children(self.keys.into_iter().map(|key| {
                div()
                    .h(px(20.))
                    .min_w(px(20.))
                    .px_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.background)
                    .text_size(px(11.))
                    .line_height(px(11.))
                    .text_color(colors.text)
                    .child(key)
            }));
        match self.label {
            Some(label) => div().flex().items_center().gap(px(6.)).child(chips).child(label),
            None => chips,
        }
    }
}

/// The colors of a [`SpotlightSearchBar`].
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct SpotlightSearchBarColors {
    /// The magnifier.
    pub icon: Hsla,
    /// The line under the bar.
    pub border: Hsla,
    /// The close button's ground, if any.
    pub close_background: Option<Hsla>,
    /// The close button's border.
    pub close_border: Hsla,
    /// The close button's text.
    pub close_text: Hsla,
    /// The close button's text under the pointer.
    pub close_text_hover: Hsla,
}

/// The sizes of a [`SpotlightSearchBar`].
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct SpotlightSearchBarMetrics {
    /// The room over and under the field.
    pub padding_y: Pixels,
    /// The height of the box the field is centered in, if it is to have one.
    pub field_height: Option<Pixels>,
    /// Whether the close button is in the theme's monospace font.
    pub close_mono: bool,
    /// Whether the pointer is a hand over the close button.
    pub close_pointer: bool,
}

/// The row a search's field is in: a magnifier, the field, and the button that closes the search, with a line under
/// them. The field is the app's: its text, keys and focus stay with the app.
#[derive(IntoElement)]
pub struct SpotlightSearchBar {
    id: ElementId,
    field: AnyElement,
    close_label: SharedString,
    close_focus: Option<FocusHandle>,
    on_close: Option<ActionHandler>,
    colors: Option<Edit<SpotlightSearchBarColors>>,
    metrics: Option<Edit<SpotlightSearchBarMetrics>>,
}

impl SpotlightSearchBar {
    /// The bar around `field`, its close button saying `ESC`. `id` is the button's.
    pub fn new(id: impl Into<ElementId>, field: impl IntoElement) -> Self {
        Self {
            id: id.into(),
            field: field.into_any_element(),
            close_label: "ESC".into(),
            close_focus: None,
            on_close: None,
            colors: None,
            metrics: None,
        }
    }

    /// What the close button says.
    pub fn close_label(mut self, label: impl Into<SharedString>) -> Self {
        self.close_label = label.into();
        self
    }

    /// The focus handle of the close button, which then shows the ring of the keyboard's focus. Without one, the
    /// button takes no focus.
    pub fn close_focus_handle(mut self, handle: &FocusHandle) -> Self {
        self.close_focus = Some(handle.clone());
        self
    }

    /// Runs `handler` when the close button is clicked.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }

    /// Changes the theme's colors of the bar.
    pub fn colors(mut self, edit: impl Fn(&mut SpotlightSearchBarColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// Changes the sizes of the bar.
    pub fn metrics(mut self, edit: impl Fn(&mut SpotlightSearchBarMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }
}

impl RenderOnce for SpotlightSearchBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let mut colors = SpotlightSearchBarColors {
            icon: theme.text_subtle,
            border: theme.border,
            close_background: Some(theme.surface),
            close_border: theme.border,
            close_text: theme.text_muted,
            close_text_hover: theme.text_primary,
        };
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        let mut metrics = SpotlightSearchBarMetrics {
            padding_y: px(12.),
            field_height: None,
            close_mono: true,
            close_pointer: true,
        };
        if let Some(edit) = &self.metrics {
            edit(&mut metrics);
        }

        let focus = self.close_focus;
        let ring = focus.as_ref().is_some_and(|focus| is_focus_visible(focus, window, cx));
        let hovered = window.use_keyed_state(child_id(&self.id, "hovered"), cx, |_, _| false);
        let lit = motion::animate(
            window,
            cx,
            child_id(&self.id, "lit"),
            if *hovered.read(cx) { 1. } else { 0. },
            Tween::TAILWIND,
        );
        let on_close = self.on_close;
        let close = div()
            .id(self.id)
            .debug_selector(|| "spotlight-search-close".into())
            .when_some(focus.as_ref(), |button, focus| button.track_focus(focus))
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .px_1p5()
            .py_0p5()
            .rounded(theme.rounded())
            .border_1()
            .border_color(colors.close_border)
            .when_some(colors.close_background, |button, ground| button.bg(ground))
            .when(metrics.close_mono, |button| button.font_family(theme.font_mono.clone()))
            .text_size(px(10.))
            .line_height(px(15.))
            .text_color(motion::mix_css(colors.close_text, colors.close_text_hover, lit))
            .when(metrics.close_pointer, |button| button.cursor_pointer())
            .on_hover(move |over, _, cx| {
                hovered.update(cx, |hovered, cx| {
                    *hovered = *over;
                    cx.notify();
                })
            })
            .on_click(move |event: &ClickEvent, window, cx| {
                let accepted = focus.as_ref().is_none_or(|focus| accepts_click(focus, event, cx));
                if accepted && let Some(on_close) = &on_close {
                    on_close(window, cx);
                }
            })
            .child(self.close_label)
            // `.focus-ring:focus-visible`.
            .when(ring, |button| {
                button.child(outline_with_border(theme.rounded(), 1., 1., 1., theme.accent_ring))
            });

        div()
            .flex_none()
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .py(metrics.padding_y)
            .border_b_1()
            .border_color(colors.border)
            .child(Icon::new(IconName::Search).size(px(16.)).color(colors.icon))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when_some(metrics.field_height, |field, height| {
                        field.h(height).flex().items_center()
                    })
                    .text_size(px(16.))
                    .text_color(theme.text_primary)
                    .child(self.field),
            )
            .child(close)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A blank query lists the first items, a query at most twenty: both easy to break unseen.
    #[test]
    fn a_blank_query_lists_the_first_twenty_and_a_query_filters_up_to_twenty() {
        let items = default_items();
        let first: Vec<_> = filter(&items, "   ").iter().map(|item| item.id.clone()).collect();
        assert_eq!(first.len(), MAX_RESULTS);
        assert_eq!(first[0], "comp-activity-feed");
        assert_eq!(filter(&items, "documentation").len(), 4);
        assert_eq!(filter(&items, "COMPONENTS").len(), MAX_RESULTS);
        assert!(filter(&items, "zzzz").is_empty());
    }

    // The view's clicks go through its parts' handlers.
    #[gpui::test]
    fn a_click_on_the_view_s_row_picks_it_and_one_on_its_button_closes(cx: &mut gpui::TestAppContext) {
        let ran = Rc::new(std::cell::RefCell::new(Vec::new()));
        let (search, mut cx) = cx.add_window_view({
            let ran = ran.clone();
            move |window, cx| {
                let (picked, closed) = (ran.clone(), ran.clone());
                SpotlightSearch::new(window, cx)
                    .items([SpotlightSearchItem::new("new", "New file", "Actions")])
                    .on_select(move |item, _, _| picked.borrow_mut().push(item.id().to_string()))
                    .on_close(move |_, _| closed.borrow_mut().push("closed".into()))
            }
        });
        let cx = &mut cx;
        for at in ["spotlight-search-highlight", "spotlight-search-close"] {
            cx.update(|window, cx| search.update(cx, |search, cx| search.set_open(true, window, cx)));
            cx.run_until_parked_with_frame();
            let center = cx.debug_bounds(at).expect("drawn").center();
            cx.simulate_click(center, gpui::Modifiers::none());
            assert!(!search.read_with(cx, |search, _| search.is_open()));
        }
        assert_eq!(*ran.borrow(), ["new", "closed", "closed"]);
    }

    #[test]
    fn following_scrolls_only_for_a_row_out_of_view() {
        assert_eq!(follow_to(100., 40., 50., 200., 4.), None);
        assert_eq!(follow_to(30., 40., 50., 200., 4.), Some(26.));
        assert_eq!(follow_to(230., 40., 50., 200., 4.), Some(74.));
    }

    // Where the highlight is while it glides, and which rows a click runs, do not show in a still picture.
    #[gpui::test]
    fn the_highlight_glides_to_the_picked_row_and_a_row_that_cannot_be_used_runs_nothing(
        cx: &mut gpui::TestAppContext,
    ) {
        let picked = Rc::new(Cell::new(0));
        let glides = Rc::new(Cell::new(true));
        let ran = Rc::new(std::cell::RefCell::new(Vec::new()));
        let (holder, mut cx) = cx.add_window_view({
            let (picked, glides, ran) = (picked.clone(), glides.clone(), ran.clone());
            move |_, _| crate::focus::Holder {
                draw: Rc::new(move || {
                    let mark = SpotlightSearchMark::new();
                    let rows = ["a", "b", "c"].into_iter().enumerate().map(|(index, title)| {
                        let ran = ran.clone();
                        div().debug_selector(move || format!("row-{title}")).child(
                            SpotlightSearchRow::new(("row", index), title)
                                .selected(index == picked.get())
                                .disabled(title == "b")
                                .mark(&mark)
                                .on_click(move |_, _| ran.borrow_mut().push(title)),
                        )
                    });
                    div()
                        .w(px(300.))
                        .child(
                            SpotlightSearchHighlight::new("highlight", div().flex().flex_col().children(rows))
                                .mark(&mark)
                                .spring(Spring::new(520., 40., 0.6))
                                .animated(glides.get()),
                        )
                        .into_any_element()
                }),
                keys: Default::default(),
            }
        });
        let cx = &mut cx;
        cx.run_until_parked_with_frame();
        let redraw = |cx: &mut gpui::VisualTestContext| {
            holder.update(cx, |_, cx| cx.notify());
            cx.run_until_parked_with_frame();
        };
        let row = |cx: &mut gpui::VisualTestContext, at: &'static str| cx.debug_bounds(at).expect("a row");
        let highlight =
            |cx: &mut gpui::VisualTestContext| cx.debug_bounds("spotlight-search-highlight").expect("painted");

        let (a, c) = (row(cx, "row-a"), row(cx, "row-c"));
        assert_eq!(highlight(cx), a);
        picked.set(2);
        redraw(cx);
        cx.background_executor().advance_clock(Duration::from_millis(60));
        redraw(cx);
        let top = highlight(cx).top();
        assert!(a.top() < top && top < c.top(), "on its way: {top:?}");
        cx.background_executor().advance_clock(Duration::from_secs(2));
        redraw(cx);
        assert_eq!(highlight(cx), c);

        glides.set(false);
        picked.set(0);
        redraw(cx);
        assert_eq!(highlight(cx), a);

        for at in ["row-a", "row-b", "row-c"] {
            let center = row(cx, at).center();
            cx.simulate_click(center, gpui::Modifiers::none());
        }
        assert_eq!(*ran.borrow(), ["a", "c"]);
    }
}
