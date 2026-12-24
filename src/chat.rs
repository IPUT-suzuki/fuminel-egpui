//! EasyUI's Chat (<https://easyui.site/components/chat>): a conversation in a box, with the history of threads in a
//! sidebar, a header, the messages (with code blocks, attachments, a streaming cursor and a retry for a failed one) and
//! a composer that grows with its text and sends on Enter.
//!
//! It is a view, as its composer is a [`TextInput`]. The parent keeps the messages and hands them over again when
//! they change:
//!
//! ```no_run
//! use egpui::chat::{Chat, ChatMessageItem, MessageRole};
//! use gpui::{Context, Entity, Window, prelude::*};
//!
//! struct Page {
//!     chat: Entity<Chat>,
//! }
//!
//! impl Page {
//!     fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
//!         let page = cx.entity().downgrade();
//!         let chat = cx.new(|cx| {
//!             Chat::new(window, cx)
//!                 .with_messages([ChatMessageItem::new("1", MessageRole::User, "Hello")])
//!                 .on_send_message(move |text, _, _, cx| {
//!                     let text = text.to_owned();
//!                     page.update(cx, |page: &mut Page, cx| {
//!                         page.chat.update(cx, |chat, cx| {
//!                             let mut messages = chat.messages().to_vec();
//!                             messages.push(ChatMessageItem::new("2", MessageRole::User, text));
//!                             chat.set_messages(messages, cx);
//!                         });
//!                     })
//!                     .ok();
//!                 })
//!         });
//!         Self { chat }
//!     }
//! }
//! # impl Render for Page {
//! #     fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { self.chat.clone() }
//! # }
//! ```
//!
//! # EasyUI との違い
//!
//! - The compound parts (`ChatHeader`, `ChatSidebar`, `ChatMessages`, `ChatComposer`, `useChat`) and `children` are
//!   not separate: their props are the view's builders ([`Chat::title`], [`Chat::subtitle`], [`Chat::model_badge`],
//!   [`Chat::placeholder`], [`Chat::allow_attachments`], [`Chat::empty_placeholder`], [`Chat::on_retry`]).
//! - The callbacks run after the view's own update, so they may hand the view new messages at once.
//! - An attached file's `url` is its path, which EasyUI leaves unset; its type comes from its extension.
//! - Inline code has its ground and color but neither the `px-1.5 py-0.5` padding, the rounded corners nor the 11px
//!   size: GPUI's text runs have no box and one size.
//! - The new messages scroll into view over 0.3s (ease-in-out): `scrollIntoView({ behavior: 'smooth' })` leaves its
//!   speed to the browser.
//! - The sidebar on a narrow window is drawn over the whole window as EasyUI's `fixed` one is; its backdrop's
//!   `backdrop-blur-xs` is left out.
//! - `whileTap` scales and the reduced-motion settings are left out. Enter while the IME is composing does not send.
//! - `tracking-wider` (letter spacing) is a [`TrackedText`](crate::text::TrackedText): GPUI's text has none.
//! - The 6.5px under the text field are kept: they are the line box a browser puts around an inline `<textarea>`.
//! - The `aria-*` attributes, `title` tooltips and `className` are left out.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use web_time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui::{
    Animation, AnimationExt, AnyElement, App, ClipboardItem, Context, Div, ElementId, Entity, FocusHandle, FontWeight,
    HighlightStyle, Hsla, IntoElement, MouseButton, ParentElement, PathPromptOptions, Render, ScrollHandle,
    SharedString, Stateful, Styled, StyledText, Subscription, Task, Window, div, point, prelude::*, px, radians,
    relative, rgb,
};

use crate::focus::{accepts_click, is_focus_visible, outline, outline_with_border};
use crate::icon::{Icon, IconName};
use crate::layout::auto_height;
use crate::motion::Tween;
use crate::motion::{self, Easing, Spring};
use crate::overlay::overlay;
use crate::prompt_input::{mime_of, to_fixed};
use crate::scrollbar::{self, Scrollbar};
use crate::tailwind::TailwindShadow;
use crate::tailwind::{
    BREAKPOINT_MD, BREAKPOINT_SM, EMERALD_400, EMERALD_500, NEUTRAL_50, NEUTRAL_100, NEUTRAL_200, NEUTRAL_300,
    NEUTRAL_400, NEUTRAL_600, NEUTRAL_700, NEUTRAL_800, NEUTRAL_900, NEUTRAL_950, ROSE_500, TailwindText,
};
use crate::text::TrackedText;
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{ActiveTheme, Theme, shadow};
use crate::truncate::TruncatedText;

/// `SPRING_PHYSICS`.
const SPRING_PHYSICS: Spring = Spring::new(320., 34., 0.7);
/// Tailwind's `sm` and `md`.
/// `max-h-40`: the text field's height with its `py-1`.
const FIELD_MAX: f32 = 160.;

type Handler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;
type IdHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App) + 'static>;
type SendHandler = Rc<dyn Fn(&str, &[ChatAttachment], &mut Window, &mut App) + 'static>;
type ElementBuilder = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement + 'static>;

/// Who wrote a message (`MessageRole`).
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageRole {
    /// The person: on the right, dark.
    User,
    /// The assistant: on the left, light, with a copy button.
    Assistant,
    /// The system: as the assistant, without the copy button.
    System,
}

/// Where a message is (`MessageStatus`).
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageStatus {
    /// Being sent.
    Sending,
    /// Sent.
    Sent,
    /// Delivered.
    Delivered,
    /// Not sent: a line says so, with a retry.
    Failed,
    /// Still coming in: a cursor blinks after it and it has no copy button yet.
    Streaming,
}

/// What an attachment is (`ChatAttachment['type']`).
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatAttachmentKind {
    /// A picture.
    Image,
    /// A file.
    File,
    /// Code.
    Code,
}

/// A file on a message (`ChatAttachment`).
#[derive(Clone, Debug, PartialEq)]
pub struct ChatAttachment {
    /// Tells it apart.
    pub id: SharedString,
    /// Its name.
    pub name: SharedString,
    /// Its size, as text (`12.5 KB`).
    pub size: Option<SharedString>,
    /// What it is.
    pub kind: Option<ChatAttachmentKind>,
    /// Where it is.
    pub url: Option<SharedString>,
}

impl ChatAttachment {
    /// The attachment `name`, told apart by `id`.
    pub fn new(id: impl Into<SharedString>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            size: None,
            kind: None,
            url: None,
        }
    }

    /// Its size, as text.
    pub fn size(mut self, size: impl Into<SharedString>) -> Self {
        self.size = Some(size.into());
        self
    }

    /// What it is.
    pub fn kind(mut self, kind: ChatAttachmentKind) -> Self {
        self.kind = Some(kind);
        self
    }

    /// Where it is.
    pub fn url(mut self, url: impl Into<SharedString>) -> Self {
        self.url = Some(url.into());
        self
    }
}

/// A message (`ChatMessageItem`).
#[derive(Clone, Debug, PartialEq)]
pub struct ChatMessageItem {
    /// Tells it apart.
    pub id: SharedString,
    /// Who wrote it.
    pub role: MessageRole,
    /// Its text: for the assistant, with `` `code` `` and fenced code blocks.
    pub content: SharedString,
    /// The name over it (`You` or `Assistant` otherwise).
    pub author: Option<SharedString>,
    /// The time after the name.
    pub timestamp: Option<SharedString>,
    /// Where it is.
    pub status: Option<MessageStatus>,
    /// The files on it.
    pub attachments: Vec<ChatAttachment>,
}

