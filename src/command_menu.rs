//! EasyUI's Command Menu (<https://easyui.site/components/command-menu>): a keyboard-first palette over the window
//! that lists EasyUI's components, docs and actions, filters them as you type, and moves its selection with ↑ and ↓.
//!
//! It is a view, as its search field is a [`TextInput`]. Open it with [`CommandMenu::set_open`]; it closes itself
//! when it asks to close (Escape, ⌘K, a press on the backdrop, a command run) and then runs [`CommandMenu::on_close`]:
//!
//! ```no_run
//! use egpui::CommandMenu;
//! use gpui::{Context, Entity, Window, div, prelude::*};
//!
//! struct Page {
//!     menu: Entity<CommandMenu>,
//! }
//!
//! impl Page {
//!     fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
//!         let menu = cx.new(|cx| {
//!             CommandMenu::new(window, cx)
//!                 .on_select_component(|id, _, _| println!("open {id}"))
//!                 .on_close(|_, _| println!("closed"))
//!         });
//!         Self { menu }
//!     }
//! }
//!
//! impl Render for Page {
//!     fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
//!         let menu = self.menu.clone();
//!         div()
//!             .child(div().id("open").child("Open").on_click(move |_, window, cx| {
//!                 menu.update(cx, |menu, cx| menu.set_open(true, window, cx));
//!             }))
//!             .child(self.menu.clone())
//!     }
//! }
//! ```
//!
//! # EasyUI との違い
//!
//! - `isOpen` is [`CommandMenu::set_open`]. When the menu asks to close, it closes itself before it runs `onClose`
//!   ([`CommandMenu::on_close`]): GPUI does not let the parent change the menu from inside the menu's own call.
//! - The window's `keydown` listener (⌘K, Escape, ↑, ↓, Enter) is the search field's [`TextInputEvent`]s and a key
//!   handler on the panel; Escape is the [`Dialog`]'s. They work while the focus is in the panel, where it stays
//!   while the menu is open.
//! - The search field takes the focus the frame after the menu opens (`autoFocus`), once the [`Dialog`] has moved
//!   the focus to its panel. Tab from it goes to the [`Dialog`], which keeps the focus inside the panel.
//! - `GithubIcon` is drawn from its SVG path in a `canvas` (GPUI's `svg` draws only files of the asset source).
//! - The `role`, `aria-*` and `id` attributes are left out: EGPUI fills no accessibility tree. The dialog's differences
//!   are [`Dialog`]'s (no backdrop blur).
//! - As in EasyUI, the query and the selection stay when the menu closes and opens again, and the list does not
//!   scroll to the selected row as ↑ and ↓ move it.

use std::rc::Rc;

use gpui::{
    App, ClipboardItem, Context, Entity, FontWeight, Hsla, IntoElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, SharedString, Styled, Subscription, Window, div, point, prelude::*, px, relative, rgb,
};

use crate::catalog;
use crate::dialog::{Dialog, DialogPlacement};
use crate::focus::outline;
use crate::icon::{Icon, IconName};
use crate::motion;
use crate::motion::Tween;
use crate::path_icon::PathIcon;
use crate::scrollbar::{self, Scrollbar};
use crate::tailwind::{BREAKPOINT_SM, TailwindText};
use crate::text_input::{InputFrame, TextInput, TextInputEvent};
use crate::theme::{ActiveTheme, shadow};

/// `GITHUB_URL` of EasyUI's `src/lib/constants.ts`.
pub(crate) const GITHUB_URL: &str = "https://github.com/Surajmaurya1/easyui";

/// `GithubIcon`'s paths (`src/components/icons/GithubIcon.tsx`), stroked 2 wide.
pub(crate) const GITHUB_ICON: &[&str] = &[
    "M15 22v-4a4.8 4.8 0 0 0-1-3.5c3 0 6-2 6-5.5.08-1.25-.27-2.48-1-3.5.28-1.15.28-2.35 0-3.5 0 0-1 0-3 1.5-2.64-.5-5.36-.5-8 0C6 2 5 2 5 2c-.3 1.15-.3 2.35 0 3.5A5.403 5.403 0 0 0 4 9c0 3.5 3 5.5 6 5.5-.39.49-.68 1.05-.85 1.65-.17.6-.22 1.23-.15 1.85v4",
    "M9 18c-4.51 2-5-2-7-2",
];

/// The command the CLI entry copies.
const CLI_ADD_COMMAND: &str = "npx shadcn@latest add Surajmaurya1/easyui/magnetic-button";

type Handler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;
type ComponentHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App) + 'static>;
type DocsHandler = Rc<dyn Fn(Option<&str>, &mut Window, &mut App) + 'static>;

