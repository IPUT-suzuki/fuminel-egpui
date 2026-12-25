//! EasyUI's Prompt Input (<https://easyui.site/components/prompt-input>): the chat composer. Its text field grows and
//! shrinks with a spring as lines come and go; files attach by a button or by dropping them on it, as chips; a small
//! model picker sits in the toolbar; and the send button turns into a stop button, ringed by a turning arc and a soft
//! glow, while a reply streams.
//!
//! It is a view, as its text field is a [`TextInput`]:
//!
//! ```no_run
//! use egpui::prompt_input::PromptInput;
//! use gpui::{Context, Entity, Window, prelude::*};
//!
//! struct Chat {
//!     composer: Entity<PromptInput>,
//! }
//!
//! impl Chat {
//!     fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
//!         let composer = cx.new(|cx| {
//!             PromptInput::new(window, cx).on_send(|payload, _, _| {
//!                 println!("{}", payload.text);
//!                 true
//!             })
//!         });
//!         Self { composer }
//!     }
//! }
//! # impl Render for Chat {
//! #     fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { self.composer.clone() }
//! # }
//! ```
//!
//! # EasyUI との違い
//!
//! - `onSend` returns whether it took the message: `false` (EasyUI's throw or reject) puts it back in the box. It,
//!   `onStop` and `onModelChange` run after the composer's own update, so they may call
//!   [`PromptInput::set_streaming`] and the other setters.
//! - A file is a path ([`PromptSubmit::files`]); its type comes from its extension. The system's file dialog does not
//!   filter by `accept` (GPUI's has no filter); a file that does not match is refused after, as EasyUI refuses a
//!   dropped one. Pasting files is left out: GPUI's clipboard gives images, not files, and the text field pastes its
//!   own text.
//! - Alt+Enter sends, as the field sends on any Enter without Shift.
//! - The glow (a blurred conic gradient) is four colored, blurred shadows, one on each side, in the gradient's colors.
//! - `transform: scale` is left out where it only presses (`active:scale-*`, `whileTap`) and on the chips and the
//!   picker's list (which only fade); the stop square, the arrow and the ring change their size instead.
//! - The chips do not glide to their new places when one leaves (`layout`).
//! - The drop overlay's `backdrop-blur-sm` is left out (its ground is nearly opaque). `ring-dashed` is no Tailwind
//!   class, so its ring is solid, as in EasyUI.
//! - The card's `ring-1` and `focus-within` ring do not show, as in EasyUI: its inline `boxShadow` replaces them.
//! - `safeArea` pads nothing: GPUI windows have no safe area.
//! - A button that a key moved the focus to shows `focusRing`'s ring and, around it, the page's `:focus-visible`
//!   outline, which EasyUI's `outline-none` does not take away; so does the model list when a key opened it. The text
//!   field's outline is clipped by its box, as in EasyUI.
//! - GPUI clicks a focused button when Enter comes up, where a browser clicks on its press.
//! - The `aria-*`, `role` and `id` attributes, the screen reader hint and `className` are left out; the
//!   reduced-motion settings are not read.
//!
//! # The parts
//!
//! The view draws itself from parts that an app with its own text field and state can use alone: [`PromptFrame`] (the
//! card, its drop overlay and a slot above it), [`PromptGlow`], [`PromptField`] (the box that grows to what it holds),
//! [`PromptToolButton`], [`PromptSendButton`], [`PromptChips`], [`PromptSuggestions`] (the list of the skills after a
//! "/") and [`PromptModelList`]. Each takes its state from the caller, and the focus and the keys (Tab, Enter, Escape,
//! the arrows) are the caller's: a button takes `focusable(false)` or `focus_handle` and `on_key_down`, a list takes
//! `on_key_down` and `focus_handle`. Their `colors`, `metrics` and `selectors` change what the theme gives; none adds a
//! field to [`Theme`](crate::Theme). [`PromptStrings`] holds the words the view says itself.

mod chips;
mod field;
mod frame;
mod glow;
mod models;
mod send_button;
mod suggestions;
mod tool_button;

pub use chips::{PromptChip, PromptChips, PromptChipsColors, PromptChipsMetrics, PromptChipsSelectors};
pub use field::PromptField;
pub use frame::{PromptFrame, PromptFrameColors, PromptFrameMetrics, PromptFrameSelectors};
pub use glow::{PromptGlow, PromptGlowColors, PromptGlowMetrics, PromptGlowStyle};
pub use models::{
    PromptModelList, PromptModelListColors, PromptModelListMetrics, PromptModelListPlacement, PromptModelListSelectors,
    PromptModelRow,
};
pub use send_button::{
    PromptRingState, PromptSendButton, PromptSendButtonColors, PromptSendButtonMetrics, PromptSendButtonSelectors,
};
pub use suggestions::{
    PromptSuggestionRow, PromptSuggestions, PromptSuggestionsColors, PromptSuggestionsMetrics,
    PromptSuggestionsSelectors,
};
pub use tool_button::{
    PromptToolButton, PromptToolButtonColors, PromptToolButtonMetrics, PromptToolButtonSelectors, PromptToolState,
};

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, ElementId, Entity, ExternalPaths, FocusHandle, FontWeight, Hsla,
    IntoElement, KeyDownEvent, ParentElement, PathPromptOptions, Pixels, Render, ScrollHandle, SharedString, Styled,
    Subscription, Task, Window, div, prelude::*, px, relative, rgb,
};

use crate::focus::{self, focus_visible, outline};
use crate::icon::{Icon, IconName};
use crate::layout;
use crate::motion::{self, Tween};
use crate::path_icon::PathIcon;
use crate::tailwind::TailwindText;
use crate::tailwind::{
    BREAKPOINT_SM, NEUTRAL_100, NEUTRAL_300, NEUTRAL_400, NEUTRAL_500, NEUTRAL_600, NEUTRAL_900, ROSE_500,
};
use crate::text_input::{InputFrame, TextInput, TextInputEvent};
use crate::theme::ActiveTheme;
use crate::truncate::TruncatedText;

