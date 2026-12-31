//! A slash menu that keeps the input focus, including while its second level is open.

use super::super::{ImageSize, Line, page::Pos};
use super::*;
use gpui::SharedString;

/// Extra labels for the Markdown insertion menu. The other labels come from PageWords.
#[derive(Clone)]
#[allow(missing_docs, reason = "the fields name the menu entries")]
pub struct MarkdownLabels {
    pub list: SharedString,
    pub style: SharedString,
    pub bold: SharedString,
    pub strike: SharedString,
    pub link: SharedString,
    pub back: SharedString,
}

#[derive(Clone, Copy, PartialEq)]
enum Command {
    Text,
    Headings,
    Lists,
    Styles,
    H1,
    H2,
    H3,
    MoreHeadings,
    H4,
    H5,
    H6,
    PickImage,
    Duplicate,
    Delete,
    Bullet,
    Number,
    Check,
    Bold,
    Strike,
    Quote,
    Image,
    FrameSize(&'static ImageSize),
    Table,
    Divider,
    Link,
    Back,
}

use Command::*;

pub(in crate::page_editor) fn image_index() -> usize {
    ROOT.iter()
        .position(|command| *command == Image)
        .expect("Image is a root command")
}

const ROOT: &[Command] = &[Headings, Lists, Styles, Quote, Image, Table, Divider, Link];

impl Command {
    fn children(self, sizes: &'static [ImageSize]) -> impl Iterator<Item = Self> {
        let actions: &[Self] = match self {
            Headings => &[H1, H2, H3],
            MoreHeadings => &[H4, H5, H6],
            Lists => &[Bullet, Number, Check],
            Styles => &[Bold, Strike],
            _ => &[],
        };
        let frames = if self == Image { sizes } else { &[] };
        actions.iter().copied().chain(frames.iter().map(FrameSize))
    }

    fn row(self, w: &PageWords, labels: &MarkdownLabels) -> (SharedString, IconName, SharedString) {
        use IconName as I;
        let (label, icon, hint) = match self {
            Text => (&w.text, I::Type, ""),
            Headings => (&w.heading, I::Heading1, ""),
            Lists => (&labels.list, I::List, ""),
            Styles => (&labels.style, I::Type, ""),
            H1 => (&w.heading_1, I::Heading1, "#"),
            H2 => (&w.heading_2, I::Heading2, "##"),
            H4 | H5 | H6 => {
                let n = if self == H4 {
                    4
                } else if self == H5 {
                    5
                } else {
                    6
                };
                return (format!("{} {n}", w.heading).into(), I::Type, "#".repeat(n).into());
            }
            MoreHeadings => (&w.other_headings, I::Type, ""),
            PickImage => (&w.image, I::Image, ""),
            Duplicate => (&w.duplicate, I::Copy, ""),
            Delete => (&w.delete, I::Trash2, ""),
            H3 => (&w.heading_3, I::Heading3, "###"),
            Bullet => (&w.bullet, I::List, "-"),
            Number => (&w.numbered, I::ListOrdered, "1."),
            Check => (&w.todo, I::ListTodo, "- [ ]"),
            Bold => (&labels.bold, I::Bold, "**"),
            Strike => (&labels.strike, I::Strikethrough, "~~"),
            Quote => (&w.quote, I::TextQuote, ""),
            Divider => (&w.divider, I::Minus, "---"),
            Image => (&w.image, I::Image, ""),
            FrameSize(frame) => return (format!("{}%", frame.percent).into(), I::Image, "".into()),
            Table => (&w.table, I::Table, ""),
            Link => (&labels.link, I::Link, "[[ ]]"),
            Back => (&labels.back, I::ChevronLeft, ""),
        };
        (label.clone(), icon, hint.into())
    }
}

impl PageEditor {
    /// Edit Markdown marks inline in the active heading and offer grouped commands at a slash.
    pub fn live_markdown(mut self, labels: MarkdownLabels) -> Self {
        self.markdown = Some(labels);
        self.live_blocks = self.page.blocks().to_vec();
        self.page.live = true;
        self
    }