/// What a command does when run.
#[derive(Clone, Debug, PartialEq)]
enum Action {
    /// `onSelectComponent(id)`.
    Component(SharedString),
    /// `onNavigateDocs(topicId)`.
    Docs(&'static str),
    /// Copies [`CLI_ADD_COMMAND`].
    CopyCli,
    /// Opens [`GITHUB_URL`].
    Github,
}

/// The icon before a command's title.
#[derive(Clone, Copy, Debug, PartialEq)]
enum CommandIcon {
    /// A Lucide icon in `text-text-secondary`.
    Lucide(IconName),
    /// A Lucide icon in `#ECECEC` (the docs' icons).
    Docs(IconName),
    /// `GithubIcon` in `text-text-secondary`.
    Github,
}

/// A row of the menu (EasyUI's `CommandItem`).
#[derive(Clone, Debug)]
struct Command {
    id: SharedString,
    title: SharedString,
    category: &'static str,
    icon: CommandIcon,
    shortcut: &'static str,
    action: Action,
}

impl Command {
    /// Whether the query finds the command: in its title or its category, ignoring case.
    fn matches(&self, query: &str) -> bool {
        let query = query.to_lowercase();
        self.title.to_lowercase().contains(&query) || self.category.to_lowercase().contains(&query)
    }
}

/// EasyUI's commands: the catalog's components, the docs, then the actions.
fn commands() -> Vec<Command> {
    let components = catalog::entries().map(|entry| Command {
        id: entry.id.into(),
        title: entry.name.into(),
        category: "Components",
        icon: CommandIcon::Lucide(if entry.motion {
            IconName::Sparkles
        } else {
            IconName::PanelsTopLeft
        }),
        shortcut: "C",
        action: Action::Component(entry.id.into()),
    });
    let docs = [
        (
            "doc-intro",
            "Docs: Introduction & Vision",
            IconName::BookOpen,
            "introduction",
        ),
        (
            "doc-quickstart",
            "Docs: Quick Start & shadcn CLI",
            IconName::Terminal,
            "quick-start",
        ),
        (
            "doc-architecture",
            "Docs: Automatic Structure & Registry Engine",
            IconName::Cpu,
            "architecture",
        ),
        (
            "doc-collaboration",
            "Docs: How to Collaborate & Add Components",
            IconName::GitPullRequest,
            "collaboration",
        ),
    ]
    .into_iter()
    .map(|(id, title, icon, topic)| Command {
        id: id.into(),
        title: title.into(),
        category: "Documentation",
        icon: CommandIcon::Docs(icon),
        shortcut: "D",
        action: Action::Docs(topic),
    });
    let actions = [
        Command {
            id: "cli-add".into(),
            title: "Copy CLI Add Command".into(),
            category: "Actions",
            icon: CommandIcon::Lucide(IconName::Terminal),
            shortcut: "⌘C",
            action: Action::CopyCli,
        },
        Command {
            id: "github-repo".into(),
            title: "View GitHub Repository".into(),
            category: "Navigation",
            icon: CommandIcon::Github,
            shortcut: "G",
            action: Action::Github,
        },
    ];
    components.chain(docs).chain(actions).collect()
}

/// The palette. See the [module](self).
pub struct CommandMenu {
    open: bool,
    query: Entity<TextInput>,
    selected: usize,
    commands: Vec<Command>,
    /// Whether the search field is to take the focus once the dialog has given its panel the focus.
    focus_query: bool,
    on_close: Option<Handler>,
    on_select_component: Option<ComponentHandler>,
    on_navigate_docs: Option<DocsHandler>,
    scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl CommandMenu {
    /// A closed menu.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Tab goes on to the dialog, which keeps the focus inside it.
        let query = cx.new(|cx| {
            TextInput::new(window, cx)
                .placeholder("Type a command or search components, docs...")
                .tab_navigation(false)
        });
        let subscriptions = vec![cx.subscribe_in(&query, window, Self::on_query)];
        Self {
            open: false,
            query,
            selected: 0,
            commands: commands(),
            focus_query: false,
            on_close: None,
            on_select_component: None,
            on_navigate_docs: None,
            scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }

    /// Runs `handler` after the menu has closed itself (`onClose`).
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` with a component's id (its slug) when its row is run (`onSelectComponent`).
    pub fn on_select_component(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_select_component = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` with a docs topic (`introduction`, `quick-start`, `architecture`, `collaboration`) when a docs
    /// row is run (`onNavigateDocs`).
    pub fn on_navigate_docs(mut self, handler: impl Fn(Option<&str>, &mut Window, &mut App) + 'static) -> Self {
        self.on_navigate_docs = Some(Rc::new(handler));
        self
    }

    /// Whether the menu is open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens or closes the menu (`isOpen`), running no handler. Call it from a click or a key, not while drawing.
    pub fn set_open(&mut self, open: bool, _: &mut Window, cx: &mut Context<Self>) {
        if open == self.open {
            return;
        }
        self.open = open;
        self.focus_query = open;
        if open {
            self.scroll.set_offset(point(px(0.), px(0.)));
        }
        cx.notify();
    }

    /// Closes the menu and runs `onClose`.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        self.set_open(false, window, cx);
        if let Some(on_close) = self.on_close.clone() {
            on_close(window, cx);
        }
    }