/// The component's own icons (`P`), drawn with round caps and joins.
const CLIP: &[&str] =
    &["m21 11.5-8.6 8.6a5.5 5.5 0 0 1-7.8-7.8l8.6-8.6a3.7 3.7 0 0 1 5.2 5.2l-8.6 8.6a1.8 1.8 0 0 1-2.6-2.6l7.9-7.9"];
const UP: &[&str] = &["M12 19V5M5.5 11.5 12 5l6.5 6.5"];
const CHECK: &[&str] = &["M5 12.5l4.5 4.5L19 7.5"];
const FILE: &[&str] = &["M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8ZM14 3v5h5"];
const CODE: &[&str] = &["m9 8-4 4 4 4M15 8l4 4-4 4"];
const TABLE: &[&str] = &["M4 5h16v14H4zM4 10h16M10 5v14"];
const ARCHIVE: &[&str] = &["M4 7h16v13H4zM3 4h18v3H3zM10 11h4"];
const PDF: &[&str] =
    &["M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8ZM14 3v5h5M8.5 15h1.8a1.2 1.2 0 0 0 0-2.4H8.5V17"];

/// The text field's padding (`py-2`), above and below.
const PAD_Y: f32 = 8.;

type Handler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;
type SendHandler = Rc<dyn Fn(&PromptSubmit, &mut Window, &mut App) -> bool + 'static>;
type ModelHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App) + 'static>;
type ElementBuilder = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement + 'static>;

/// A model of the toolbar's picker (EasyUI's `PromptModel`).
#[derive(Clone, Debug, PartialEq)]
pub struct PromptModel {
    id: SharedString,
    name: SharedString,
    description: Option<SharedString>,
    badge: Option<SharedString>,
}

impl PromptModel {
    /// The model `name`, told apart by `id`.
    pub fn new(id: impl Into<SharedString>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            description: None,
            badge: None,
        }
    }

    /// A line under the name.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// A small pill after the name, as `Fast`.
    pub fn badge(mut self, badge: impl Into<SharedString>) -> Self {
        self.badge = Some(badge.into());
        self
    }

    /// Its id.
    pub fn id(&self) -> &SharedString {
        &self.id
    }

    /// Its name.
    pub fn name(&self) -> &SharedString {
        &self.name
    }
}

/// `DEFAULT_MODELS`.
fn default_models() -> Vec<PromptModel> {
    vec![
        PromptModel::new("fast", "Fast")
            .description("Quick answers for everyday questions")
            .badge("Fast"),
        PromptModel::new("balanced", "Balanced").description("Great quality at a good speed"),
        PromptModel::new("reasoning", "Reasoning")
            .description("Thinks longer for hard problems")
            .badge("Deep"),
    ]
}

/// What a send gives (EasyUI's `PromptSubmit`).
#[derive(Clone, Debug)]
pub struct PromptSubmit {
    /// The text, trimmed.
    pub text: String,
    /// The attached files.
    pub files: Vec<PathBuf>,
    /// The model picked.
    pub model: Option<PromptModel>,
}

/// An attached file (EasyUI's `PromptAttachment`).
#[derive(Clone, Debug)]
struct Attachment {
    id: usize,
    path: PathBuf,
    name: SharedString,
    size: u64,
    mime: String,
    modified: Option<SystemTime>,
}

/// What a file is, for its chip's icon (`Kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Image,
    Pdf,
    Code,
    Data,
    Archive,
    File,
}

/// `kindOf`.
fn kind_of(name: &str, mime: &str) -> Kind {
    let name = name.to_lowercase();
    let ends = |extensions: &[&str]| {
        extensions
            .iter()
            .any(|extension| name.ends_with(&format!(".{extension}")))
    };
    if mime.starts_with("image/") {
        Kind::Image
    } else if mime == "application/pdf" || name.ends_with(".pdf") {
        Kind::Pdf
    } else if ends(&["zip", "tar", "gz", "rar", "7z"]) {
        Kind::Archive
    } else if ends(&["csv", "xls", "xlsx", "json", "tsv"]) {
        Kind::Data
    } else if ends(&[
        "ts", "tsx", "js", "jsx", "py", "rb", "go", "rs", "java", "c", "cpp", "cs", "php", "sh", "html", "css", "md",
        "txt", "yml", "yaml", "sql",
    ]) || mime.starts_with("text/")
    {
        Kind::Code
    } else {
        Kind::File
    }
}

/// The MIME type a browser gives a file of this name, for the extensions that `kindOf` and `accept` look at.
pub(crate) fn mime_of(name: &str) -> &'static str {
    let extension = Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();
    match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "avif" => "image/avif",
        "heic" => "image/heic",
        "pdf" => "application/pdf",
        "json" => "application/json",
        "zip" => "application/zip",
        "gz" => "application/gzip",
        "txt" => "text/plain",
        "csv" => "text/csv",
        "md" => "text/markdown",
        "html" => "text/html",
        "css" => "text/css",
        "js" => "text/javascript",
        _ => "",
    }
}

/// `matchesAccept`: whether a file passes `accept` (`image/*,.pdf`).
fn matches_accept(name: &str, mime: &str, accept: Option<&str>) -> bool {
    let Some(accept) = accept else {
        return true;
    };
    let rules: Vec<String> = accept
        .split(',')
        .map(|rule| rule.trim().to_lowercase())
        .filter(|rule| !rule.is_empty())
        .collect();
    if rules.is_empty() {
        return true;
    }
    let name = name.to_lowercase();
    let mime = mime.to_lowercase();
    rules.iter().any(|rule| {
        if rule.starts_with('.') {
            name.ends_with(rule.as_str())
        } else if let Some(prefix) = rule.strip_suffix('*').filter(|_| rule.ends_with("/*")) {
            mime.starts_with(prefix)
        } else {
            mime == *rule
        }
    })
}