    /// Convert typed Markdown into blocks, with a searchable command list and drag handles.
    pub fn block_commands(mut self, labels: MarkdownLabels) -> Self {
        self.markdown = Some(labels);
        self.page.commands = true;
        self
    }

    /// Omit commands that require the host to open a file or link chooser.
    pub fn local_commands_only(mut self) -> Self {
        self.local_only = true;
        self
    }

    fn commands(&self, cx: &gpui::App) -> Vec<Command> {
        if !self.page.commands {
            return ROOT.to_vec();
        }
        let (Some(s), Some(labels)) = (&self.slash, &self.markdown) else {
            return vec![];
        };
        let text = self.page.text_of(s.block, super::super::Field::Text);
        let query = text[s.start..self.page.head().offset]
            .chars()
            .skip(1)
            .collect::<String>()
            .to_lowercase();
        let words = PageWords::get(cx);
        let mut list = vec![
            Text,
            H1,
            H2,
            H3,
            MoreHeadings,
            Bullet,
            Number,
            Check,
            Quote,
            Divider,
            Table,
            PickImage,
            Link,
            Bold,
            Strike,
            Duplicate,
            Delete,
            Image,
        ];
        if self.local_only {
            list.retain(|item| !matches!(item, Image | PickImage | Link));
        }
        if query.is_empty() {
            return list;
        }
        list.into_iter()
            .filter(|action| *action != MoreHeadings)
            .chain([H4, H5, H6])
            .filter(|&c| {
                let aliases = match c {
                    Text => "text paragraph",
                    H1 => "heading1 h1",
                    H2 => "heading2 h2",
                    H3 => "heading3 h3",
                    H4 => "heading4 h4",
                    H5 => "heading5 h5",
                    H6 => "heading6 h6",
                    Bullet => "bulleted list",
                    Number => "numbered list",
                    Check => "todo checkbox",
                    Quote => "quote",
                    Divider => "divider",
                    Table => "table",
                    PickImage => "image picture",
                    Image => "frame",
                    Link => "link",
                    Bold => "bold",
                    Strike => "strikethrough",
                    Duplicate => "duplicate",
                    Delete => "delete",
                    _ => "",
                };
                let name = if c == Image {
                    words.image_frame.clone()
                } else {
                    c.row(&words, labels).0
                };
                name.to_lowercase().replace(' ', "").contains(&query)
                    || aliases.split_whitespace().any(|word| word.starts_with(&query))
            })
            .collect()
    }

    /// Apply the chosen link to a selection or insert its name at the cursor.
    pub fn insert_link(&mut self, target: &str, label: &str, cx: &mut Context<Self>) {
        self.linking = false;
        self.change(cx, |page| {
            if page.selection().is_empty() {
                let line = Line::from(label).styled(0..label.len(), LineStyle::Link(target.to_owned()));
                page.insert(&line, false);
            } else {
                page.set_link(target);
            }
        });
    }

    fn menu_frames(&self) -> &'static [ImageSize] {
        if self.simple_image_slot {
            &[]
        } else {
            self.page.image_sizes
        }
    }