impl ChatMessageItem {
    /// The message `content` from `role`, told apart by `id`.
    pub fn new(id: impl Into<SharedString>, role: MessageRole, content: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            role,
            content: content.into(),
            author: None,
            timestamp: None,
            status: None,
            attachments: Vec::new(),
        }
    }

    /// The name over it.
    pub fn author(mut self, author: impl Into<SharedString>) -> Self {
        self.author = Some(author.into());
        self
    }

    /// The time after the name.
    pub fn timestamp(mut self, timestamp: impl Into<SharedString>) -> Self {
        self.timestamp = Some(timestamp.into());
        self
    }

    /// Where it is.
    pub fn status(mut self, status: MessageStatus) -> Self {
        self.status = Some(status);
        self
    }

    /// The files on it.
    pub fn attachments(mut self, attachments: impl IntoIterator<Item = ChatAttachment>) -> Self {
        self.attachments = attachments.into_iter().collect();
        self
    }
}

/// A past conversation in the sidebar (`ChatConversationThread`).
#[derive(Clone, Debug, PartialEq)]
pub struct ChatConversationThread {
    /// Tells it apart.
    pub id: SharedString,
    /// Its title.
    pub title: SharedString,
    /// When it was.
    pub timestamp: SharedString,
    /// The heading it is under (`Today` otherwise).
    pub group: Option<SharedString>,
}

impl ChatConversationThread {
    /// The thread `title`, told apart by `id`.
    pub fn new(
        id: impl Into<SharedString>,
        title: impl Into<SharedString>,
        timestamp: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            timestamp: timestamp.into(),
            group: None,
        }
    }

    /// The heading it is under: `Today`, `Yesterday`, `Previous` or another.
    pub fn group(mut self, group: impl Into<SharedString>) -> Self {
        self.group = Some(group.into());
        self
    }
}

/// The threads under their headings, in the order `Object.entries` gives them: headings that are array indices
/// (`"0"`, `"12"`) first, from the smallest, then the others as they first came.
fn group_threads(threads: &[ChatConversationThread]) -> Vec<(SharedString, Vec<&ChatConversationThread>)> {
    let mut indexed: BTreeMap<u32, (SharedString, Vec<&ChatConversationThread>)> = BTreeMap::new();
    let mut named: Vec<(SharedString, Vec<&ChatConversationThread>)> = Vec::new();
    for thread in threads {
        let group: SharedString = thread
            .group
            .clone()
            .filter(|group| !group.is_empty())
            .unwrap_or_else(|| "Today".into());
        let index = group
            .parse::<u32>()
            .ok()
            .filter(|index| *index < u32::MAX && index.to_string() == group.as_ref());
        match index {
            Some(index) => indexed
                .entry(index)
                .or_insert_with(|| (group, Vec::new()))
                .1
                .push(thread),
            None => match named.iter_mut().find(|(name, _)| *name == group) {
                Some((_, list)) => list.push(thread),
                None => named.push((group, vec![thread])),
            },
        }
    }
    indexed.into_values().chain(named).collect()
}

/// A part of an assistant's message (`renderChatMessageContent`'s chunks).
#[derive(Clone, Debug, PartialEq)]
enum Chunk {
    Text(String),
    Code { language: String, code: String },
}

/// Cuts a message into text and fenced code, as `renderChatMessageContent` does.
fn chunks(content: &str) -> Vec<Chunk> {
    if !content.contains("```") {
        return vec![Chunk::Text(content.to_owned())];
    }
    let mut chunks = Vec::new();
    let mut text: Vec<&str> = Vec::new();
    let mut code: Vec<&str> = Vec::new();
    let mut language = String::new();
    let mut in_code = false;
    // JavaScript's `split('\n')`, which keeps a `\r`.
    for line in content.split('\n') {
        if let Some(fence) = line.trim().strip_prefix("```") {
            if !in_code {
                if !text.is_empty() {
                    chunks.push(Chunk::Text(text.join("\n")));
                    text.clear();
                }
                in_code = true;
                // `replace(/^```/, '')` takes away one fence only.
                language = fence.to_owned();
                if language.is_empty() {
                    language = "text".to_owned();
                }
                code.clear();
            } else {
                in_code = false;
                chunks.push(Chunk::Code {
                    language: language.clone(),
                    code: code.join("\n"),
                });
                code.clear();
            }
        } else if in_code {
            code.push(line);
        } else {
            text.push(line);
        }
    }
    if in_code && !code.is_empty() {
        chunks.push(Chunk::Code {
            language,
            code: code.join("\n"),
        });
    } else if !text.is_empty() {
        chunks.push(Chunk::Text(text.join("\n")));
    }
    chunks
}

/// `text.split(/(`[^`]+`)/g)`, each part with whether it is inline code (it starts and ends with a backtick), and
/// the code without its backticks.
fn inline_parts(text: &str) -> Vec<(String, bool)> {
    let mut parts: Vec<String> = Vec::new();
    let mut rest = text;
    let mut plain = String::new();
    while let Some(start) = rest.find('`') {
        let after = &rest[start + 1..];
        match after.find('`') {
            Some(end) if end > 0 => {
                plain.push_str(&rest[..start]);
                parts.push(std::mem::take(&mut plain));
                parts.push(rest[start..start + end + 2].to_owned());
                rest = &after[end + 1..];
            }
            // "``" matches nothing there: the search goes on from the second backtick.
            Some(_) => {
                plain.push_str(&rest[..start + 1]);
                rest = after;
            }
            None => break,
        }
    }
    plain.push_str(rest);
    parts.push(plain);
    parts
        .into_iter()
        .map(|part| {
            if part.starts_with('`') && part.ends_with('`') {
                let inner = if part.len() >= 2 {
                    part[1..part.len() - 1].to_owned()
                } else {
                    String::new()
                };
                (inner, true)
            } else {
                (part, false)
            }
        })
        .collect()
}

/// A browser draws no line after a line break that ends a block, so one is taken away.
fn without_final_break(text: &str) -> &str {
    text.strip_suffix('\n').unwrap_or(text)
}

/// `light` in the light palette, `dark` in the dark one.
fn tone(dark: bool, light: impl Into<Hsla>, dark_color: impl Into<Hsla>) -> Hsla {
    if dark { dark_color.into() } else { light.into() }
}

fn hex(color: u32) -> Hsla {
    rgb(color).into()
}

/// Which outline a focused button shows.
#[derive(Clone, Copy)]
enum Ring {
    /// `.focus-ring`: 1px of `accent_ring`.
    Accent,
    /// The page's `:focus-visible`: 2px of `indicator_active`.
    Page,
}

/// The conversation. See the [module](self).
pub struct Chat {
    entity: usize,
    input: Entity<TextInput>,
    _input_subscription: Subscription,
    messages: Vec<ChatMessageItem>,
    on_send_message: Option<SendHandler>,
    is_generating: bool,
    threads: Vec<ChatConversationThread>,
    active_thread_id: Option<SharedString>,
    accent_color: Option<Hsla>,
    on_select_thread: Option<IdHandler>,
    on_new_chat: Option<Handler>,
    on_clear_chat: Option<Handler>,
    on_retry: Option<IdHandler>,
    title: SharedString,
    subtitle: Option<SharedString>,
    model_badge: Option<SharedString>,
    placeholder: SharedString,
    allow_attachments: bool,
    empty_placeholder: Option<ElementBuilder>,

    attachments: Vec<ChatAttachment>,
    /// The chips shown while their row folds away.
    last_attachments: Vec<ChatAttachment>,
    sidebar_open: bool,
    copied: HashMap<String, Task<()>>,
    hovered: Option<String>,
    focus: HashMap<String, FocusHandle>,
    scroll: ScrollHandle,
    scroll_from: Option<(f32, Instant)>,
    threads_scroll: ScrollHandle,
}