/// JavaScript's `toFixed(digits)` of a positive number: the nearer of the two, the larger on a tie.
pub(crate) fn to_fixed(value: f64, digits: i32) -> String {
    let scale = 10f64.powi(digits);
    format!("{:.*}", digits as usize, (value * scale).round() / scale)
}

/// `formatBytes`.
fn format_bytes(bytes: u64) -> String {
    let n = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{} KB", to_fixed(n / 1024., if bytes < 10240 { 1 } else { 0 }))
    } else {
        format!("{} MB", to_fixed(n / 1024. / 1024., 1))
    }
}

/// The length of `text` as JavaScript counts it, in UTF-16 units.
fn js_len(text: &str) -> usize {
    text.encode_utf16().count()
}

type Say = Rc<dyn Fn(&str) -> String>;
type SayLimit = Rc<dyn Fn(&str, f64) -> String>;

/// The words the view says itself, which the caller can put in its own language. Each is EasyUI's English by default.
#[derive(Clone)]
#[non_exhaustive]
pub struct PromptStrings {
    /// What the overlay says while files are dragged over the box.
    pub drop_label: SharedString,
    /// What the footer says when the send handler does not take the message.
    pub send_failed: SharedString,
    /// The word after the Enter key in the footer's hint, when Enter sends.
    pub hint_send: SharedString,
    /// The word after Shift+Enter in the footer's hint.
    pub hint_new_line: SharedString,
    /// What the footer says of a file the limits do not take, from its name.
    pub unsupported: Say,
    /// … a file that is too large, from its name and the most it may be in MB.
    pub too_large: SayLimit,
    /// … that there are too many files, from the most there may be.
    pub too_many: Rc<dyn Fn(usize) -> String>,
    /// What follows the first of several of those, from the number of the rest (" (+2 more)").
    pub more: Rc<dyn Fn(usize) -> String>,
}

impl Default for PromptStrings {
    fn default() -> Self {
        Self {
            drop_label: "Drop files to attach".into(),
            send_failed: "Couldn't send. Your message is back in the box.".into(),
            hint_send: "to send".into(),
            hint_new_line: "new line".into(),
            unsupported: Rc::new(|name| format!("{name}: this file type isn't supported")),
            too_large: Rc::new(|name, mb| format!("{name} is over {mb} MB")),
            too_many: Rc::new(|max| format!("You can attach up to {max} files")),
            more: Rc::new(|rest| format!(" (+{rest} more)")),
        }
    }
}

/// What the footer shows on the right (`hint`).
#[derive(Clone)]
enum Hint {
    Keys,
    Hidden,
    Custom(ElementBuilder),
}

/// The text field's settings that [`TextInput`] takes only when it is made.
#[derive(Clone, PartialEq)]
struct FieldSettings {
    placeholder: SharedString,
    max_length: usize,
    max_height: f32,
    enter_to_send: bool,
    disabled: bool,
}

/// The composer. See the [module](self).
pub struct PromptInput {
    entity: usize,
    input: Entity<TextInput>,
    input_subscription: Subscription,
    field: FieldSettings,
    built: FieldSettings,
    on_send: Option<SendHandler>,
    streaming: bool,
    on_stop: Option<Handler>,
    models: Vec<PromptModel>,
    model: Option<SharedString>,
    inner_model: Option<SharedString>,
    on_model_change: Option<ModelHandler>,
    allow_attachments: bool,
    max_files: usize,
    max_file_size_mb: f64,
    accept: Option<SharedString>,
    auto_focus: bool,
    actions: Option<ElementBuilder>,
    hint: Hint,
    strings: PromptStrings,
    safe_area: bool,

    attachments: Vec<Attachment>,
    next_id: usize,
    error: Option<SharedString>,
    error_reset: Option<Task<()>>,
    history: Vec<String>,
    history_index: Option<usize>,
    draft: String,
    focus: HashMap<String, FocusHandle>,
    focused_once: bool,

    picker_open: bool,
    picker_active: usize,
    picker_typed: String,
    picker_typed_reset: Option<Task<()>>,
    picker_bounds: Bounds<Pixels>,
    picker_scroll: ScrollHandle,
}