    /// The commands the query finds.
    fn filtered(&self, cx: &App) -> Vec<Command> {
        let query = self.query.read(cx).value();
        self.commands
            .iter()
            .filter(|command| command.matches(query))
            .cloned()
            .collect()
    }

    /// Moves the selection `step` rows, round the ends.
    fn step(&mut self, step: isize, cx: &mut Context<Self>) {
        let len = self.filtered(cx).len().max(1) as isize;
        self.selected = (self.selected as isize + step).rem_euclid(len) as usize;
        cx.notify();
    }

    /// Runs the command at `index` of the filtered list (`onSelect`), which closes the menu.
    fn run(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(command) = self.filtered(cx).into_iter().nth(index) else {
            return;
        };
        match &command.action {
            Action::Component(id) => {
                if let Some(handler) = self.on_select_component.clone() {
                    handler(id, window, cx);
                }
            }
            Action::Docs(topic) => {
                if let Some(handler) = self.on_navigate_docs.clone() {
                    handler(Some(topic), window, cx);
                }
            }
            Action::CopyCli => cx.write_clipboard(
                gpui::ClipboardKind::Standard,
                ClipboardItem::new_string(CLI_ADD_COMMAND.to_owned()),
            ),
            Action::Github => cx.open_url(GITHUB_URL),
        }
        self.close(window, cx);
    }

    fn on_query(&mut self, _: &Entity<TextInput>, event: &TextInputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            TextInputEvent::Change => {
                self.selected = 0;
                cx.notify();
            }
            TextInputEvent::Down => self.step(1, cx),
            TextInputEvent::Up => self.step(-1, cx),
            TextInputEvent::Enter => self.run(self.selected, window, cx),
            _ => {}
        }
    }