impl Chat {
    /// An empty conversation without threads.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            TextInput::new(window, cx)
                .multiline(true)
                .submit_on_enter(true)
                .max_height(px(FIELD_MAX - 8.))
                .placeholder("Ask a question or type a message...")
        });
        let subscription = cx.subscribe_in(&input, window, Self::on_input);
        Self {
            entity: cx.entity_id().as_u64() as usize,
            input,
            _input_subscription: subscription,
            messages: Vec::new(),
            on_send_message: None,
            is_generating: false,
            threads: Vec::new(),
            active_thread_id: None,
            accent_color: None,
            on_select_thread: None,
            on_new_chat: None,
            on_clear_chat: None,
            on_retry: None,
            title: "AI Assistant".into(),
            subtitle: Some("Claude 3.7 Sonnet".into()),
            model_badge: None,
            placeholder: "Ask a question or type a message...".into(),
            allow_attachments: true,
            empty_placeholder: None,
            attachments: Vec::new(),
            last_attachments: Vec::new(),
            sidebar_open: false,
            copied: HashMap::new(),
            hovered: None,
            focus: HashMap::new(),
            scroll: ScrollHandle::new(),
            threads_scroll: ScrollHandle::new(),
            // The list scrolls to its end when it first shows, as the effect runs on mount.
            scroll_from: Some((0., Instant::now())),
        }
    }

    /// The messages, oldest first.
    pub fn messages(&self) -> &[ChatMessageItem] {
        &self.messages
    }

    /// The messages to show at first.
    pub fn with_messages(mut self, messages: impl IntoIterator<Item = ChatMessageItem>) -> Self {
        self.messages = messages.into_iter().collect();
        self
    }

    /// Shows `messages` and scrolls to the last.
    pub fn set_messages(&mut self, messages: impl IntoIterator<Item = ChatMessageItem>, cx: &mut Context<Self>) {
        self.messages = messages.into_iter().collect();
        self.scroll_to_end();
        cx.notify();
    }

    /// Runs `handler` with the text (trimmed) and the files when a message is sent.
    pub fn on_send_message(
        mut self,
        handler: impl Fn(&str, &[ChatAttachment], &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_send_message = Some(Rc::new(handler));
        self
    }

    /// Whether the assistant is answering: the send button spins and sends nothing.
    pub fn is_generating(mut self, generating: bool) -> Self {
        self.is_generating = generating;
        self
    }

    /// Sets whether the assistant is answering.
    pub fn set_generating(&mut self, generating: bool, cx: &mut Context<Self>) {
        if self.is_generating != generating {
            self.is_generating = generating;
            self.scroll_to_end();
            cx.notify();
        }
    }

    /// The past conversations, in a sidebar; none hides the sidebar.
    pub fn threads(mut self, threads: impl IntoIterator<Item = ChatConversationThread>) -> Self {
        self.threads = threads.into_iter().collect();
        self
    }

    /// Changes the past conversations.
    pub fn set_threads(&mut self, threads: impl IntoIterator<Item = ChatConversationThread>, cx: &mut Context<Self>) {
        self.threads = threads.into_iter().collect();
        cx.notify();
    }

    /// The thread shown as the current one.
    pub fn active_thread_id(mut self, id: impl Into<SharedString>) -> Self {
        self.active_thread_id = Some(id.into());
        self
    }

    /// Changes the thread shown as the current one.
    pub fn set_active_thread_id(&mut self, id: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.active_thread_id = Some(id.into());
        cx.notify();
    }

    /// The send button's ground, with white text, in place of the text color.
    pub fn accent_color(mut self, color: impl Into<Hsla>) -> Self {
        self.accent_color = Some(color.into());
        self
    }

    /// Runs `handler` with a thread's id when it is picked in the sidebar.
    pub fn on_select_thread(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_select_thread = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` when `New Conversation` is pressed.
    pub fn on_new_chat(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_new_chat = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` when the header's trash button is pressed; without it, the header has none.
    pub fn on_clear_chat(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_clear_chat = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` with a failed message's id when its `Retry` is pressed; without it, there is no `Retry`
    /// (`ChatMessage`'s `onRetry`).
    pub fn on_retry(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_retry = Some(Rc::new(handler));
        self
    }

    /// The header's title (`AI Assistant`).
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = title.into();
        self
    }

    /// The line under the title (`Claude 3.7 Sonnet`); an empty one hides it.
    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        let subtitle = subtitle.into();
        self.subtitle = (!subtitle.is_empty()).then_some(subtitle);
        self
    }

    /// A small pill after the title.
    pub fn model_badge(mut self, badge: impl Into<SharedString>) -> Self {
        self.model_badge = Some(badge.into());
        self
    }

    /// The composer's placeholder (`Ask a question or type a message...`).
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Whether files can be attached (`true`).
    pub fn allow_attachments(mut self, allow: bool) -> Self {
        self.allow_attachments = allow;
        self
    }

    /// What shows when there are no messages, built each frame, in place of `Start a conversation`.
    pub fn empty_placeholder(mut self, build: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.empty_placeholder = Some(Rc::new(build));
        self
    }

    /// Focuses the composer.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| input.focus(window, cx));
    }

    fn key(&self, name: impl Into<SharedString>) -> ElementId {
        ElementId::NamedChild(Arc::new(ElementId::from(("chat", self.entity))), name.into())
    }

    fn scroll_to_end(&mut self) {
        self.scroll_from = Some((f32::from(self.scroll.offset().y), Instant::now()));
    }

    fn focus_handle(&mut self, name: &str, cx: &mut Context<Self>) -> FocusHandle {
        self.focus
            .entry(name.to_owned())
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }

    fn defer(&self, window: &mut Window, cx: &mut Context<Self>, run: impl FnOnce(&mut Window, &mut App) + 'static) {
        window.defer(cx, run);
    }

    fn can_send(&self, cx: &App) -> bool {
        let text = self.input.read(cx).value();
        (!text.trim().is_empty() || !self.attachments.is_empty()) && !self.is_generating
    }

    /// `handleSend`.
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_send(cx) {
            return;
        }
        let text = self.input.read(cx).value().trim().to_owned();
        let attachments = std::mem::take(&mut self.attachments);
        self.input.update(cx, |input, cx| input.clear(cx));
        cx.notify();
        if let Some(handler) = self.on_send_message.clone() {
            self.defer(window, cx, move |window, cx| handler(&text, &attachments, window, cx));
        }
    }

    /// `handleFileSelect`, from the system's file dialog.
    fn pick_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await {
                this.update(cx, |this, cx| this.add_files(paths, cx)).ok();
            }
        })
        .detach();
    }

    fn add_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_millis());
        for (index, path) in paths.into_iter().enumerate() {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let size = std::fs::metadata(&path).map_or(0, |metadata| metadata.len());
            let kind = if mime_of(&name).starts_with("image/") {
                ChatAttachmentKind::Image
            } else {
                ChatAttachmentKind::File
            };
            self.attachments.push(
                ChatAttachment::new(format!("att-{now}-{index}"), name)
                    .size(format!("{} KB", to_fixed(size as f64 / 1024., 1)))
                    .kind(kind)
                    .url(path.to_string_lossy().into_owned()),
            );
        }
        cx.notify();
    }

    fn copy(&mut self, name: String, text: String, window: &mut Window, cx: &mut Context<Self>) {
        cx.write_clipboard(gpui::ClipboardKind::Standard, ClipboardItem::new_string(text));
        let key = name.clone();
        let reset = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            this.update(cx, |this, cx| {
                this.copied.remove(&key);
                cx.notify();
            })
            .ok();
        });
        self.copied.insert(name, reset);
        cx.notify();
    }

    fn on_input(&mut self, _: &Entity<TextInput>, event: &TextInputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            TextInputEvent::Enter => self.send(window, cx),
            TextInputEvent::Change | TextInputEvent::Focus | TextInputEvent::Blur => cx.notify(),
            _ => {}
        }
    }

    /// How far the mouse is over `name`, over 150ms when its colors move (`transition-colors`).
    fn lit(&self, name: &str, animated: bool, window: &mut Window, cx: &mut App) -> f32 {
        let target = if self.hovered.as_deref() == Some(name) { 1. } else { 0. };
        if animated {
            motion::animate(window, cx, self.key(format!("lit-{name}")), target, Tween::TAILWIND)
        } else {
            target
        }
    }

    /// The outline of the button `name` while a key has focused it, outside its border `border` wide.
    #[allow(clippy::too_many_arguments)]
    fn ring(
        &self,
        name: &str,
        radius: gpui::Pixels,
        border: f32,
        ring: Ring,
        theme: &Theme,
        window: &Window,
        cx: &App,
    ) -> Option<Div> {
        let handle = self.focus.get(name)?;
        is_focus_visible(handle, window, cx).then(|| match ring {
            Ring::Accent => outline_with_border(radius, border, 1., 1., theme.accent_ring),
            Ring::Page => outline_with_border(radius, border, 2., 2., theme.indicator_active),
        })
    }

    /// Makes `element` a button: hover, and a click (Enter and Space click it while it has the focus).
    fn button(
        &mut self,
        element: Stateful<Div>,
        name: &str,
        enabled: bool,
        press: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let hover_name = name.to_owned();
        let element = element.on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            if *hovered {
                this.hovered = Some(hover_name.clone());
            } else if this.hovered.as_deref() == Some(hover_name.as_str()) {
                this.hovered = None;
            }
            cx.notify();
        }));
        if !enabled {
            return element;
        }
        let handle = self.focus_handle(name, cx);
        element
            .track_focus(&handle)
            .cursor_pointer()
            .on_click(cx.listener(move |this, event, window, cx| {
                if accepts_click(&handle, event, cx) {
                    press(this, window, cx)
                }
            }))
    }
}

impl Chat {
    /// `ChatSidebar`'s panel: `New Conversation` and the threads under their headings.
    fn sidebar(&mut self, wide: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let line = tone(dark, hex(NEUTRAL_200).opacity(0.8), hex(NEUTRAL_800));

        let raised = tone(dark, gpui::white(), hex(NEUTRAL_800));
        let raised_hover = tone(dark, hex(NEUTRAL_100), hex(NEUTRAL_700));
        let lit = self.lit("new-chat", true, window, cx);
        let new_chat = div()
            .id(self.key("new-chat"))
            .relative()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .py_2()
            .px_3()
            .rounded(theme.rounded_xl())
            .border_1()
            .border_color(line)
            .bg(motion::mix_css(raised, raised_hover, lit))
            .tw_shadow_xs()
            .tw_text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.text_primary)
            .child(Icon::new(IconName::Plus).size(px(14.)).color(theme.text_primary))
            .child("New Conversation")
            .children(self.ring("new-chat", theme.rounded_xl(), 1., Ring::Accent, &theme, window, cx));
        let new_chat = self.button(
            new_chat,
            "new-chat",
            true,
            |this, window, cx| {
                if let Some(handler) = this.on_new_chat.clone() {
                    this.defer(window, cx, move |window, cx| handler(window, cx));
                }
                this.sidebar_open = false;
                cx.notify();
            },
            cx,
        );

        let close = (!wide).then(|| {
            let lit = self.lit("close-sidebar", true, window, cx);
            let ink = motion::mix_css(theme.text_muted, theme.text_primary, lit);
            let close = div()
                .id(self.key("close-sidebar"))
                .relative()
                .p_2()
                .rounded(theme.rounded_xl())
                .border_1()
                .border_color(line)
                .bg(motion::mix_css(raised, raised_hover, lit))
                .tw_shadow_xs()
                .child(Icon::new(IconName::X).size(px(14.)).color(ink))
                .children(self.ring(
                    "close-sidebar",
                    theme.rounded_xl(),
                    1.,
                    Ring::Accent,
                    &theme,
                    window,
                    cx,
                ));
            self.button(
                close,
                "close-sidebar",
                true,
                |this, _, cx| {
                    this.sidebar_open = false;
                    cx.notify();
                },
                cx,
            )
        });

        let active_id = self.active_thread_id.clone();
        let threads = self.threads.clone();
        let threads_bar_id = self.key("threads-scrollbar");
        let threads_bar = Scrollbar::shown(&self.threads_scroll, true);
        let groups: Vec<AnyElement> = group_threads(&threads)
            .into_iter()
            .map(|(title, list)| {
                let items: Vec<AnyElement> = list
                    .into_iter()
                    .map(|thread| {
                        let name = format!("thread-{}", thread.id);
                        let active = Some(&thread.id) == active_id.as_ref();
                        let lit = self.lit(&name, true, window, cx);
                        let ink = if active {
                            theme.text_primary
                        } else {
                            motion::mix_css(theme.text_secondary, theme.text_primary, lit)
                        };
                        let hover = tone(dark, hex(NEUTRAL_100).opacity(0.6), hex(NEUTRAL_800).opacity(0.4));
                        let item = div()
                            .id(self.key(name.clone()))
                            .relative()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_2p5()
                            .py_1p5()
                            .rounded(theme.rounded_lg())
                            .tw_text_xs()
                            .text_color(ink)
                            .map(|item| {
                                if active {
                                    item.bg(tone(dark, gpui::white(), hex(NEUTRAL_800)))
                                        .font_weight(FontWeight::MEDIUM)
                                        .border_1()
                                        .border_color(tone(dark, hex(NEUTRAL_200).opacity(0.8), hex(NEUTRAL_700)))
                                        .tw_shadow_xs()
                                } else {
                                    item.bg(hover.opacity(lit))
                                }
                            })
                            .child(Icon::new(IconName::MessageSquare).size(px(14.)).color(ink.opacity(0.5)))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .child(TruncatedText::new(thread.title.clone())),
                            )
                            .children(self.ring(
                                &name,
                                theme.rounded_lg(),
                                if active { 1. } else { 0. },
                                Ring::Accent,
                                &theme,
                                window,
                                cx,
                            ));
                        let id = thread.id.clone();
                        self.button(
                            item,
                            &name,
                            true,
                            move |this, window, cx| {
                                if let Some(handler) = this.on_select_thread.clone() {
                                    let id = id.clone();
                                    this.defer(window, cx, move |window, cx| handler(&id, window, cx));
                                }
                                this.sidebar_open = false;
                                cx.notify();
                            },
                            cx,
                        )
                        .into_any_element()
                    })
                    .collect();
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .px_2()
                            .text_size(px(10.))
                            .line_height(px(40. / 3.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text_muted)
                            .child(TrackedText::new(title.to_uppercase(), 0.05)),
                    )
                    .children(items)
                    .into_any_element()
            })
            .collect();

        div()
            .w(px(256.))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(line)
            .bg(tone(dark, hex(NEUTRAL_50).opacity(0.9), hex(NEUTRAL_900).opacity(0.7)))
            .child(
                div()
                    .p_3()
                    .border_b_1()
                    .border_color(line)
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(new_chat)
                    .children(close),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id(self.key("threads"))
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.threads_scroll)
                            .p_2p5()
                            // Chrome takes the scrollbar's width from the list's content.
                            .when(threads_bar, |list| list.pr(px(10. + scrollbar::WIDTH)))
                            .flex()
                            .flex_col()
                            .gap_3()
                            .tw_text_xs()
                            .children(groups),
                    )
                    .when(threads_bar, |parent| {
                        parent.child(Scrollbar::new(threads_bar_id.clone(), &self.threads_scroll, true))
                    })
                    .child(scrollbar::watch_overflow(
                        threads_bar_id,
                        &self.threads_scroll,
                        true,
                        threads_bar,
                        window,
                        cx,
                    )),
            )
    }

    /// `ChatHeader`.
    fn header(&mut self, wide: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let sm = window.viewport_size().width >= BREAKPOINT_SM;
        let line = tone(dark, hex(NEUTRAL_200).opacity(0.8), hex(NEUTRAL_800));
        let soft = tone(dark, hex(NEUTRAL_100).opacity(0.6), hex(NEUTRAL_900).opacity(0.6));

        let menu = (!self.threads.is_empty() && !wide).then(|| {
            let lit = self.lit("menu", false, window, cx);
            let menu = div()
                .id(self.key("menu"))
                .relative()
                .p_1p5()
                .rounded(theme.rounded_lg())
                .border_1()
                .border_color(line)
                .bg(soft)
                .child(Icon::new(IconName::Menu).size(px(16.)).color(motion::mix_css(
                    theme.text_muted,
                    theme.text_primary,
                    lit,
                )))
                .children(self.ring("menu", theme.rounded_lg(), 1., Ring::Accent, &theme, window, cx));
            self.button(
                menu,
                "menu",
                true,
                |this, _, cx| {
                    this.sidebar_open = !this.sidebar_open;
                    cx.notify();
                },
                cx,
            )
        });

        let clear = self.on_clear_chat.is_some().then(|| {
            let lit = self.lit("clear", true, window, cx);
            let clear = div()
                .id(self.key("clear"))
                .relative()
                .p_1p5()
                .rounded(theme.rounded_lg())
                .border_1()
                .border_color(motion::mix_css(
                    line,
                    tone(dark, hex(NEUTRAL_300), hex(NEUTRAL_700)),
                    lit,
                ))
                .bg(soft)
                .child(Icon::new(IconName::Trash2).size(px(14.)).color(motion::mix_css(
                    theme.text_muted,
                    theme.text_primary,
                    lit,
                )))
                .children(self.ring("clear", theme.rounded_lg(), 1., Ring::Accent, &theme, window, cx));
            self.button(
                clear,
                "clear",
                true,
                |this, window, cx| {
                    if let Some(handler) = this.on_clear_chat.clone() {
                        this.defer(window, cx, move |window, cx| handler(window, cx));
                    }
                },
                cx,
            )
        });

        div()
            .flex_none()
            .px(px(if sm { 16. } else { 14. }))
            .py(px(if sm { 12. } else { 10. }))
            .border_b_1()
            .border_color(line)
            .bg(tone(dark, gpui::white(), hex(0x121214)))
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2p5()
                    .min_w_0()
                    .children(menu)
                    .child(
                        div()
                            .size_7()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(theme.rounded_lg())
                            .bg(tone(dark, hex(NEUTRAL_100), hex(NEUTRAL_800)))
                            .border_1()
                            .border_color(tone(dark, hex(NEUTRAL_200), hex(NEUTRAL_700)))
                            .tw_shadow_xs()
                            .child(Icon::new(IconName::Bot).size(px(16.)).color(theme.text_primary)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .tw_text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.text_primary)
                                            .child(TruncatedText::new(self.title.clone())),
                                    )
                                    .children(self.model_badge.clone().map(|badge| {
                                        div()
                                            .flex_none()
                                            .rounded(theme.rounded_md())
                                            .border_1()
                                            .border_color(line)
                                            .bg(soft)
                                            .px_1p5()
                                            .py_0p5()
                                            .text_size(px(10.))
                                            .text_color(theme.text_muted)
                                            .child(badge)
                                    })),
                            )
                            .children(self.subtitle.clone().map(|subtitle| {
                                div()
                                    .truncate()
                                    .text_size(px(10.))
                                    .line_height(px(15.))
                                    .text_color(theme.text_muted)
                                    .child(TruncatedText::new(subtitle))
                            })),
                    ),
            )
            .children(clear)
    }

    /// `ChatMessages`: the list, or the placeholder while it is empty.
    fn message_list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let sm = window.viewport_size().width >= BREAKPOINT_SM;
        if self.messages.is_empty() {
            self.scroll_from = None;
            let placeholder = match self.empty_placeholder.clone() {
                Some(build) => build(window, cx),
                None => div()
                    .max_w(px(320.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(
                        div()
                            .size_10()
                            .mb_3()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(theme.rounded_2xl())
                            .bg(tone(dark, hex(NEUTRAL_100), hex(NEUTRAL_800)))
                            .border_1()
                            .border_color(tone(dark, hex(NEUTRAL_200), hex(NEUTRAL_700)))
                            .tw_shadow_xs()
                            .child(Icon::new(IconName::Sparkles).size(px(16.)).color(theme.text_primary)),
                    )
                    .child(
                        div()
                            .mb_2()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .child("Start a conversation"),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .line_height(px(44. / 3.))
                            .text_color(theme.text_muted)
                            .child("Ask anything, request component blueprints, or run interactive code analysis."),
                    )
                    .into_any_element(),
            };
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .p(px(if sm { 32. } else { 24. }))
                .text_center()
                .tw_text_xs()
                .text_color(theme.text_muted)
                .child(placeholder)
                .into_any_element();
        }

        // `scrollIntoView({ behavior: 'smooth' })` on the end, after the messages or `isGenerating` changed.
        if let Some((from, since)) = self.scroll_from {
            let t = since.elapsed().as_secs_f32() / 0.3;
            let bottom = -f32::from(self.scroll.max_offset().y);
            let y = motion::lerp(from, bottom, Easing::EASE_IN_OUT.apply(t.min(1.)));
            self.scroll.set_offset(point(self.scroll.offset().x, px(y)));
            // One more frame after the end, so a message laid out in the last one is reached too.
            if t > 1.2 {
                self.scroll_from = None;
            } else {
                window.request_animation_frame();
            }
        }

        let messages = self.messages.clone();
        let rows: Vec<AnyElement> = messages
            .iter()
            .map(|message| self.message(message, sm, window, cx))
            .collect();
        let pad = if sm { 20. } else { 14. };
        let bar_id = self.key("messages-scrollbar");
        let shown = Scrollbar::shown(&self.scroll, true);
        let list = div()
            .id(self.key("messages"))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .p(px(pad))
            // Chrome takes the scrollbar's width from the list's content.
            .when(shown, |list| list.pr(px(pad + scrollbar::WIDTH)))
            .flex()
            .flex_col()
            .gap(px(if sm { 16. } else { 12. }))
            .children(rows)
            // The `bottomRef` after the last message: the list's gap comes after it too.
            .child(div());
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(list)
            .when(shown, |parent| {
                parent.child(Scrollbar::new(bar_id.clone(), &self.scroll, true))
            })
            .child(scrollbar::watch_overflow(bar_id, &self.scroll, true, shown, window, cx))
            .into_any_element()
    }

    /// `ChatMessage`.
    fn message(
        &mut self,
        message: &ChatMessageItem,
        sm: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let user = message.role == MessageRole::User;
        let assistant = message.role == MessageRole::Assistant;
        let shown = motion::animate_from(
            window,
            cx,
            self.key(format!("message-{}", message.id)),
            0.,
            1.,
            SPRING_PHYSICS,
        );

        let avatar = div()
            .size(px(if sm { 28. } else { 24. }))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme.rounded_lg())
            .border_1()
            .tw_shadow_xs()
            .map(|avatar| {
                if user {
                    avatar
                        .bg(tone(dark, hex(NEUTRAL_900), hex(0x2c2c30)))
                        .border_color(tone(dark, hex(NEUTRAL_800), hex(NEUTRAL_700)))
                        .child(Icon::new(IconName::User).size(px(14.)).color(gpui::white()))
                } else {
                    avatar
                        .bg(tone(dark, hex(NEUTRAL_100), hex(0x1e1e22)))
                        .border_color(tone(dark, hex(NEUTRAL_200), hex(NEUTRAL_700)))
                        .child(Icon::new(IconName::Bot).size(px(14.)).color(theme.text_primary))
                }
            });

        let author: SharedString = message
            .author
            .clone()
            .unwrap_or_else(|| if user { "You".into() } else { "Assistant".into() });
        let meta = div()
            .flex()
            .items_center()
            .gap_1p5()
            .mb_1()
            .px_1()
            .text_size(px(10.))
            .line_height(px(40. / 3.))
            .text_color(theme.text_muted)
            .child(author)
            .children(message.timestamp.clone().map(|time| format!("\u{b7} {time}")));

        let ink = if user {
            gpui::white()
        } else {
            tone(dark, hex(NEUTRAL_900), hex(0xf4f4f5))
        };
        let attachments = (!message.attachments.is_empty()).then(|| {
            div()
                .flex()
                .flex_wrap()
                .gap_1p5()
                .mb_2()
                .pb_2()
                .border_b_1()
                .border_color(theme.border.opacity(0.4))
                .children(message.attachments.iter().map(|attachment| {
                    let icon = if attachment.kind == Some(ChatAttachmentKind::Image) {
                        IconName::Image
                    } else {
                        IconName::FileText
                    };
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .px_2()
                        .py_1()
                        .rounded(theme.rounded_md())
                        .bg(theme.surface)
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(10.))
                        .line_height(px(16.25))
                        .text_color(theme.text_primary)
                        .child(Icon::new(icon).size(px(12.)).color(theme.text_muted))
                        .child(
                            div()
                                .max_w(px(120.))
                                .truncate()
                                .child(TruncatedText::new(attachment.name.clone())),
                        )
                        .children(
                            attachment
                                .size
                                .clone()
                                .map(|size| div().text_color(theme.text_muted).child(format!("({size})"))),
                        )
                }))
        });

        let content = self.content(message, ink, window, cx);
        // `animate-pulse`: down to half and back, every 2s.
        let cursor = (message.status == Some(MessageStatus::Streaming)).then(|| {
            div()
                .h(px(19.5))
                .child(div().ml_1().mt(px(2.)).w(px(6.)).h(px(12.)).bg(ink).with_animation(
                    self.key(format!("cursor-{}", message.id)),
                    Animation::new(Duration::from_secs(2)).repeat(),
                    |cursor, t| {
                        cursor.opacity(motion::keyframes(
                            &[1., 0.5, 1.],
                            t,
                            Easing::CubicBezier(0.4, 0., 0.6, 1.),
                        ))
                    },
                ))
        });
        let failed = (message.status == Some(MessageStatus::Failed)).then(|| {
            let retry = self.on_retry.clone().map(|handler| {
                let name = format!("retry-{}", message.id);
                let lit = self.lit(&name, false, window, cx);
                let retry = div()
                    .id(self.key(name.clone()))
                    .relative()
                    .ml_1()
                    .text_color(motion::mix_css(theme.text_primary, gpui::white(), lit))
                    .child(StyledText::new("Retry").with_highlights([(
                        0..5,
                        HighlightStyle {
                            underline: Some(gpui::UnderlineStyle {
                                thickness: px(1.),
                                color: None,
                                wavy: false,
                            }),
                            ..Default::default()
                        },
                    )]))
                    .children(self.ring(&name, px(0.), 0., Ring::Page, &theme, window, cx));
                let id = message.id.clone();
                self.button(
                    retry,
                    &name,
                    true,
                    move |this, window, cx| {
                        let handler = handler.clone();
                        let id = id.clone();
                        this.defer(window, cx, move |window, cx| handler(&id, window, cx));
                    },
                    cx,
                )
            });
            div()
                .mt_2()
                .flex()
                .items_center()
                .gap_2()
                .text_size(px(11.))
                .line_height(px(17.875))
                .text_color(hex(ROSE_500))
                .child(Icon::new(IconName::CircleAlert).size(px(14.)).color(hex(ROSE_500)))
                .child("Failed to send")
                .children(retry)
        });

        let bubble = div()
            .p(px(if sm { 14. } else { 12. }))
            .rounded(theme.rounded_2xl())
            .tw_text_xs()
            .line_height(relative(1.625))
            .overflow_hidden()
            .border_1()
            .tw_shadow_xs()
            .text_color(ink)
            .map(|bubble| {
                if user {
                    bubble
                        .rounded_tr(px(2.))
                        .bg(tone(dark, hex(NEUTRAL_900), hex(0x2c2c30)))
                        .border_color(tone(dark, gpui::transparent_black(), hex(NEUTRAL_700).opacity(0.6)))
                } else {
                    bubble
                        .rounded_tl(px(2.))
                        .bg(tone(dark, hex(NEUTRAL_100).opacity(0.8), hex(0x1e1e22)))
                        .border_color(tone(dark, hex(NEUTRAL_200).opacity(0.8), hex(NEUTRAL_800)))
                }
            })
            .children(attachments)
            .child(content)
            .children(cursor)
            .children(failed);

        let actions = (assistant && message.status != Some(MessageStatus::Streaming)).then(|| {
            let name = format!("copy-{}", message.id);
            let copied = self.copied.contains_key(&name);
            let lit = self.lit(&name, true, window, cx);
            let ground = tone(dark, hex(NEUTRAL_100), hex(NEUTRAL_800));
            let icon = if copied {
                Icon::new(IconName::Check).size(px(12.)).color(hex(EMERALD_500))
            } else {
                Icon::new(IconName::Copy).size(px(12.)).color(motion::mix_css(
                    theme.text_muted,
                    theme.text_primary,
                    lit,
                ))
            };
            let button = div()
                .id(self.key(name.clone()))
                .relative()
                .p_1()
                .rounded(theme.rounded())
                .bg(ground.opacity(lit))
                .child(icon)
                .children(self.ring(&name, theme.rounded(), 0., Ring::Accent, &theme, window, cx));
            let text = message.content.to_string();
            let copy_name = name.clone();
            let button = self.button(
                button,
                &name,
                true,
                move |this, window, cx| this.copy(copy_name.clone(), text.clone(), window, cx),
                cx,
            );
            div().flex().items_center().gap_1().mt_1().px_1().child(button)
        });

        div()
            .relative()
            .top(px(4. * (1. - shown)))
            .opacity(shown.clamp(0., 1.))
            .flex()
            .when(user, |row| row.flex_row_reverse())
            .gap(px(if sm { 12. } else { 10. }))
            .tw_text_xs()
            .child(avatar)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .max_w(relative(if sm { 0.78 } else { 0.88 }))
                    .map(|column| if user { column.items_end() } else { column.items_start() })
                    .child(meta)
                    .child(bubble)
                    .children(actions),
            )
            .into_any_element()
    }

    /// `renderChatMessageContent`.
    fn content(
        &mut self,
        message: &ChatMessageItem,
        ink: Hsla,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let content = message.content.as_ref();
        if message.role == MessageRole::User {
            return div()
                .text_color(ink)
                .child(without_final_break(content).to_owned())
                .into_any_element();
        }
        let code_style = HighlightStyle {
            color: Some(tone(dark, hex(NEUTRAL_900), hex(NEUTRAL_200))),
            background_color: Some(tone(dark, hex(NEUTRAL_200).opacity(0.8), hex(NEUTRAL_800))),
            ..Default::default()
        };
        let text = move |text: &str| {
            let mut joined = String::new();
            let mut highlights = Vec::new();
            for (part, code) in inline_parts(without_final_break(text)) {
                let start = joined.len();
                joined.push_str(&part);
                if code && !part.is_empty() {
                    highlights.push((start..joined.len(), code_style));
                }
            }
            div().child(StyledText::new(joined).with_highlights(highlights))
        };
        if !content.contains("```") {
            return text(content).into_any_element();
        }
        let parts = chunks(content);
        let count = parts.len();
        let elements: Vec<AnyElement> = parts
            .into_iter()
            .enumerate()
            .map(|(index, chunk)| match chunk {
                Chunk::Text(body) => text(&body).into_any_element(),
                Chunk::Code { language, code } => {
                    let block = self.code_block(&message.id, index, &language, &code, window, cx);
                    // `my-2`: at the ends, its margin stays inside the bubble.
                    block
                        .when(index == 0, |block| block.mt_2())
                        .when(index + 1 == count, |block| block.mb_2())
                        .into_any_element()
                }
            })
            .collect();
        div().flex().flex_col().gap_2().children(elements).into_any_element()
    }

    /// `ChatCodeBlock`.
    fn code_block(
        &mut self,
        message: &SharedString,
        index: usize,
        language: &str,
        code: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let name = format!("code-{message}-{index}");
        let copied = self.copied.contains_key(&name);
        let lit = self.lit(&name, true, window, cx);
        let ink = motion::mix_css(hex(NEUTRAL_400), gpui::white(), lit);
        let copy = div()
            .id(self.key(name.clone()))
            .relative()
            .flex()
            .items_center()
            .gap_1()
            .text_color(ink)
            .child(if copied {
                Icon::new(IconName::Check).size(px(12.)).color(hex(EMERALD_400))
            } else {
                Icon::new(IconName::Copy).size(px(12.)).color(ink)
            })
            .child(if copied { "Copied" } else { "Copy" })
            .children(self.ring(&name, px(0.), 0., Ring::Page, &theme, window, cx));
        let text = code.to_owned();
        let copy_name = name.clone();
        let copy = self.button(
            copy,
            &name,
            true,
            move |this, window, cx| this.copy(copy_name.clone(), text.clone(), window, cx),
            cx,
        );
        let language = if language.is_empty() {
            "CODE".to_owned()
        } else {
            language.to_uppercase()
        };
        let scroll = window
            .use_keyed_state(self.key(format!("{name}-scroll-handle")), cx, |_, _| {
                ScrollHandle::new()
            })
            .read(cx)
            .clone();
        let bar_id = self.key(format!("{name}-scrollbar"));
        let shown = Scrollbar::shown(&scroll, false);
        // The `<pre>` is the block's last box: the block's `overflow-hidden` cuts the bar by its corners inside its
        // border.
        let corner = theme.rounded_xl() - px(1.);
        div()
            .rounded(theme.rounded_xl())
            .border_1()
            .border_color(tone(dark, hex(NEUTRAL_300), hex(NEUTRAL_800)))
            .bg(hex(NEUTRAL_900))
            .text_color(hex(NEUTRAL_100))
            .overflow_hidden()
            .tw_shadow_xs()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_1p5()
                    // GPUI's `overflow_hidden` cuts square: the header keeps the block's corners itself.
                    .rounded_t(theme.rounded_xl() - px(1.))
                    .bg(hex(NEUTRAL_950).opacity(0.8))
                    .border_b_1()
                    .border_color(hex(NEUTRAL_800))
                    .text_size(px(10.))
                    .line_height(px(16.25))
                    .text_color(hex(NEUTRAL_400))
                    .child(
                        div()
                            .text_size(px(9.))
                            .line_height(px(14.625))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(TrackedText::new(language, 0.05)),
                    )
                    .child(copy),
            )
            .child(
                div()
                    .id(self.key(format!("{name}-scroll")))
                    .max_w_full()
                    .overflow_x_scroll()
                    .track_scroll(&scroll)
                    .p_3()
                    // Chrome adds the scrollbar's height to the box's.
                    .when(shown, |code| code.pb(px(12. + scrollbar::WIDTH)))
                    .text_size(px(11.))
                    .line_height(px(17.875))
                    .text_color(hex(NEUTRAL_200))
                    // The `<code>` in the `<pre>`: Tailwind's preflight sets it in the mono font, over `font-sans`.
                    .child(
                        div()
                            .whitespace_nowrap()
                            .font_family(theme.font_mono.clone())
                            .child(without_final_break(code).to_owned()),
                    ),
            )
            .when(shown, |block| {
                block.child(
                    Scrollbar::new(bar_id.clone(), &scroll, false)
                        .corner(corner)
                        .end_corner(corner),
                )
            })
            .child(scrollbar::watch_overflow(bar_id, &scroll, false, shown, window, cx))
    }

    /// `ChatComposer`.
    fn composer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let sm = window.viewport_size().width >= BREAKPOINT_SM;
        let line = tone(dark, hex(NEUTRAL_200).opacity(0.8), hex(NEUTRAL_800));

        if !self.attachments.is_empty() {
            self.last_attachments = self.attachments.clone();
        }
        let row = motion::presence(
            window,
            cx,
            self.key("chips"),
            !self.attachments.is_empty(),
            SPRING_PHYSICS,
        );
        let chips = row.map(|row| {
            let shown = self.last_attachments.clone();
            let chips: Vec<AnyElement> = shown
                .iter()
                .map(|attachment| {
                    let name = format!("chip-{}", attachment.id);
                    let lit = self.lit(&name, false, window, cx);
                    let remove = div()
                        .id(self.key(name.clone()))
                        .relative()
                        .ml_1()
                        .p_0p5()
                        .child(Icon::new(IconName::X).size(px(12.)).color(motion::mix_css(
                            theme.text_muted,
                            theme.text_primary,
                            lit,
                        )))
                        .children(self.ring(&name, px(0.), 0., Ring::Page, &theme, window, cx));
                    let id = attachment.id.clone();
                    let remove = self.button(
                        remove,
                        &name,
                        true,
                        move |this, _, cx| {
                            this.attachments.retain(|attachment| attachment.id != id);
                            cx.notify();
                        },
                        cx,
                    );
                    let icon = if attachment.kind == Some(ChatAttachmentKind::Image) {
                        IconName::Image
                    } else {
                        IconName::FileText
                    };
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .px_2()
                        .py_0p5()
                        .rounded(theme.rounded_lg())
                        .bg(tone(dark, hex(NEUTRAL_100), hex(NEUTRAL_800)))
                        .border_1()
                        .border_color(tone(dark, hex(NEUTRAL_200), hex(NEUTRAL_700)))
                        .text_size(px(10.))
                        .line_height(px(15.))
                        .text_color(theme.text_primary)
                        .child(Icon::new(icon).size(px(12.)).color(theme.text_primary))
                        .child(
                            div()
                                .max_w(px(110.))
                                .truncate()
                                .child(TruncatedText::new(attachment.name.clone())),
                        )
                        .child(remove)
                        .into_any_element()
                })
                .collect();
            div().mb_2().opacity(row.clamp(0., 1.)).child(auto_height(
                window,
                cx,
                self.key("chips-height"),
                row,
                div().flex().flex_wrap().gap_1p5().children(chips),
            ))
        });
        if chips.is_none() {
            self.last_attachments.clear();
        }

        let focused = self.input.read(cx).is_focused(window);
        let edge = motion::animate(
            window,
            cx,
            self.key("edge"),
            if focused { 1. } else { 0. },
            Tween::TAILWIND,
        );
        let input = self.input.clone();
        let field = div()
            .relative()
            .w_full()
            .px_2()
            .py_1()
            // The line box a browser puts around the inline `<textarea>`: the parent's 16px text on a 24px line
            // reaches 6.5px under it.
            .mb(px(6.5))
            .map(|field| if sm { field.tw_text_sm() } else { field.tw_text_xs() })
            .line_height(relative(1.625))
            .text_color(theme.text_primary)
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                input.update(cx, |input, cx| input.focus(window, cx))
            })
            .child(self.input.clone())
            // `focus-visible:ring-2`: a text field shows it whenever it has the focus.
            .when(focused, |field| {
                field.child(outline(px(0.), 2., 0., theme.indicator_active))
            });

        let attach = self.allow_attachments.then(|| {
            let lit = self.lit("attach", true, window, cx);
            let ground = tone(dark, hex(NEUTRAL_100), hex(NEUTRAL_800));
            let attach = div()
                .id(self.key("attach"))
                .relative()
                .p_1p5()
                .rounded(theme.rounded_lg())
                .bg(ground.opacity(lit))
                .child(Icon::new(IconName::Paperclip).size(px(14.)).color(motion::mix_css(
                    theme.text_muted,
                    theme.text_primary,
                    lit,
                )))
                .children(self.ring("attach", theme.rounded_lg(), 0., Ring::Accent, &theme, window, cx));
            self.button(attach, "attach", true, Self::pick_files, cx)
        });

        let enabled = self.can_send(cx);
        let lit = self.lit("send", true, window, cx);
        let opacity = motion::animate(
            window,
            cx,
            self.key("send-opacity"),
            if !enabled { 0.3 } else { 1. - 0.1 * lit },
            Tween::TAILWIND,
        );
        let (ground, ink) = match self.accent_color {
            Some(accent) => (accent, gpui::white()),
            None => (theme.text_primary, theme.bg),
        };
        let icon = if self.is_generating {
            Icon::new(IconName::RotateCw)
                .size(px(14.))
                .color(ink)
                .with_animation(
                    self.key("spin"),
                    Animation::new(Duration::from_secs(1)).repeat(),
                    |icon, t| icon.rotate(radians(t * std::f32::consts::TAU)),
                )
                .into_any_element()
        } else {
            Icon::new(IconName::Send).size(px(14.)).color(ink).into_any_element()
        };
        let send = div()
            .id(self.key("send"))
            .relative()
            .flex()
            .items_center()
            .gap_1p5()
            .px_3()
            .py_1p5()
            .rounded(theme.rounded_lg())
            .bg(ground)
            .text_color(ink)
            .font_weight(FontWeight::SEMIBOLD)
            .tw_text_xs()
            .tw_shadow_xs()
            .opacity(opacity)
            .when(!enabled, |send| send.cursor_not_allowed())
            .child(icon)
            .child("Send")
            .when(enabled, |send| {
                send.children(self.ring("send", theme.rounded_lg(), 0., Ring::Accent, &theme, window, cx))
            });
        let send = self.button(send, "send", enabled, Self::send, cx);

        div()
            .flex_none()
            .p(px(if sm { 16. } else { 8. }))
            .border_t_1()
            .border_color(line)
            .bg(tone(dark, gpui::white(), hex(0x121214)))
            .children(chips)
            .child(
                div()
                    .relative()
                    .rounded(theme.rounded_xl())
                    .border_1()
                    .border_color(motion::mix_css(
                        line,
                        tone(dark, hex(NEUTRAL_400), hex(NEUTRAL_600)),
                        edge,
                    ))
                    .bg(tone(dark, hex(NEUTRAL_50).opacity(0.6), hex(NEUTRAL_900).opacity(0.6)))
                    .p(px(if sm { 8. } else { 6. }))
                    .tw_shadow_xs()
                    .child(field)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .pt_1p5()
                            .px_1()
                            .border_t_1()
                            .border_color(tone(dark, hex(NEUTRAL_200).opacity(0.6), hex(NEUTRAL_800).opacity(0.6)))
                            .tw_text_xs()
                            .child(div().flex().items_center().gap_1p5().children(attach).when(sm, |left| {
                                left.child(
                                    div()
                                        .text_size(px(10.))
                                        .line_height(px(40. / 3.))
                                        .text_color(theme.text_muted)
                                        .child("Return to send, Shift+Return for newline"),
                                )
                            }))
                            .child(send),
                    ),
            )
    }
}