impl PromptInput {
    /// A composer with the default models: Enter sends, files attach.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = FieldSettings {
            placeholder: "Message the assistant\u{2026}".into(),
            max_length: 8000,
            max_height: 224.,
            enter_to_send: true,
            disabled: false,
        };
        let (input, input_subscription) = Self::make_input(&field, "", window, cx);
        Self {
            entity: cx.entity_id().as_u64() as usize,
            input,
            input_subscription,
            built: field.clone(),
            field,
            on_send: None,
            streaming: false,
            on_stop: None,
            models: default_models(),
            model: None,
            inner_model: None,
            on_model_change: None,
            allow_attachments: true,
            max_files: 5,
            max_file_size_mb: 10.,
            accept: None,
            auto_focus: false,
            actions: None,
            hint: Hint::Keys,
            strings: PromptStrings::default(),
            safe_area: false,
            attachments: Vec::new(),
            next_id: 0,
            error: None,
            error_reset: None,
            history: Vec::new(),
            history_index: None,
            draft: String::new(),
            focus: HashMap::new(),
            focused_once: false,
            picker_open: false,
            picker_active: 0,
            picker_typed: String::new(),
            picker_typed_reset: None,
            picker_bounds: Bounds::default(),
            picker_scroll: ScrollHandle::new(),
        }
    }

    fn make_input(
        field: &FieldSettings,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<TextInput>, Subscription) {
        let input = cx.new(|cx| {
            TextInput::new(window, cx)
                .multiline(true)
                .submit_on_enter(field.enter_to_send)
                // `maxLength={maxLength + 400}`: the counter turns red before the field stops taking text.
                .max_length(field.max_length + 400)
                .max_height(px(field.max_height - PAD_Y * 2.))
                .placeholder(field.placeholder.clone())
                .disabled(field.disabled)
                .default_value(value)
        });
        let subscription = cx.subscribe_in(&input, window, Self::on_input);
        (input, subscription)
    }

    /// Runs `handler` with the message when it is sent; returning `false` puts the message back in the box.
    pub fn on_send(mut self, handler: impl Fn(&PromptSubmit, &mut Window, &mut App) -> bool + 'static) -> Self {
        self.on_send = Some(Rc::new(handler));
        self
    }

    /// Whether a reply is streaming: the send button is a stop button then.
    pub fn streaming(mut self, streaming: bool) -> Self {
        self.streaming = streaming;
        self
    }

    /// Sets whether a reply is streaming.
    pub fn set_streaming(&mut self, streaming: bool, cx: &mut Context<Self>) {
        self.streaming = streaming;
        cx.notify();
    }

    /// Runs `handler` when the stop button or Escape stops the reply.
    pub fn on_stop(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_stop = Some(Rc::new(handler));
        self
    }

    /// The picker's models (`Fast`, `Balanced` and `Reasoning`); none hides the picker.
    pub fn models(mut self, models: impl IntoIterator<Item = PromptModel>) -> Self {
        self.models = models.into_iter().collect();
        self
    }

    /// The picked model's id, kept by the parent (`model`).
    pub fn model(mut self, id: impl Into<SharedString>) -> Self {
        self.model = Some(id.into());
        self
    }

    /// Picks the model `id`, kept by the parent from now on.
    pub fn set_model(&mut self, id: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.model = Some(id.into());
        cx.notify();
    }

    /// The model picked at first (the first otherwise).
    pub fn default_model(mut self, id: impl Into<SharedString>) -> Self {
        self.inner_model = Some(id.into());
        self
    }

    /// Runs `handler` with the id of the model picked.
    pub fn on_model_change(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_model_change = Some(Rc::new(handler));
        self
    }

    /// The field's placeholder (`Message the assistant…`).
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.field.placeholder = placeholder.into();
        self
    }

    /// The longest message that sends (8000, in UTF-16 units as JavaScript counts them).
    pub fn max_length(mut self, max_length: usize) -> Self {
        self.field.max_length = max_length;
        self
    }

    /// The tallest the field grows before it scrolls (224px).
    pub fn max_height(mut self, max_height: f32) -> Self {
        self.field.max_height = max_height.max(PAD_Y * 2. + 1.);
        self
    }

    /// Whether files can be attached (`true`).
    pub fn allow_attachments(mut self, allow: bool) -> Self {
        self.allow_attachments = allow;
        self
    }

    /// The most files attached at once (5).
    pub fn max_files(mut self, max_files: usize) -> Self {
        self.max_files = max_files;
        self
    }

    /// The largest file, in MB (10).
    pub fn max_file_size_mb(mut self, size: f64) -> Self {
        self.max_file_size_mb = size;
        self
    }

    /// The files taken, as `<input accept>`: `image/*,.pdf`.
    pub fn accept(mut self, accept: impl Into<SharedString>) -> Self {
        self.accept = Some(accept.into());
        self
    }

    /// Whether the composer is off.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.field.disabled = disabled;
        self
    }

    /// Turns the composer off or on.
    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        self.field.disabled = disabled;
        cx.notify();
    }

    /// Whether the field takes the focus when it shows.
    pub fn auto_focus(mut self, auto_focus: bool) -> Self {
        self.auto_focus = auto_focus;
        self
    }

    /// Whether Enter sends and Shift+Enter breaks the line (`true`), or Enter breaks the line; ⌘Enter always sends.
    pub fn enter_to_send(mut self, enter: bool) -> Self {
        self.field.enter_to_send = enter;
        self
    }

    /// More buttons after the model picker, built each frame.
    pub fn actions(mut self, build: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.actions = Some(Rc::new(build));
        self
    }

    /// Changes the words the view says itself.
    pub fn strings(mut self, edit: impl FnOnce(&mut PromptStrings)) -> Self {
        edit(&mut self.strings);
        self
    }

    /// The footer's line under the box, in place of the keys to send, built each frame.
    pub fn hint(mut self, build: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.hint = Hint::Custom(Rc::new(build));
        self
    }

    /// Whether the footer shows a hint (`hint={false}` hides it).
    pub fn show_hint(mut self, show: bool) -> Self {
        if !show {
            self.hint = Hint::Hidden;
        } else if matches!(self.hint, Hint::Hidden) {
            self.hint = Hint::Keys;
        }
        self
    }

    /// `safeArea`: kept for the API, as GPUI windows have no safe area to pad.
    pub fn safe_area(mut self, safe_area: bool) -> Self {
        self.safe_area = safe_area;
        self
    }

    /// Focuses the text field.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| input.focus(window, cx));
    }

    /// Empties the field and drops the attachments.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.clear(cx));
        self.drop_attachments();
        cx.notify();
    }

    /// Puts `value` in the field.
    pub fn set_value(&mut self, value: impl AsRef<str>, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.set_value(value, cx));
        cx.notify();
    }

    /// Attaches the files at `paths`, refusing those the limits do not take.
    pub fn attach(&mut self, paths: impl IntoIterator<Item = PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        self.add_files(paths.into_iter().collect(), window, cx);
    }

    fn key(&self, name: impl Into<SharedString>) -> ElementId {
        ElementId::NamedChild(Arc::new(ElementId::from(("prompt-input", self.entity))), name.into())
    }

    fn focus_handle(&mut self, name: &str, cx: &mut Context<Self>) -> FocusHandle {
        self.focus
            .entry(name.to_owned())
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }

    fn current_model(&self) -> Option<PromptModel> {
        let id = self.model.clone().or_else(|| self.inner_model.clone());
        id.and_then(|id| self.models.iter().find(|model| model.id == id).cloned())
            .or_else(|| self.models.first().cloned())
    }

    fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_owned()
    }

    fn can_send(&self, cx: &App) -> bool {
        let text = self.text(cx);
        !self.field.disabled
            && (!text.trim().is_empty() || !self.attachments.is_empty())
            && js_len(&text) <= self.field.max_length
    }

    fn flash_error(&mut self, message: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        self.error = Some(message.into());
        self.error_reset = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            this.update(cx, |this, cx| {
                this.error = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// `addFiles`: takes the files the limits allow, and tells about the first file refused.
    fn add_files(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.allow_attachments || self.field.disabled || paths.is_empty() {
            return;
        }
        let mut problems: Vec<String> = Vec::new();
        for path in paths {
            let name: SharedString = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default()
                .into();
            let metadata = std::fs::metadata(&path).ok();
            let size = metadata.as_ref().map_or(0, |metadata| metadata.len());
            let modified = metadata.and_then(|metadata| metadata.modified().ok());
            let mime = mime_of(&name).to_owned();
            if !matches_accept(&name, &mime, self.accept.as_ref().map(|accept| accept.as_ref())) {
                problems.push((self.strings.unsupported)(&name));
            } else if size as f64 > self.max_file_size_mb * 1024. * 1024. {
                problems.push((self.strings.too_large)(&name, self.max_file_size_mb));
            } else if self
                .attachments
                .iter()
                .any(|attachment| attachment.name == name && attachment.size == size && attachment.modified == modified)
            {
                continue;
            } else if self.attachments.len() >= self.max_files {
                problems.push((self.strings.too_many)(self.max_files));
            } else {
                self.next_id += 1;
                self.attachments.push(Attachment {
                    id: self.next_id,
                    path,
                    name,
                    size,
                    mime,
                    modified,
                });
            }
        }
        let mut unique: Vec<String> = Vec::new();
        for problem in problems {
            if !unique.contains(&problem) {
                unique.push(problem);
            }
        }
        if let Some(first) = unique.first() {
            let more = if unique.len() > 1 {
                (self.strings.more)(unique.len() - 1)
            } else {
                String::new()
            };
            self.flash_error(format!("{first}{more}"), window, cx);
        }
        cx.notify();
    }

    fn remove_attachment(&mut self, id: usize, cx: &mut Context<Self>) {
        self.attachments.retain(|attachment| attachment.id != id);
        cx.notify();
    }

    fn drop_attachments(&mut self) {
        self.attachments.clear();
    }

    fn pick_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await {
                this.update_in(cx, |this, window, cx| this.add_files(paths, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// `submit`: sends the text and the files, and empties the box; if the send is refused, puts them back.
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.streaming || !self.can_send(cx) {
            return;
        }
        let text = self.text(cx);
        let payload = PromptSubmit {
            text: text.trim().to_owned(),
            files: self
                .attachments
                .iter()
                .map(|attachment| attachment.path.clone())
                .collect(),
            model: self.current_model(),
        };
        let snapshot = (text.clone(), self.attachments.clone());
        if !payload.text.is_empty() {
            self.history.retain(|old| *old != payload.text);
            self.history.insert(0, payload.text.clone());
            self.history.truncate(30);
        }
        self.history_index = None;
        self.input.update(cx, |input, cx| input.clear(cx));
        self.drop_attachments();
        self.error = None;
        cx.notify();
        let Some(handler) = self.on_send.clone() else {
            return;
        };
        let this = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            if handler(&payload, window, cx) {
                return;
            }
            // Put everything back, so nothing the user typed is lost.
            this.update(cx, |this, cx| {
                if this.text(cx).is_empty() {
                    this.input.update(cx, |input, cx| input.set_value(&snapshot.0, cx));
                }
                if this.attachments.is_empty() {
                    this.attachments = snapshot.1.clone();
                }
                let message = this.strings.send_failed.clone();
                this.flash_error(message, window, cx);
            })
            .ok();
        });
    }

    fn stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(handler) = self.on_stop.clone() {
            window.defer(cx, move |window, cx| handler(window, cx));
        }
    }

    fn on_input(&mut self, _: &Entity<TextInput>, event: &TextInputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            TextInputEvent::Change => {
                self.history_index = None;
                cx.notify();
            }
            TextInputEvent::Enter => self.submit(window, cx),
            TextInputEvent::Escape if self.streaming => self.stop(window, cx),
            // ↑ on the first line and ↓ on the last, which the field leaves to its owner: a `<textarea>` moves the
            // caret to the start and to the end.
            TextInputEvent::Up => self.input.update(cx, |input, cx| input.move_to_start(cx)),
            TextInputEvent::Down => self.input.update(cx, |input, cx| input.move_to_end(cx)),
            TextInputEvent::Focus | TextInputEvent::Blur => cx.notify(),
            _ => {}
        }
    }

    /// ↑ with the caret at the very start and ↓ with it at the very end go through the sent prompts (`onKeyDown`),
    /// before the field moves its caret. A recalled prompt puts the caret at its start going back, and at its end
    /// going forward, as EasyUI's `setSelectionRange(0, 0)` and a new `value` do.
    fn on_history_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.input.read(cx);
        if !input.is_focused(window) || input.is_composing() || focus::modified_move(&event.keystroke) {
            return;
        }
        match event.keystroke.key.as_str() {
            "up" if !self.history.is_empty() && input.is_cursor_at_start() => {
                let text = self.text(cx);
                if self.history_index.is_none() {
                    self.draft = text.clone();
                }
                let next = self
                    .history_index
                    .map_or(0, |index| index + 1)
                    .min(self.history.len() - 1);
                if Some(next) != self.history_index || text != self.history[next] {
                    self.history_index = Some(next);
                    let recalled = self.history[next].clone();
                    self.input.update(cx, |input, cx| {
                        input.set_value(recalled, cx);
                        input.move_to_start(cx);
                    });
                    cx.notify();
                    cx.stop_propagation();
                }
            }
            "down" if self.history_index.is_some() && input.is_cursor_at_end() => {
                let index = self.history_index.unwrap_or_default();
                let (next, text) = match index.checked_sub(1) {
                    Some(next) => (Some(next), self.history[next].clone()),
                    None => (None, self.draft.clone()),
                };
                self.history_index = next;
                self.input.update(cx, |input, cx| input.set_value(text, cx));
                cx.notify();
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    /// The text field is made again when a setting it takes only when made has changed.
    fn sync_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.built == self.field {
            return;
        }
        let value = self.text(cx);
        let focused = self.input.read(cx).is_focused(window);
        let (input, subscription) = Self::make_input(&self.field, &value, window, cx);
        self.input = input;
        self.input_subscription = subscription;
        self.built = self.field.clone();
        if focused {
            let input = self.input.clone();
            window.on_next_frame(move |window, cx| input.update(cx, |input, cx| input.focus(window, cx)));
        }
    }

    /// Opens the model list; `by_key` when a key opened it, which makes the list match `:focus-visible`.
    fn picker_show(&mut self, by_key: bool, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.current_model().map(|model| model.id);
        self.picker_active = self
            .models
            .iter()
            .position(|model| Some(&model.id) == selected.as_ref())
            .unwrap_or(0);
        self.picker_open = true;
        // EasyUI's list comes anew each time it opens, scrolled to its top.
        self.picker_scroll.set_offset(gpui::point(px(0.), px(0.)));
        let list = self.focus_handle("picker-list", cx);
        window.on_next_frame(move |window, cx| {
            if by_key {
                focus::focus_from_key(&list, window, cx);
            } else {
                list.focus(window, cx);
            }
        });
        cx.notify();
    }

    /// Closes the model list, and with `refocus` focuses its button, as matching `:focus-visible` when `by_key`.
    fn picker_hide(&mut self, refocus: bool, by_key: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.picker_open = false;
        if refocus {
            let button = self.focus_handle("picker", cx);
            if by_key {
                focus::focus_from_key(&button, window, cx);
            } else {
                button.focus(window, cx);
            }
        }
        cx.notify();
    }

    fn picker_choose(&mut self, index: usize, by_key: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(model) = self.models.get(index).cloned() else {
            return;
        };
        self.inner_model = Some(model.id.clone());
        if let Some(handler) = self.on_model_change.clone() {
            window.defer(cx, move |window, cx| handler(&model.id, window, cx));
        }
        self.picker_hide(true, by_key, window, cx);
    }

    /// The picker's list keys (`onListKey`).
    fn on_picker_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.models.len();
        if count == 0 {
            return;
        }
        let keystroke = &event.keystroke;
        if focus::modified_move(keystroke) {
            return;
        }
        match keystroke.key.as_str() {
            "down" => self.picker_active = (self.picker_active + 1) % count,
            "up" => self.picker_active = (self.picker_active + count - 1) % count,
            "home" => self.picker_active = 0,
            "end" => self.picker_active = count - 1,
            "enter" | "space" => self.picker_choose(self.picker_active, true, window, cx),
            "escape" => self.picker_hide(true, true, window, cx),
            // The window's root moves the focus on.
            "tab" => {
                self.picker_hide(false, false, window, cx);
                return;
            }
            _ => {
                let typed = keystroke.key_char.as_deref().filter(|typed| typed.chars().count() == 1);
                if let Some(typed) = typed.filter(|_| !keystroke.modifiers.platform && !keystroke.modifiers.control) {
                    self.picker_typed.push_str(&typed.to_lowercase());
                    self.picker_typed_reset = Some(cx.spawn_in(window, async move |this, cx| {
                        cx.background_executor().timer(Duration::from_millis(600)).await;
                        this.update(cx, |this, _| this.picker_typed.clear()).ok();
                    }));
                    if let Some(hit) = self
                        .models
                        .iter()
                        .position(|model| model.name.to_lowercase().starts_with(&self.picker_typed))
                    {
                        self.picker_active = hit;
                    }
                    cx.notify();
                }
                return;
            }
        }
        cx.notify();
        cx.stop_propagation();
    }
}