    pub(super) fn live_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if self.slash.is_none() {
            return false;
        }
        let entries = self.commands(cx);
        let sizes = self.menu_frames();
        let Some(slash) = &mut self.slash else { return false };
        slash.linger = None;
        if entries.is_empty() {
            self.slash = None;
            return false;
        }
        slash.current = slash.current.min(entries.len() - 1);
        let root = entries[slash.current];
        let mut children = root.children(sizes);
        match key {
            "up" | "down" | "tab" => {
                let (index, count) = match &mut slash.child {
                    Some(child) => (child, children.count()),
                    None => (&mut slash.current, entries.len()),
                };
                *index = (*index + if key != "up" { 1 } else { count - 1 }) % count;
                slash.scroll.scroll_to_item(slash.current);
            }
            "right" if children.next().is_some() => slash.child = Some(0),
            "left" | "escape" if slash.child.is_some() => slash.child = None,
            "escape" => self.slash = None,
            "enter" => {
                let action = slash.child.and_then(|at| children.nth(at)).unwrap_or(root);
                self.run_command(action, cx);
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    fn run_command(&mut self, action: Command, cx: &mut Context<Self>) {
        if self.is_composing() {
            return;
        }
        let entries = self.commands(cx);
        let sizes = self.menu_frames();
        let Some(slash) = &mut self.slash else { return };
        slash.linger = None;
        if action == Back || action.children(sizes).next().is_some() {
            if action == Back {
                slash.child = None;
            } else if let Some(index) = entries.iter().position(|item| *item == action) {
                slash.current = index;
                slash.child = Some(0);
            }
            cx.notify();
            return;
        }
        let block = slash.block;
        let written = slash.start..self.page.head().offset;
        self.slash = None;
        self.change(cx, |page| {
            page.take_back(written);
            let kind = match action {
                Text => BlockKind::Text,
                H1 => BlockKind::Heading(1),
                H2 => BlockKind::Heading(2),
                H3 => BlockKind::Heading(3),
                H4 => BlockKind::Heading(4),
                H5 => BlockKind::Heading(5),
                H6 => BlockKind::Heading(6),
                MoreHeadings | PickImage => return,
                Duplicate => return page.duplicate(block..block + 1),
                Delete => return page.delete_rows(block..block + 1),
                Bullet => BlockKind::Bullet,
                Number => BlockKind::Numbered,
                Check => BlockKind::Todo(false),
                Quote => BlockKind::Quote,
                Table => BlockKind::table(3, 3),
                Image => BlockKind::Image { key: String::new() },
                FrameSize(frame) => BlockKind::Image {
                    key: frame.suffix.into(),
                },
                Divider => BlockKind::Divider,
                Bold => return page.start_style(LineStyle::Bold),
                Strike => return page.start_style(LineStyle::Strikethrough),
                Link | Headings | Lists | Styles | Back => return,
            };
            if kind.is_plain() && page.blocks()[block].kind.is_plain() {
                page.set_kind(block..block + 1, &kind);
            } else {
                page.insert_choice(block, Insert::Block(kind));
                if action == Divider {
                    page.enter();
                }
            }
        });
        if action == PickImage {
            let request = self.reserve_image(block, None);
            cx.emit(PageEditorEvent::FillImage(request));
        }
        if action == Link {
            self.linking = true;
            cx.emit(PageEditorEvent::PickLink);
        }
    }

    pub(super) fn live_menu(
        &self,
        labels: &MarkdownLabels,
        slash: &Slash,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.is_focused(window) || self.is_composing() {
            return None;
        }
        let (at, line) = self.below(Pos::text(slash.block, slash.start))?;
        let entries = self.commands(cx);
        if entries.is_empty() {
            return None;
        }
        let viewport = window.viewport_size();
        let below = viewport.height - at.y - MARGIN - px(4.);
        let above = at.y - line - MARGIN - px(4.);
        let flip = below < menu_height(entries.len()) && above > below;
        let available = if flip { above } else { below };
        let width = px(174.).min(viewport.width - MARGIN * 2.);
        let narrow = viewport.width < width * 2. + MARGIN * 2. || available < menu_height(entries.len().min(8));
        let opens_left = !narrow && at.x + width * 2. + MARGIN > viewport.width && at.x > width;
        let left = if narrow {
            at.x
        } else if opens_left {
            at.x.min(viewport.width - MARGIN - width)
        } else {
            at.x.min(viewport.width - MARGIN - width * 2.)
        };
        let theme = cx.theme().clone();
        let words = PageWords::get(cx);
        let child = slash.child;
        let root = slash.current.min(entries.len() - 1);
        let sizes = self.menu_frames();
        let children: Vec<_> = entries[root].children(sizes).collect();
        let row = |action: Command, index: usize, sub: bool| {
            let (mut label, icon, hint) = action.row(&words, labels);
            if action == Image && self.page.commands {
                label = words.image_frame.clone();
            }
            let current = if sub { child == Some(index) } else { root == index };
            let group = action.children(sizes).next().is_some();
            PopupMenuItem::new(label)
                .icon(Icon::new(icon))
                .row((if sub { "command-child" } else { "command" }, index), current, &theme)
                .when(group, |row| {
                    row.child(Icon::new(IconName::ChevronRight).size(px(14.)).color(theme.text_muted))
                })
                .when(!hint.is_empty(), |row| {
                    row.child(div().text_size(px(12.)).text_color(theme.text_muted).child(hint))
                })
                .on_mouse_move(cx.listener(move |this, _, _, cx| {
                    if narrow || action == Back {
                        return;
                    }
                    if let Some(s) = &mut this.slash {
                        let next = if sub {
                            (s.current, Some(index))
                        } else {
                            (index, group.then_some(0))
                        };
                        s.linger = None;
                        if s.current != next.0 && s.child.is_some() {
                            // A diagonal path to the last child crosses the next parent.
                            s.linger = Some(cx.spawn(async move |editor, cx| {
                                cx.background_executor()
                                    .timer(std::time::Duration::from_millis(220))
                                    .await;
                                let _ = editor.update(cx, |editor, cx| {
                                    if let Some(s) = &mut editor.slash {
                                        (s.current, s.child) = next;
                                        cx.notify();
                                    }
                                });
                            }));
                        } else if (s.current, s.child) != next {
                            (s.current, s.child) = next;
                            cx.notify();
                        }
                    }
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        keep_press(window, cx);
                        this.run_command(action, cx);
                    }),
                )
        };
        let panel = |sub: bool| {
            let commands = if sub { children.as_slice() } else { entries.as_slice() };
            card(&theme).w(width).flex_none().child(
                div()
                    .id(if sub { "children" } else { "commands" })
                    .max_h((available - px(10.)).max(px(30.)))
                    .overflow_y_scroll()
                    .when(!sub, |list| list.track_scroll(&slash.scroll))
                    .flex()
                    .flex_col()
                    .when(sub && narrow, |list| list.child(row(Back, entries.len(), true)))
                    .children(commands.iter().enumerate().map(|(i, c)| row(*c, i, sub))),
            )
        };
        let position = point(left, if flip { at.y - line - px(4.) } else { at.y + px(4.) });
        let place = anchored()
            .position(position)
            .anchor(if flip { Anchor::BottomLeft } else { Anchor::TopLeft })
            .snap_to_window_with_margin(MARGIN);
        let menu = div()
            .relative()
            .flex()
            .items_start()
            .cursor(CursorStyle::Arrow)
            .when(!narrow || child.is_none(), |menu| menu.child(panel(false)))
            .when(child.is_some(), |menu| {
                let sub = panel(true);
                if narrow {
                    menu.child(sub)
                } else {
                    let offset = px(30.) * root as f32;
                    menu.child(sub.absolute().top(offset).left(if opens_left { -width } else { width }))
                }
            })
            .child({
                let floating = self.floating.clone();
                // The second panel can extend beyond the editor in a split view.
                gpui::canvas(
                    move |mut bounds, _, _| {
                        if !narrow && child.is_some() {
                            if opens_left {
                                bounds.origin.x -= width;
                            }
                            bounds.size.width += width;
                        }
                        floating.set(bounds);
                    },
                    |_, _, _, _| (),
                )
                .absolute()
                .inset_0()
            });
        Some(deferred(place.child(menu)).with_priority(1).into_any_element())
    }
}