impl Render for Chat {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let width = window.viewport_size().width;
        let sm = width >= BREAKPOINT_SM;
        let wide = width >= BREAKPOINT_MD;

        let placeholder = self.placeholder.clone();
        let muted = theme.text_muted;
        self.input.update(cx, |input, cx| {
            input.set_placeholder_color(muted);
            if *input.placeholder_text() != placeholder {
                input.set_placeholder(placeholder, cx);
            }
        });

        let has_threads = !self.threads.is_empty();
        // GPUI's `overflow_hidden` cuts square: the parts with a ground keep the card's corners themselves.
        let inner = theme.rounded_2xl() - px(1.);
        let docked = (has_threads && wide).then(|| self.sidebar(true, window, cx).rounded_l(inner));
        let has_docked = docked.is_some();
        // On a narrow window the sidebar slides in over everything (`fixed`, `transition-transform` 200ms).
        let slide = motion::animate(
            window,
            cx,
            self.key("sidebar"),
            if self.sidebar_open { 1. } else { 0. },
            Tween::tailwind(0.2),
        );
        let drawer = (has_threads && !wide && (self.sidebar_open || slide > 0.)).then(|| {
            let panel = self.sidebar(false, window, cx);
            let open = self.sidebar_open;
            let size = window.viewport_size();
            overlay(
                window,
                div()
                    .size_full()
                    .when(open, |layer| {
                        layer.child(
                            div()
                                .id(self.key("backdrop"))
                                .absolute()
                                .inset_0()
                                .bg(gpui::black().opacity(0.4))
                                .occlude()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.sidebar_open = false;
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        div()
                            .id(self.key("drawer"))
                            .absolute()
                            .top_0()
                            .left(px(-256. * (1. - slide)))
                            .h(size.height)
                            .occlude()
                            .font_family(theme.font_sans.clone())
                            .line_height(relative(1.5))
                            .text_color(theme.text_primary)
                            .when(open, |panel| panel.shadow(theme.shadow_elevated.clone()))
                            .child(panel),
                    ),
            )
        });

        let header = self.header(wide, window, cx);
        let list = self.message_list(window, cx);
        let composer = self
            .composer(window, cx)
            .rounded_br(inner)
            .when(!has_docked, |composer| composer.rounded_bl(inner));
        let column_corners = |column: Div| {
            if has_docked {
                column.rounded_r(inner)
            } else {
                column.rounded(inner)
            }
        };

        div()
            .id(self.key("root"))
            .w_full()
            .h(px(if sm { 600. } else { 500. }))
            .flex()
            .rounded(theme.rounded_2xl())
            .border_1()
            .border_color(tone(dark, hex(NEUTRAL_200).opacity(0.8), hex(NEUTRAL_800)))
            .bg(tone(dark, gpui::white(), hex(0x121214)))
            .text_color(theme.text_primary)
            .shadow(vec![shadow(0., 1., 2., 0., gpui::black().opacity(0.04))])
            .overflow_hidden()
            .font_family(theme.font_sans.clone())
            .line_height(relative(1.5))
            .children(docked)
            .child(
                column_corners(div())
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .bg(tone(dark, gpui::white(), hex(0x121214)))
                    .child(header)
                    .child(list)
                    .child(composer),
            )
            .children(drawer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Code fences split a message; an unclosed one still makes a block, and a fence takes `text` without a language.
    #[test]
    fn messages_split_at_code_fences() {
        let content = "Look:\n\n```tsx\n<A />\n```\n\nDone.";
        assert_eq!(
            chunks(content),
            vec![
                Chunk::Text("Look:\n".into()),
                Chunk::Code {
                    language: "tsx".into(),
                    code: "<A />".into()
                },
                Chunk::Text("\nDone.".into()),
            ]
        );
        assert_eq!(
            chunks("a\n  ```\nx"),
            vec![
                Chunk::Text("a".into()),
                Chunk::Code {
                    language: "text".into(),
                    code: "x".into()
                }
            ]
        );
        // `codeLines` holds one empty line there, which `length > 0` counts.
        assert_eq!(
            chunks("```js\n"),
            vec![Chunk::Code {
                language: "js".into(),
                code: String::new()
            }]
        );
    }

    // As JavaScript's `split` with a capture: the parts between, then each match.
    #[test]
    fn inline_code_splits_as_javascript_does() {
        let parts = inline_parts("Use `npm i` then `x`.");
        assert_eq!(
            parts,
            vec![
                ("Use ".into(), false),
                ("npm i".into(), true),
                (" then ".into(), false),
                ("x".into(), true),
                (".".into(), false),
            ]
        );
        assert_eq!(inline_parts("a `` b"), vec![("a `` b".into(), false)]);
        assert_eq!(inline_parts("`"), vec![(String::new(), true)]);
    }

    // `Object.entries` puts array-index keys first.
    #[test]
    fn threads_group_in_object_order() {
        let threads = [
            ChatConversationThread::new("a", "A", "").group("Yesterday"),
            ChatConversationThread::new("b", "B", ""),
            ChatConversationThread::new("c", "C", "").group("2024"),
            ChatConversationThread::new("d", "D", "").group("Yesterday"),
            ChatConversationThread::new("e", "E", "").group("07"),
        ];
        let groups: Vec<(String, Vec<&str>)> = group_threads(&threads)
            .into_iter()
            .map(|(name, list)| (name.to_string(), list.iter().map(|thread| thread.id.as_ref()).collect()))
            .collect();
        assert_eq!(
            groups,
            vec![
                ("2024".into(), vec!["c"]),
                ("Yesterday".into(), vec!["a", "d"]),
                ("Today".into(), vec!["b"]),
                ("07".into(), vec!["e"]),
            ]
        );
    }
}