/// `light` in the light palette, `dark` in the dark one.
fn tone(dark: bool, light: impl Into<Hsla>, dark_color: impl Into<Hsla>) -> Hsla {
    if dark { dark_color.into() } else { light.into() }
}

fn hex(color: u32) -> Hsla {
    rgb(color).into()
}

/// `focusRing`'s ring (`ring`) and, around it, the page's `:focus-visible` outline (`outline`, where there is one),
/// around a focused button.
fn focus_rings(radius: Pixels, ring: Hsla, outline_color: Option<Hsla>) -> Vec<gpui::Div> {
    let mut rings = vec![outline(radius, 2., 0., ring)];
    rings.extend(outline_color.map(|color| focus_visible(radius, color)));
    rings
}

/// `Kbd`.
fn kbd(text: &'static str, dark: bool) -> impl IntoElement {
    div()
        .h(px(18.))
        .min_w(px(18.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .bg(tone(dark, gpui::black().opacity(0.06), gpui::white().opacity(0.08)))
        .px_1()
        .text_size(px(10.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(tone(dark, rgb(NEUTRAL_600), rgb(NEUTRAL_300)))
        .child(text)
}

impl PromptInput {
    /// The chips of the attached files, unfolding as a row (`spring` 0.35s, no bounce).
    fn chips(&mut self, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let chips: Vec<PromptChip> = self
            .attachments
            .iter()
            .map(|attachment| {
                let chip = PromptChip::new(attachment.id, attachment.name.clone(), format_bytes(attachment.size));
                match kind_of(&attachment.name, &attachment.mime) {
                    Kind::Image => chip.thumbnail(attachment.path.clone()),
                    kind => chip.icon(move |color| {
                        let icon = match kind {
                            Kind::Pdf => PDF,
                            Kind::Code => CODE,
                            Kind::Data => TABLE,
                            Kind::Archive => ARCHIVE,
                            Kind::Image | Kind::File => FILE,
                        };
                        PathIcon::stroked(icon, 1.8, px(18.), color).into_any_element()
                    }),
                }
            })
            .collect();
        let this = cx.entity().downgrade();
        let side = if wide { 32. } else { 36. };
        let radius = cx.theme().rounded_lg();
        PromptChips::new(self.key("chips"), chips)
            .on_remove(move |id, _, cx| {
                this.update(cx, |this, cx| this.remove_attachment(id, cx)).ok();
            })
            .remove_button(move |_, button| {
                button.metrics(move |m| {
                    m.height = px(side);
                    m.width = Some(px(side));
                    m.radius = Some(radius);
                })
            })
            .metrics(move |m| m.name_max_width = if wide { 208. } else { 168. })
            .into_any_element()
    }

    /// The model picker's button, and its list while it is open (the toolbar's `ModelPicker`).
    fn picker(&mut self, wide: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let disabled = self.field.disabled;
        let current = self.current_model();
        let handle = self.focus_handle("picker", cx);
        let turn = motion::animate(
            window,
            cx,
            self.key("picker-chevron"),
            if self.picker_open { std::f32::consts::PI } else { 0. },
            Tween::tailwind(0.2),
        );
        let this = cx.entity().downgrade();
        let measure = layout::on_bounds(move |bounds, _, cx| {
            this.update(cx, |this, _| this.picker_bounds = bounds).ok();
        });
        let height = if wide { 36. } else { 40. };
        let radius = theme.rounded_xl();
        let name = current.map(|model| model.name).unwrap_or_default();
        let button = PromptToolButton::new(self.key("picker-button"))
            .disabled(disabled)
            .focus_handle(&handle)
            .child(measure)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_str(), "down" | "up") && !event.keystroke.modifiers.modified() {
                    this.picker_show(true, window, cx);
                    cx.stop_propagation();
                }
            }))
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                if this.picker_open {
                    this.picker_hide(false, false, window, cx);
                } else {
                    this.picker_show(event.is_keyboard(), window, cx);
                }
            }))
            .metrics(move |m| {
                m.height = px(height);
                m.radius = Some(radius);
                m.gap = px(6.);
                m.padding_left = px(12.);
                m.padding_right = px(8.);
                m.text_size = Some(px(13.));
                m.font_weight = Some(FontWeight::MEDIUM);
            })
            .content(move |state| {
                vec![
                    div()
                        .max_w(px(152.))
                        .truncate()
                        .child(TruncatedText::new(name))
                        .into_any_element(),
                    Icon::new(IconName::ChevronDown)
                        .size(px(14.))
                        .stroke_width(2.)
                        .color(state.ink)
                        .rotate(gpui::radians(turn))
                        .into_any_element(),
                ]
            });
        let list = self.picker_list(cx);
        div().relative().child(button).child(list).into_any_element()
    }

    /// The picker's list, below the button or above it when there is more room there (`place`).
    fn picker_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.current_model().map(|model| model.id);
        let rows: Vec<PromptModelRow> = self
            .models
            .iter()
            .map(|model| {
                let mut row = PromptModelRow::new(model.name.clone()).picked(Some(&model.id) == selected.as_ref());
                if let Some(description) = &model.description {
                    row = row.description(description.clone());
                }
                if let Some(badge) = &model.badge {
                    row = row.badge(badge.clone());
                }
                row
            })
            .collect();
        let list_handle = self.focus_handle("picker-list", cx);
        let wrap = self.picker_bounds;
        let (hover, choose, keys, away) = {
            let this = cx.entity().downgrade();
            (this.clone(), this.clone(), this.clone(), this)
        };
        PromptModelList::new(self.key("picker-list"))
            .shown(self.picker_open)
            .rows(rows)
            .lit(Some(self.picker_active))
            .anchor(self.picker_bounds)
            .scroll(&self.picker_scroll)
            .focus_handle(&list_handle)
            .on_hover(move |index, hovered, _, cx| {
                if *hovered {
                    hover
                        .update(cx, |this, cx| {
                            this.picker_active = index;
                            cx.notify();
                        })
                        .ok();
                }
            })
            .on_click(move |index, _, window, cx| {
                choose
                    .update(cx, |this, cx| this.picker_choose(index, false, window, cx))
                    .ok();
            })
            .on_key_down(move |event, window, cx| {
                keys.update(cx, |this, cx| this.on_picker_key(event, window, cx)).ok();
            })
            .on_mouse_down_out(move |event, _, cx| {
                away.update(cx, |this, cx| {
                    if !wrap.contains(&event.position) && this.picker_open {
                        this.picker_open = false;
                        cx.notify();
                    }
                })
                .ok();
            })
            .into_any_element()
    }

    /// The send button, which turns into a stop button inside a turning arc while a reply streams.
    fn send_button(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let streaming = self.streaming;
        let ready = streaming || self.can_send(cx);
        let handle = self.focus_handle("send", cx);
        PromptSendButton::new(self.key("send-button"))
            .stop(streaming)
            .ready(ready)
            .focus_handle(&handle)
            .on_click(cx.listener(|this, _, window, cx| {
                if this.streaming {
                    this.stop(window, cx);
                } else {
                    this.submit(window, cx);
                }
            }))
            .into_any_element()
    }
}