    /// The window's `keydown` listener, for the keys the search field does not send as events: ⌘K (Ctrl+K), and ↑,
    /// ↓ and Enter while the focus is elsewhere in the panel. Escape is the dialog's.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.modifiers.secondary(cx) && keystroke.key == "k" {
            self.close(window, cx);
            cx.stop_propagation();
            return;
        }
        if self.query.read(cx).is_focused(window) || keystroke.modifiers.modified() {
            return;
        }
        match keystroke.key.as_str() {
            "down" => self.step(1, cx),
            "up" => self.step(-1, cx),
            "enter" => self.run(self.selected, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

/// `text-[10px] font-mono px-1.5 py-0.5 rounded border border-border`: the ESC and shortcut badges.
fn badge(text: impl Into<SharedString>, ground: Hsla, color: Hsla, cx: &App) -> gpui::Div {
    let theme = cx.theme();
    div()
        .flex_none()
        .px_1p5()
        .py_0p5()
        .rounded(theme.rounded())
        .border_1()
        .border_color(theme.border)
        .bg(ground)
        .font_family(theme.font_mono.clone())
        .text_size(px(10.))
        .text_color(color)
        .child(text.into())
}

impl Render for CommandMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = cx.entity_id().as_u64() as usize;
        if self.open && self.focus_query {
            self.focus_query = false;
            let query = self.query.clone();
            window.on_next_frame(move |window, cx| query.update(cx, |input, cx| input.focus(window, cx)));
            window.request_animation_frame();
        }
        self.query
            .update(cx, |query, _| query.set_placeholder_color(rgb(0x6b6b6b)));

        let filtered = self.filtered(cx);
        let selected = self.selected;
        let query_text = SharedString::from(self.query.read(cx).value().to_owned());
        let query_focused = self.query.read(cx).is_focused(window);
        let wide = window.viewport_size().width >= BREAKPOINT_SM;

        let search = div()
            .flex()
            .items_center()
            .px_4()
            .py_3()
            .border_b_1()
            .border_color(theme.border)
            .input_frame(&self.query, cx)
            .child(
                div()
                    .mr_2p5()
                    .child(Icon::new(IconName::Search).size(px(16.)).color(theme.text_subtle)),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(16.))
                    .text_color(theme.text_primary)
                    .child(self.query.clone())
                    // `focus-visible:ring-2 focus-visible:ring-[var(--indicator-active)]`.
                    .when(query_focused, |field| {
                        field.child(outline(px(0.), 2., 0., theme.indicator_active))
                    }),
            )
            .child(badge("ESC", theme.surface, theme.text_subtle, cx));

        let results = if filtered.is_empty() {
            div()
                .py_8()
                .text_center()
                .tw_text_xs()
                .text_color(theme.text_subtle)
                .child(format!("No commands or documentation matching \"{query_text}\""))
                .into_any_element()
        } else {
            let rows = filtered.iter().enumerate().map(|(index, command)| {
                let is_selected = index == selected;
                // `transition-colors`: the ground and the text move to the selected row's.
                let lit = motion::animate(
                    window,
                    cx,
                    (gpui::ElementId::from(("command-menu-row", id)), command.id.clone()),
                    if is_selected { 1. } else { 0. },
                    Tween::TAILWIND,
                );
                let text = motion::mix_css(theme.text_secondary, theme.text_primary, lit);
                let ground = theme.surface_hover.opacity(lit);
                let icon = match command.icon {
                    CommandIcon::Lucide(name) => Icon::new(name)
                        .size(px(16.))
                        .color(theme.text_secondary)
                        .into_any_element(),
                    CommandIcon::Docs(name) => Icon::new(name).size(px(16.)).color(rgb(0xececec)).into_any_element(),
                    CommandIcon::Github => {
                        PathIcon::stroked(GITHUB_ICON, 2., px(16.), theme.text_secondary).into_any_element()
                    }
                };
                div()
                    .id(("command-menu-option", index))
                    .flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_2()
                    .rounded(theme.rounded_md())
                    .tw_text_xs()
                    .text_color(text)
                    .bg(ground)
                    .cursor_pointer()
                    .when(!is_selected, |row| row.hover(|row| row.bg(theme.surface)))
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered && this.selected != index {
                            this.selected = index;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| this.run(index, window, cx)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2p5()
                            .child(icon)
                            .child(div().font_weight(FontWeight::NORMAL).child(command.title.clone()))
                            .child(
                                div()
                                    .ml_1()
                                    .text_size(px(10.))
                                    .text_color(theme.text_subtle)
                                    .child(command.category),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .when(is_selected, |right| {
                                right.child(Icon::new(IconName::CornerDownLeft).size(px(12.)).color(gpui::white()))
                            })
                            .child(badge(command.shortcut, theme.surface_raised, rgb(0x606060).into(), cx)),
                    )
            });
            div().flex().flex_col().gap_0p5().children(rows).into_any_element()
        };

        let key = |text: &'static str| {
            div()
                .px_1()
                .rounded(theme.rounded())
                .border_1()
                .border_color(theme.border)
                .bg(theme.surface)
                .font_family(theme.font_mono.clone())
                .text_size(px(10.))
                .text_color(theme.text_secondary)
                .child(text)
        };
        let footer = div()
            .flex()
            .items_center()
            .justify_between()
            .px_4()
            .py_2()
            // GPUI's `overflow_hidden` cuts square: the footer keeps the panel's corners itself.
            .rounded_b(theme.rounded_xl() - px(1.))
            .bg(theme.surface_raised)
            .border_t_1()
            .border_color(theme.border)
            .text_size(px(11.))
            .text_color(theme.text_subtle)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().flex().items_center().gap_1().child(key("↑↓")).child("navigate"))
                    .child(div().flex().items_center().gap_1().child(key("↵")).child("select")),
            )
            .child(div().text_color(theme.text_subtle).child("EasyUI"));

        let bar_id = gpui::ElementId::from(("command-menu-scrollbar", id));
        let shown = Scrollbar::shown(&self.scroll, true);
        Dialog::new(("command-menu", id))
            .open(self.open)
            .on_open_change(cx.listener(|this, open: &bool, window, cx| {
                if !*open {
                    this.close(window, cx);
                }
            }))
            .placement(DialogPlacement::Top {
                top: px(80.),
                side: px(if wide { 24. } else { 16. }),
            })
            .w_full()
            .max_w(px(576.))
            .rounded(theme.rounded_xl())
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface_raised)
            .shadow(vec![shadow(0., 24., 60., 0., gpui::black().opacity(0.6))])
            .overflow_hidden()
            .line_height(relative(1.5))
            .child(
                div()
                    .on_key_down(cx.listener(Self::on_key))
                    .child(search)
                    .child(
                        div()
                            .relative()
                            .child(
                                div()
                                    .id(("command-menu-list", id))
                                    .max_h(px(320.))
                                    .overflow_y_scroll()
                                    .track_scroll(&self.scroll)
                                    .p_1p5()
                                    // Chrome takes the scrollbar's width from the list's content.
                                    .when(shown, |list| list.pr(px(6. + scrollbar::WIDTH)))
                                    .child(results),
                            )
                            .when(shown, |parent| {
                                parent.child(Scrollbar::new(bar_id.clone(), &self.scroll, true))
                            })
                            .child(scrollbar::watch_overflow(bar_id, &self.scroll, true, shown, window, cx)),
                    )
                    .child(footer),
            )
    }
}