impl Render for PromptInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_field(window, cx);
        if self.auto_focus && !self.focused_once {
            self.focused_once = true;
            let input = self.input.clone();
            window.on_next_frame(move |window, cx| input.update(cx, |input, cx| input.focus(window, cx)));
        }
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let wide = window.viewport_size().width >= BREAKPOINT_SM;
        let disabled = self.field.disabled;
        let text = self.text(cx);
        let length = js_len(&text);

        self.input.update(cx, |input, _| {
            input.set_placeholder_color(tone(dark, rgb(NEUTRAL_400), rgb(NEUTRAL_500)));
        });

        let glow = PromptGlow::new(self.key("glow")).active(self.streaming);

        let chips = self.chips(wide, cx);

        // The field glides to the height of its text (`spring` 0.34s, no bounce), from the first height it had.
        let field = div()
            .input_frame(&self.input, cx)
            // The field moves its caret on ↑ and ↓ before it tells its owner: the history sees the keys first.
            .capture_key_down(cx.listener(Self::on_history_key))
            .child(
                PromptField::new(
                    self.key("field"),
                    div()
                        .px_3()
                        .py_2()
                        .text_size(px(if wide { 15. } else { 16. }))
                        .line_height(px(24.))
                        .text_color(tone(dark, rgb(NEUTRAL_900), rgb(NEUTRAL_100)))
                        .child(self.input.clone()),
                )
                .max_height(px(self.field.max_height)),
            );

        let attach = self.allow_attachments.then(|| {
            let off = disabled || self.attachments.len() >= self.max_files;
            let handle = self.focus_handle("attach", cx);
            let side = if wide { 36. } else { 40. };
            PromptToolButton::new(self.key("attach"))
                .disabled(off)
                .focus_handle(&handle)
                .on_click(cx.listener(|this, _, window, cx| this.pick_files(window, cx)))
                .metrics(move |m| {
                    m.height = px(side);
                    m.width = Some(px(side));
                })
                .content(|state| vec![PathIcon::stroked(CLIP, 1.8, px(18.), state.ink).into_any_element()])
        });
        let picker = (!self.models.is_empty()).then(|| self.picker(wide, window, cx));
        let actions = self.actions.clone().map(|build| build(window, cx));

        let near_limit = length as f32 > self.field.max_length as f32 * 0.85;
        let counter = near_limit.then(|| {
            let over = length > self.field.max_length;
            div()
                .text_size(px(11.5))
                .tw_tabular_nums()
                .text_color(if over { hex(ROSE_500) } else { hex(NEUTRAL_500) })
                .child(format!("{length}/{}", self.field.max_length))
        });
        let send = self.send_button(cx);
        let toolbar = div()
            .mt_1()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap_0p5()
                    .children(attach)
                    .children(picker)
                    .children(actions),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .children(counter)
                    .child(send),
            );

        let card = PromptFrame::new(self.key("card"))
            .disabled(disabled)
            .drop_label(self.strings.drop_label.clone())
            .when(self.allow_attachments, |card| {
                card.on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                    this.add_files(paths.paths().to_vec(), window, cx);
                }))
            })
            .child(chips)
            .child(field)
            .child(toolbar);

        let hint = match (&self.hint, &self.error) {
            (_, Some(_)) | (Hint::Hidden, _) => None,
            (Hint::Custom(build), None) => Some(build(window, cx)),
            (Hint::Keys, None) => {
                let line = if self.field.enter_to_send {
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(kbd("\u{21b5}", dark))
                        .child(format!("{} \u{b7}", self.strings.hint_send))
                        .child(kbd("\u{21e7}", dark))
                        .child(kbd("\u{21b5}", dark))
                        .child(self.strings.hint_new_line.clone())
                } else {
                    let modifier = if cfg!(target_os = "macos") { "\u{2318}" } else { "Ctrl" };
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(kbd(modifier, dark))
                        .child(kbd("\u{21b5}", dark))
                        .child(self.strings.hint_send.clone())
                };
                Some(line.into_any_element())
            }
        };
        let footer = div()
            .flex()
            .min_h_6()
            .items_center()
            .justify_between()
            .gap_3()
            .px_3()
            .pt_2()
            .text_size(px(12.))
            .text_color(hex(NEUTRAL_500))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .when(self.error.is_some(), |error| error.text_color(hex(ROSE_500)))
                    .children(self.error.clone().map(TruncatedText::new)),
            )
            .when(wide, |footer| {
                footer.children(hint.map(|hint| div().flex_none().child(hint)))
            });

        div()
            .relative()
            .w_full()
            .line_height(relative(1.5))
            .child(glow)
            .child(card)
            .child(footer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The sizes on the chips round as JavaScript's `toFixed` does, which Rust's formatting does not on a tie.
    #[test]
    fn bytes_format_as_easyui_formats_them() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(1280), "1.3 KB");
        assert_eq!(format_bytes(20 * 1024), "20 KB");
        assert_eq!(format_bytes(3 * 1024 * 1024 / 2), "1.5 MB");
    }

    // `accept` takes extensions, whole types and `type/*`.
    #[test]
    fn accept_rules_match_names_and_types() {
        assert!(matches_accept("a.PDF", "application/pdf", Some(".pdf")));
        assert!(matches_accept("a.png", "image/png", Some("image/*, .pdf")));
        assert!(!matches_accept("a.zip", "application/zip", Some("image/*,.pdf")));
        assert!(matches_accept("a.zip", "", Some(" , ")));
        assert!(matches_accept("a.json", "application/json", Some("application/json")));
        assert_eq!(kind_of("data.CSV", "text/csv"), Kind::Data);
        assert_eq!(kind_of("notes", "text/plain"), Kind::Code);
    }

    // The words the view says itself are EasyUI's until the caller changes them.
    #[test]
    fn strings_default_to_easyuis_english_and_can_be_replaced() {
        let strings = PromptStrings::default();
        assert_eq!(strings.drop_label, "Drop files to attach");
        assert_eq!((strings.unsupported)("a.exe"), "a.exe: this file type isn't supported");
        assert_eq!((strings.too_large)("a.zip", 10.), "a.zip is over 10 MB");
        assert_eq!((strings.too_many)(4), "You can attach up to 4 files");
        assert_eq!((strings.more)(2), " (+2 more)");
        let custom = PromptStrings {
            hint_send: "で送信".into(),
            too_many: Rc::new(|max| format!("{max} 件まで")),
            ..PromptStrings::default()
        };
        assert_eq!(custom.hint_send, "で送信");
        assert_eq!((custom.too_many)(4), "4 件まで");
    }
}
