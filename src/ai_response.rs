//! EasyUI's AI Response (`AIResponse.tsx`): an answer of an AI model that can be streamed in. A header with the
//! model's name and state, the answer's Markdown (headings, paragraphs, code with a copy button, lists, quotes,
//! tables and rules, with inline code, bold, italics and links), its sources, the tools it used, and buttons to
//! copy, regenerate and rate it.
//!
//! ```no_run
//! use egpui::ai_response::{AIResponse, AIResponseSource, AIResponseStatus};
//!
//! let response = AIResponse::new("answer")
//!     .content("Here is **the answer**.")
//!     .status(AIResponseStatus::Complete)
//!     .sources([AIResponseSource::new(1, "EasyUI documentation").url("https://easyui.site/docs")]);
//! ```
//!
//! Without parts it shows the header, the content, the sources (when there are any) and the actions. With
//! [`AIResponse::child`] it shows the parts given, in that order: [`AIResponseHeader`], [`AIResponseContent`],
//! [`AIResponseSources`], [`AIResponseToolsSummary`], [`AIResponseActions`], or any element.
//!
//! An app that draws the body of a response itself, or has its own icons and focus handles, can start from the parts:
//! [`AIResponse::colors`] and [`AIResponse::metrics`] change what the response is drawn in and its sizes,
//! [`AIResponseHeader::without_icon`], [`AIResponseHeader::state`] and [`AIResponseHeader::timestamp_always`] change
//! what the header shows, and [`AIResponseActions`] takes the buttons' focus handles, scroll handles, tooltips and icons, the text
//! [`AIResponse::copy_text`] copies, and [`AIResponse::on_copy`]. [`AIResponse::animated`] stops its motion, and [`AIResponse::selectors`] names the
//! parts for a window test.
//!
//! Every link, in the Markdown and in the sources' URLs, goes through [`safe_href`]: only `http`, `https` and
//! `mailto` links (and relative ones) become links; the rest show as plain text.
//!
//! # EasyUI との違い
//!
//! - Text is laid out word by word, each word a box that the line wraps between: inline code, links and bold keep
//!   their own font, size and background (GPUI's text runs share one size). Spaces at the start of a wrapped line are
//!   not taken away, a word longer than the line overflows it, and the words of a line are centered on it instead of
//!   sitting on one baseline.
//! - A link's underline sits where GPUI draws it (`underline-offset` cannot be set); a blocked link's dotted underline
//!   is solid.
//! - Table cells do not wrap: a table wider than the answer scrolls sideways. Its columns share the room in
//!   proportion to their widest cells, from the widths measured in the frame before.
//! - A list's numbers are drawn as text before each item, right-aligned in the list's padding, and its discs as
//!   circles of the size Chrome paints, both in the middle of the item's first line.
//! - The orb's conic gradient is drawn as 120 wedges; its inset ring is a 1px border.
//! - "Thinking" shimmers letter by letter: each letter takes the color of the moving gradient at its middle (GPUI has
//!   no `background-clip: text`).
//! - `active:scale` shrinks a button's ground, and the icons of the icon buttons; labels keep their size.
//! - The code's `:focus-visible` outline, which the code block's `overflow-hidden` cuts down to its top edge, is drawn
//!   as that edge.
//! - The table and the code scroll sideways without easyui.site's 6px scrollbar.
//! - Letter spacing is drawn word by word with `text::TrackedText`: the headings' `tracking-[-0.02em]`, easyui.site's
//!   -0.011em on `p`, and the content's `tracking-[-0.003em]` that its quotes, lists, tables and inline code keep.
//!   The header's title has its `tracking-[-0.01em]`. Links (whose underline `TrackedText` does not paint), the code
//!   block, the sources and the buttons have no spacing: they are a little longer than on easyui.site.
//! - Links open with `cx.open_url`. `title` tooltips, `aria-*`, `sourceType` (EasyUI shows it nowhere) and
//!   `className` are left out.
//! - `useReducedMotion` is not followed: GPUI does not read the system's setting.
//! - A source's title and host sit on one baseline (`items-baseline`) by the top margins
//!   `text::baseline_margins` gives: GPUI's text gives taffy no baseline, and `items_baseline()` lines the bottoms up.

use std::cell::RefCell;
use std::f32::consts::TAU;
use std::rc::Rc;
use web_time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt, AnyElement, AnyView, App, BoxShadow, ClipboardItem, Div, ElementId, Entity, FocusHandle,
    FontWeight, HighlightStyle, Hsla, IntoElement, KeyDownEvent, KeyboardButton, ParentElement, Pixels, RenderOnce,
    ScrollHandle, SharedString, Stateful, StyledText, Window, canvas, div, prelude::*, px, relative,
};

use crate::canvas_2d::{Mix, gradient_at};
use crate::data::{self, ButtonFocus, ButtonLook, Ground, PathIcon, child_id};
use crate::motion::{self, Easing, Spring, Tween, transition_color};
use crate::tailwind::{
    AMBER_400, EMERALD_500, NEUTRAL_100, NEUTRAL_200, NEUTRAL_300, NEUTRAL_400, NEUTRAL_500, NEUTRAL_600, NEUTRAL_700,
    NEUTRAL_800, NEUTRAL_900, NEUTRAL_950, ROSE_500,
};
use crate::text::{self, TrackedText};
use crate::theme::{ActiveTheme, Theme};
use crate::truncate::TruncatedText;
use {crate::focus::keyed_focus, crate::layout, crate::pointer::Pointer, crate::tailwind::TailwindText};

// ---------------------------------------------------------------------------------------------------------------
// Links

const ALLOWED_PROTOCOLS: [&str; 3] = ["http", "https", "mailto"];

/// JavaScript's `String.prototype.trim` (and `\s`): Unicode white space and the BOM.
fn is_js_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

/// The parts of an absolute URL that matter here.
struct Absolute {
    scheme: String,
    /// The username and password were given.
    credentials: bool,
    host: String,
    /// The URL as `URL.href` gives it.
    href: String,
}

/// A link a model wrote, made safe: `Some` with the href to open, or `None` when it must not become a link. Only
/// `http`, `https` and `mailto` links, and links relative to the page, pass; so do neither credentials
/// (`https://good.com@evil.com`) nor control characters (`java\tscript:`). An absolute URL comes back normalized,
/// a relative one as written.
pub fn safe_href(raw: &str) -> Option<String> {
    let value = raw.trim_matches(is_js_space);
    if value.is_empty() || value.chars().any(|c| c <= '\u{1f}' || c == '\u{7f}') {
        return None;
    }
    match parse_url(value)? {
        None => Some(value.to_string()),
        Some(url) => {
            if !ALLOWED_PROTOCOLS.contains(&url.scheme.as_str()) || url.credentials {
                None
            } else {
                Some(url.href)
            }
        }
    }
}

/// `new URL(value, "https://relative.invalid")`: `None` if it throws, `Some(None)` for a URL on that base, and the
/// absolute URL otherwise.
fn parse_url(value: &str) -> Option<Option<Absolute>> {
    let scheme_end = value.find(':').filter(|&end| {
        let scheme = &value[..end];
        scheme.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    });
    let slash = |c: char| c == '/' || c == '\\';
    let (scheme, rest) = match scheme_end {
        Some(end) => (value[..end].to_ascii_lowercase(), &value[end + 1..]),
        // `//host/path` takes the base's scheme; anything else is a path on the base.
        None if value.starts_with(slash) && value[1..].starts_with(slash) => ("https".to_string(), value),
        None => return Some(None),
    };
    let special = matches!(scheme.as_str(), "http" | "https" | "ftp" | "ws" | "wss" | "file");
    if scheme == "https" && !rest.starts_with(slash) {
        // `https:path` is relative to a base of the same scheme.
        return Some(None);
    }
    if !special {
        // An opaque URL (`mailto:`, `javascript:`): only its scheme is read.
        return Some(Some(Absolute {
            href: format!("{scheme}:{rest}"),
            scheme,
            credentials: false,
            host: String::new(),
        }));
    }
    let after = rest.trim_start_matches(slash);
    let authority_end = after.find(['/', '\\', '?', '#']).unwrap_or(after.len());
    let (authority, tail) = after.split_at(authority_end);
    let (credentials, host_port) = match authority.rfind('@') {
        Some(at) => (true, &authority[at + 1..]),
        None => (false, authority),
    };
    let (host, port) = match host_port.rfind(':') {
        Some(colon) if !host_port.ends_with(']') => (&host_port[..colon], Some(&host_port[colon + 1..])),
        _ => (host_port, None),
    };
    let forbidden = |c: char| c.is_whitespace() || "<>^|%\"`{}".contains(c);
    if host.is_empty() || host.contains(forbidden) {
        return None;
    }
    let port = match port {
        None | Some("") => String::new(),
        Some(port) => {
            let number: u32 = port.parse().ok().filter(|&n| n <= 65535)?;
            let default = match scheme.as_str() {
                "http" | "ws" => 80,
                "https" | "wss" => 443,
                "ftp" => 21,
                _ => 0,
            };
            if number == default {
                String::new()
            } else {
                format!(":{number}")
            }
        }
    };
    let host = host.to_lowercase();
    let mut path: String = tail.replace('\\', "/");
    if !path.starts_with('/') {
        path.insert(0, '/');
    }
    Some(Some(Absolute {
        href: format!("{scheme}://{host}{port}{path}").replace(' ', "%20"),
        scheme,
        credentials,
        host,
    }))
}

/// The host a link goes to, as the sources list shows it: none for a relative link, "email" for `mailto:`, and the
/// host name without `www.` otherwise.
fn host_of(href: &str) -> String {
    match parse_url(href) {
        Some(Some(url)) if url.scheme == "mailto" => "email".into(),
        Some(Some(url)) => url.host.strip_prefix("www.").unwrap_or(&url.host).to_string(),
        _ => String::new(),
    }
}

/// Whether a link leaves the page.
fn is_external(href: &str) -> bool {
    matches!(parse_url(href), Some(Some(_)))
}

// ---------------------------------------------------------------------------------------------------------------
// Markdown

#[derive(Clone, Debug, PartialEq)]
enum Block {
    Heading {
        level: usize,
        text: String,
    },
    Paragraph(String),
    Code {
        lang: String,
        code: String,
    },
    List {
        ordered: bool,
        items: Vec<String>,
    },
    Quote(String),
    Table {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Rule,
}

impl Block {
    fn kind(&self) -> &'static str {
        match self {
            Block::Heading { .. } => "heading",
            Block::Paragraph(_) => "paragraph",
            Block::Code { .. } => "code",
            Block::List { .. } => "list",
            Block::Quote(_) => "quote",
            Block::Table { .. } => "table",
            Block::Rule => "hr",
        }
    }
}

fn skip_space(s: &str) -> &str {
    s.trim_start_matches(is_js_space)
}

/// `/^\s*```(.*)$/`: the text after the fence.
fn fence(line: &str) -> Option<&str> {
    skip_space(line).strip_prefix("```")
}

/// `/^(#{1,4})\s+(.*)$/`.
fn heading(line: &str) -> Option<(usize, &str)> {
    let level = line.chars().take_while(|&c| c == '#').count();
    if !(1..=4).contains(&level) {
        return None;
    }
    let rest = &line[level..];
    rest.starts_with(is_js_space).then(|| (level, skip_space(rest)))
}

/// `/^\s*[-*+]\s+(.*)$/`.
fn bullet(line: &str) -> Option<&str> {
    let rest = skip_space(line).strip_prefix(['-', '*', '+'])?;
    rest.starts_with(is_js_space).then(|| skip_space(rest))
}

/// `/^\s*\d+[.)]\s+(.*)$/`.
fn numbered(line: &str) -> Option<&str> {
    let rest = skip_space(line);
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let rest = rest[digits..].strip_prefix(['.', ')'])?;
    rest.starts_with(is_js_space).then(|| skip_space(rest))
}

/// `/^\s*>\s?(.*)$/`.
fn quote(line: &str) -> Option<&str> {
    let rest = skip_space(line).strip_prefix('>')?;
    Some(rest.strip_prefix(is_js_space).unwrap_or(rest))
}

/// `/^\s*([-*_])(\s*\1){2,}\s*$/`.
fn rule(line: &str) -> bool {
    let rest = skip_space(line);
    let Some(mark) = rest.chars().next().filter(|c| matches!(c, '-' | '*' | '_')) else {
        return false;
    };
    rest.chars().all(|c| c == mark || is_js_space(c)) && rest.chars().filter(|&c| c == mark).count() >= 3
}

/// `/^\s*\|?\s*:?-{2,}:?\s*(\|\s*:?-{2,}:?\s*)*\|?\s*$/`: the line under a table's header.
fn table_divider(line: &str) -> bool {
    fn cell(s: &str) -> Option<&str> {
        let s = skip_space(s);
        let s = s.strip_prefix(':').unwrap_or(s);
        let dashes = s.chars().take_while(|&c| c == '-').count();
        if dashes < 2 {
            return None;
        }
        let s = &s[dashes..];
        Some(skip_space(s.strip_prefix(':').unwrap_or(s)))
    }
    let s = skip_space(line);
    let s = s.strip_prefix('|').unwrap_or(s);
    let Some(mut s) = cell(s) else {
        return false;
    };
    loop {
        if s.is_empty() {
            return true;
        }
        let Some(after) = s.strip_prefix('|') else {
            return false;
        };
        match cell(after) {
            Some(next) => s = next,
            // A last `|` closes the row.
            None => return skip_space(after).is_empty(),
        }
    }
}

fn split_row(line: &str) -> Vec<String> {
    let s = line.trim_matches(is_js_space);
    let s = s.strip_prefix('|').unwrap_or(s);
    let s = s.strip_suffix('|').unwrap_or(s);
    s.split('|')
        .map(|cell| cell.trim_matches(is_js_space).to_string())
        .collect()
}

/// EasyUI's `parseMarkdown`: safe to stream into, as an unclosed fence runs to the end.
fn parse_markdown(raw: &str) -> Vec<Block> {
    let text = raw.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = text.split('\n').collect();
    let table_at = |i: usize| lines[i].contains('|') && i + 1 < lines.len() && table_divider(lines[i + 1]);
    let starts_block = |i: usize| {
        let line = lines[i];
        fence(line).is_some()
            || heading(line).is_some()
            || rule(line)
            || bullet(line).is_some()
            || numbered(line).is_some()
            || quote(line).is_some()
            || table_at(i)
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if let Some(lang) = fence(line) {
            let mut code = Vec::new();
            i += 1;
            while i < lines.len() && fence(lines[i]).is_none() {
                code.push(lines[i]);
                i += 1;
            }
            i += 1;
            let lang = lang.trim_matches(is_js_space);
            out.push(Block::Code {
                lang: if lang.is_empty() { "text".into() } else { lang.into() },
                code: code.join("\n"),
            });
            continue;
        }
        if table_at(i) {
            let headers = split_row(line);
            i += 2;
            let mut rows = Vec::new();
            while i < lines.len() && lines[i].contains('|') && !lines[i].trim_matches(is_js_space).is_empty() {
                rows.push(split_row(lines[i]));
                i += 1;
            }
            out.push(Block::Table { headers, rows });
            continue;
        }
        if let Some((level, text)) = heading(line) {
            out.push(Block::Heading {
                level,
                text: text.into(),
            });
            i += 1;
            continue;
        }
        if rule(line) {
            out.push(Block::Rule);
            i += 1;
            continue;
        }
        if quote(line).is_some() {
            let mut parts = Vec::new();
            while let Some(part) = lines.get(i).and_then(|line| quote(line)) {
                parts.push(part);
                i += 1;
            }
            out.push(Block::Quote(parts.join(" ")));
            continue;
        }
        let ordered = bullet(line).is_none();
        if !ordered || numbered(line).is_some() {
            let item = if ordered { numbered } else { bullet };
            let mut items = Vec::new();
            while let Some(text) = lines.get(i).and_then(|line| item(line)) {
                items.push(text.to_string());
                i += 1;
            }
            out.push(Block::List { ordered, items });
            continue;
        }
        if line.trim_matches(is_js_space).is_empty() {
            i += 1;
            continue;
        }
        let mut para = Vec::new();
        while i < lines.len() && !lines[i].trim_matches(is_js_space).is_empty() && (para.is_empty() || !starts_block(i))
        {
            para.push(lines[i]);
            i += 1;
        }
        out.push(Block::Paragraph(para.join(" ")));
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
enum Inline {
    Text(String),
    Code(String),
    Strong(Vec<Inline>),
    Em(Vec<Inline>),
    Link { href: String, children: Vec<Inline> },
}

/// The inline Markdown at the start of `rest`, if any, with its length: EasyUI's `INLINE`, its alternatives in order
/// (`` `code` ``, `**bold**`, `*italic*`, `[label](url "title")`).
fn inline_at(rest: &str) -> Option<(usize, Inline)> {
    let stop = |chars: &[char]| {
        let chars = chars.to_vec();
        move |c: char| chars.contains(&c)
    };
    if let Some(inner) = rest.strip_prefix('`') {
        let run = inner.find(stop(&['`', '\n'])).unwrap_or(inner.len());
        if run > 0 && inner[run..].starts_with('`') {
            return Some((run + 2, Inline::Code(inner[..run].into())));
        }
    }
    if let Some(inner) = rest.strip_prefix("**") {
        let run = inner.find(stop(&['*', '\n'])).unwrap_or(inner.len());
        if run > 0 && inner[run..].starts_with("**") {
            return Some((run + 4, Inline::Strong(parse_inline(&inner[..run]))));
        }
    }
    if let Some(inner) = rest.strip_prefix('*')
        && let Some(first) = inner.chars().next()
        && first != '*'
        && !is_js_space(first)
    {
        let after = &inner[first.len_utf8()..];
        let run = first.len_utf8() + after.find(stop(&['*', '\n'])).unwrap_or(after.len());
        if inner[run..].starts_with('*') {
            return Some((run + 2, Inline::Em(parse_inline(&inner[..run]))));
        }
    }
    if let Some(inner) = rest.strip_prefix('[') {
        let label = inner.find(stop(&[']', '\n'])).unwrap_or(inner.len());
        if label > 0 && inner[label..].starts_with("](") {
            let after = &inner[label + 2..];
            let url = after.find(|c: char| c == ')' || is_js_space(c)).unwrap_or(after.len());
            if url > 0 {
                let tail = &after[url..];
                let closing = if tail.starts_with(')') {
                    Some(1)
                } else {
                    // `\s+"[^"]*"` before the `)`.
                    let spaced = skip_space(tail);
                    (spaced.len() < tail.len())
                        .then(|| spaced.strip_prefix('"'))
                        .flatten()
                        .and_then(|title| title.find('"').map(|end| (title, end)))
                        .filter(|(title, end)| title[end + 1..].starts_with(')'))
                        .map(|(_, end)| tail.len() - spaced.len() + end + 3)
                };
                if let Some(closing) = closing {
                    return Some((
                        1 + label + 2 + url + closing,
                        Inline::Link {
                            href: after[..url].into(),
                            children: parse_inline(&inner[..label]),
                        },
                    ));
                }
            }
        }
    }
    None
}

/// EasyUI's `renderInline`, as a tree.
fn parse_inline(text: &str) -> Vec<Inline> {
    let mut out = Vec::new();
    let (mut last, mut i) = (0, 0);
    while i < text.len() {
        if let Some((len, node)) = inline_at(&text[i..]) {
            if i > last {
                out.push(Inline::Text(text[last..i].into()));
            }
            out.push(node);
            i += len;
            last = i;
        } else {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
    if last < text.len() {
        out.push(Inline::Text(text[last..].into()));
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// Colors and icons

/// EasyUI's neutral palette for the response, light or dark, with what [`AIResponse::colors`] changed.
#[derive(Clone, Copy)]
struct Ink {
    dark: bool,
    text: Hsla,
    strong: Hsla,
    strongest: Hsla,
    muted: Hsla,
    faint: Hsla,
    hair: Hsla,
    wash: Hsla,
}

impl Ink {
    fn of(dark: bool) -> Self {
        let base = Self {
            dark,
            text: Hsla::default(),
            strong: Hsla::default(),
            strongest: Hsla::default(),
            muted: Hsla::default(),
            faint: Hsla::default(),
            hair: Hsla::default(),
            wash: Hsla::default(),
        };
        Self {
            // `text-neutral-700 dark:text-neutral-300`.
            text: base.hex(NEUTRAL_700, NEUTRAL_300),
            // `text-neutral-900 dark:text-neutral-100`.
            strong: base.hex(NEUTRAL_900, NEUTRAL_100),
            // `text-neutral-950 dark:text-white`.
            strongest: base.pick(data::hex(NEUTRAL_950), gpui::white()),
            // `text-neutral-500`.
            muted: data::hex(NEUTRAL_500),
            // `text-neutral-400`.
            faint: data::hex(NEUTRAL_400),
            // `ring-black/[0.07] dark:ring-white/[0.07]`.
            hair: base.alpha(0.07, 0.07),
            // `bg-black/[0.025] dark:bg-white/[0.03]`.
            wash: base.alpha(0.025, 0.03),
            ..base
        }
    }
    fn pick(self, light: Hsla, dark: Hsla) -> Hsla {
        if self.dark { dark } else { light }
    }
    fn hex(self, light: u32, dark: u32) -> Hsla {
        data::hex(if self.dark { dark } else { light })
    }
    fn alpha(self, light: f32, dark: f32) -> Hsla {
        self.pick(gpui::black().opacity(light), gpui::white().opacity(dark))
    }
    fn text(self) -> Hsla {
        self.text
    }
    fn strong(self) -> Hsla {
        self.strong
    }
    fn strongest(self) -> Hsla {
        self.strongest
    }
    fn muted(self) -> Hsla {
        self.muted
    }
    fn faint(self) -> Hsla {
        self.faint
    }
    fn hair(self) -> Hsla {
        self.hair
    }
    fn wash(self) -> Hsla {
        self.wash
    }
}

/// The colors of an [`AIResponse`], as [`AIResponse::colors`] changes them. They start as EasyUI's, light or dark by
/// the theme. The first seven are the neutral colors the header, the Markdown, the sources, the tools and the buttons
/// are drawn in.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct AIResponseColors {
    /// The response's ground.
    pub background: Hsla,
    /// The response's text, and its paragraphs'.
    pub text: Hsla,
    /// The title, the headings and the bold text.
    pub strong: Hsla,
    /// The strongest text: the first headings.
    pub strongest: Hsla,
    /// The model's name, the state and the timestamp; the buttons.
    pub muted: Hsla,
    /// The faintest text.
    pub faint: Hsla,
    /// The hair lines round the code, the quotes and the tables.
    pub hair: Hsla,
    /// The washes behind the code and the table's header.
    pub wash: Hsla,
    /// A 1px line outside the response's corners (`ring-1`). A transparent one draws none, as it does by default.
    pub ring: Hsla,
    /// The response's shadow, in place of the `ring-1` EasyUI's style draws as one.
    pub shadow: Vec<BoxShadow>,
    /// The check the copy button shows once it has copied.
    pub copied: Hsla,
    /// The ground of a button under the pointer.
    pub button_hover_background: Hsla,
    /// The ground of a rated button.
    pub button_pressed_background: Hsla,
    /// A button's icon.
    pub button_text: Hsla,
    /// A button's icon under the pointer.
    pub button_hover_text: Hsla,
    /// A rated button's icon, and a pressed one's.
    pub button_active_text: Hsla,
    /// The line between the regenerate button and the rating buttons.
    pub divider: Hsla,
    /// The `focus-visible` ring of the buttons.
    pub focus_ring: Hsla,
}

impl AIResponseColors {
    fn of(theme: &Theme) -> Self {
        let ink = Ink::of(theme.is_dark());
        Self {
            background: ink.pick(gpui::white(), data::hex(0x0b0b0c)),
            text: ink.text,
            strong: ink.strong,
            strongest: ink.strongest,
            muted: ink.muted,
            faint: ink.faint,
            hair: ink.hair,
            wash: ink.wash,
            ring: Hsla::transparent_black(),
            // The style's `boxShadow` takes the place of the `ring-1`.
            shadow: vec![
                crate::theme::shadow(0., 1., 2., 0., gpui::black().opacity(0.04)),
                crate::theme::shadow(0., 24., 48., -32., gpui::black().opacity(0.18)),
            ],
            copied: data::hex(EMERALD_500),
            button_hover_background: ink.alpha(0.05, 0.06),
            button_pressed_background: ink.alpha(0.05, 0.07),
            button_text: ink.muted,
            button_hover_text: ink.strong,
            button_active_text: ink.pick(data::hex(NEUTRAL_900), gpui::white()),
            divider: ink.alpha(0.08, 0.08),
            focus_ring: data::focus_ring_color(theme),
        }
    }

    fn ink(&self, dark: bool) -> Ink {
        Ink {
            dark,
            text: self.text,
            strong: self.strong,
            strongest: self.strongest,
            muted: self.muted,
            faint: self.faint,
            hair: self.hair,
            wash: self.wash,
        }
    }
}

/// The names a window test finds the parts of an [`AIResponse`] by (GPUI's `debug_selector`), as
/// [`AIResponse::selectors`] sets them. None has a name by default.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct AIResponseSelectors {
    /// The response itself.
    pub root: Option<SharedString>,
    /// The header's title.
    pub title: Option<SharedString>,
    /// The model's name in the header.
    pub model: Option<SharedString>,
    /// The header's timestamp.
    pub timestamp: Option<SharedString>,
    /// The copy button.
    pub copy: Option<SharedString>,
    /// The regenerate button.
    pub regenerate: Option<SharedString>,
}

/// `div` with the selector `name`, if there is one.
fn selected<T: InteractiveElement>(element: T, name: &Option<SharedString>) -> T {
    match name {
        Some(name) => {
            let name = name.to_string();
            element.debug_selector(move || name.clone())
        }
        None => element,
    }
}

/// The sizes of an [`AIResponse`], as [`AIResponse::metrics`] changes them. They start as EasyUI's.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct AIResponseMetrics {
    /// The response's corners, in px.
    pub radius: f32,
    /// Its padding from a window `wide_from` wide, in px.
    pub padding: f32,
    /// Its padding in a narrower window, in px.
    pub padding_narrow: f32,
    /// The width of the window from which the wide sizes hold (Tailwind's `sm:`), in px.
    pub wide_from: f32,
    /// The line height of the text, as a multiple of its size. `None` leaves it as the parents give it.
    pub line_height: Option<f32>,
    /// The font size of the header's title, in px.
    pub title_size: f32,
    /// The letter spacing of the title, in em. 0 draws it as one run of text, with no spacing.
    pub title_tracking: f32,
    /// The font size of the model's name, in px.
    pub badge_size: f32,
    /// The font size of the state and the timestamp, in px.
    pub state_size: f32,
    /// Whether the model's name is GPUI's own text in a `truncate()` box (it is not by default). By default it is a
    /// [`TruncatedText`], which paints its line half a pixel (and a little differently at its edges) from where GPUI's
    /// text does, as the title's is when it has no letter spacing.
    pub badge_gpui_text: bool,
    /// The side of a button from a window `wide_from` wide, in px.
    pub button_size: f32,
    /// The side of a button in a narrower window, in px.
    pub button_size_narrow: f32,
    /// The corners of a button, in px. `None` is the theme's `rounded-lg`.
    pub button_radius: Option<f32>,
    /// The side of a button's icon, in px.
    pub icon_size: f32,
}

impl AIResponseMetrics {
    fn of() -> Self {
        Self {
            radius: 20.,
            padding: 24.,
            padding_narrow: 16.,
            wide_from: 640.,
            line_height: Some(1.5),
            title_size: 13.,
            title_tracking: -0.01,
            badge_size: 12.,
            state_size: 12.,
            badge_gpui_text: false,
            button_size: 32.,
            button_size_narrow: 40.,
            button_radius: None,
            icon_size: 15.,
        }
    }
}

const COPY: &str = "M9 9h10v10H9zM5 15V5h10";
const CHECK: &str = "M5 12.5l4.5 4.5L19 7.5";
const RETRY: &str = "M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5";
const THUMB: &str = "M7 10v12M15 5.88 14 10h5.83a2 2 0 0 1 1.92 2.56l-2.33 8A2 2 0 0 1 17.5 22H4a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2h2.76a2 2 0 0 0 1.79-1.11L12 2a3.13 3.13 0 0 1 3 3.88Z";
const EXTERNAL: &str = "M7 17 17 7M8 7h9v9";
const CHEVRON: &str = "m6 9 6 6 6-6";
const TOOL: &str = "M14.7 6.3a4 4 0 0 0-5.4 5.4L3 18l3 3 6.3-6.3a4 4 0 0 0 5.4-5.4l-2.6 2.6-2.4-.6-.6-2.4Z";
const ALERT: &str = "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18ZM12 8v5M12 16.5v.01";

/// EasyUI's `Ico`: a 24-unit path stroked `width` wide, `size` px.
fn ico(path: &'static str, size: f32, width: f32, color: Hsla) -> PathIcon {
    PathIcon::new(24., 24.).size(px(size)).stroke(path, width, color)
}

/// `animate-pulse`: opacity down to 0.5 and back, every 2s.
fn pulse(element: Div, id: ElementId) -> impl IntoElement {
    element.with_animation(id, Animation::new(Duration::from_secs(2)).repeat(), |element, t| {
        element.opacity(motion::keyframes(
            &[1., 0.5, 1.],
            t,
            Easing::CubicBezier(0.4, 0., 0.6, 1.),
        ))
    })
}

/// The 1px `ring-1` outside an element with corners of `radius`. A spread `box-shadow` would also paint GPUI's
/// translucent background under the element, so this is drawn as a line around it; put it last in a `relative` element.
fn ring(radius: gpui::Pixels, color: Hsla) -> Div {
    crate::focus::outline(radius, 1., 0., color)
}

// ---------------------------------------------------------------------------------------------------------------
// Copying

#[derive(Default)]
struct Copied {
    copied: bool,
    /// Which copy the timer that clears `copied` belongs to (`clearTimeout` of the one before).
    generation: u64,
}

/// `useCopy`'s `copy`: puts `text` on the clipboard and shows "copied" for 1.8s.
fn copy(state: &Entity<Copied>, text: String, cx: &mut App) {
    cx.write_clipboard(gpui::ClipboardKind::Standard, ClipboardItem::new_string(text));
    let generation = state.update(cx, |state, cx| {
        state.copied = true;
        state.generation += 1;
        cx.notify();
        state.generation
    });
    let state = state.downgrade();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(1800)).await;
        state
            .update(cx, |state, cx| {
                if state.generation == generation {
                    state.copied = false;
                    cx.notify();
                }
            })
            .ok();
    })
    .detach();
}

// ---------------------------------------------------------------------------------------------------------------
// Types

/// Where a response is in its life.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum AIResponseStatus {
    /// Nothing asked yet.
    Idle,
    /// Thinking, before any text came.
    Generating,
    /// Text is coming in.
    Streaming,
    /// Done (the default).
    #[default]
    Complete,
    /// It failed; the content says why.
    Error,
    /// Stopped by the user.
    Cancelled,
}

impl AIResponseStatus {
    fn busy(self) -> bool {
        matches!(self, Self::Streaming | Self::Generating)
    }
}

/// How the user rated a response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Feedback {
    /// "Good response".
    Like,
    /// "Poor response".
    Dislike,
}

/// A source a response cites.
#[derive(Clone, Debug, PartialEq)]
pub struct AIResponseSource {
    /// Its id.
    pub id: SharedString,
    /// Its title.
    pub title: SharedString,
    /// Where it is, if anywhere ([`safe_href`] decides whether it becomes a link).
    pub url: Option<SharedString>,
    /// A line from it.
    pub snippet: Option<SharedString>,
    /// What kind of source it is (`doc`, `github`, `web`, `api`).
    pub source_type: Option<SharedString>,
}

impl AIResponseSource {
    /// A source `id` titled `title`.
    pub fn new(id: impl ToString, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.to_string().into(),
            title: title.into(),
            url: None,
            snippet: None,
            source_type: None,
        }
    }

    /// Where it is.
    pub fn url(mut self, url: impl Into<SharedString>) -> Self {
        self.url = Some(url.into());
        self
    }

    /// A line from it.
    pub fn snippet(mut self, snippet: impl Into<SharedString>) -> Self {
        self.snippet = Some(snippet.into());
        self
    }

    /// What kind of source it is.
    pub fn source_type(mut self, source_type: impl Into<SharedString>) -> Self {
        self.source_type = Some(source_type.into());
        self
    }
}

/// How a tool call went.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ToolStatus {
    /// It worked (the default): a green dot.
    #[default]
    Success,
    /// It is running: a pulsing amber dot.
    Running,
    /// It failed: a red dot.
    Error,
}

/// A tool a response used.
#[derive(Clone, Debug, PartialEq)]
pub struct AIResponseTool {
    /// Its name.
    pub name: SharedString,
    /// How it went.
    pub status: ToolStatus,
    /// How long it took, as shown.
    pub duration: Option<SharedString>,
}

impl AIResponseTool {
    /// The tool `name`.
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self {
            name: name.into(),
            status: ToolStatus::Success,
            duration: None,
        }
    }

    /// How it went.
    pub fn status(mut self, status: ToolStatus) -> Self {
        self.status = status;
        self
    }

    /// How long it took.
    pub fn duration(mut self, duration: impl Into<SharedString>) -> Self {
        self.duration = Some(duration.into());
        self
    }
}

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;
type ColorsEdit = Box<dyn Fn(&mut AIResponseColors)>;
type MetricsEdit = Box<dyn Fn(&mut AIResponseMetrics)>;
type SelectorsEdit = Box<dyn Fn(&mut AIResponseSelectors)>;
type FeedbackHandler = Rc<dyn Fn(&Feedback, &mut Window, &mut App)>;

/// What the parts read from their response (EasyUI's `AIResponseContext`).
struct Ctx {
    id: ElementId,
    content: SharedString,
    status: AIResponseStatus,
    model_name: SharedString,
    sources: Vec<AIResponseSource>,
    copied: Entity<Copied>,
    on_regenerate: Option<Handler>,
    feedback: Entity<Option<Feedback>>,
    on_feedback: Option<FeedbackHandler>,
    accent: Option<Hsla>,
    ink: Ink,
    colors: AIResponseColors,
    metrics: AIResponseMetrics,
    selectors: AIResponseSelectors,
    /// What the copy button copies, in place of `content`.
    copy_text: Option<CopyText>,
    on_copy: Option<Handler>,
    animated: bool,
    /// The window is at least `metrics.wide_from` wide (Tailwind's `sm:`).
    sm: bool,
}

impl Ctx {
    /// `tween`, or a tween that ends at once without [`AIResponse::animated`].
    fn tween(&self, tween: Tween) -> Tween {
        if self.animated { tween } else { Tween::tailwind(0.001) }
    }
}

/// What [`AIResponse::copy_text`] and [`AIResponse::copy_text_with`] give.
#[derive(Clone)]
enum CopyText {
    Text(SharedString),
    With(Rc<dyn Fn(&App) -> String>),
}

// ---------------------------------------------------------------------------------------------------------------
// The response

/// A part of a response.
#[non_exhaustive]
pub enum AIResponsePart {
    /// [`AIResponseHeader`].
    Header(AIResponseHeader),
    /// [`AIResponseContent`].
    Content(AIResponseContent),
    /// [`AIResponseSources`].
    Sources(AIResponseSources),
    /// [`AIResponseToolsSummary`].
    ToolsSummary(AIResponseToolsSummary),
    /// [`AIResponseActions`].
    Actions(AIResponseActions),
    /// Any element.
    Element(AnyElement),
}

impl From<AIResponseHeader> for AIResponsePart {
    fn from(part: AIResponseHeader) -> Self {
        Self::Header(part)
    }
}

impl From<AIResponseContent> for AIResponsePart {
    fn from(part: AIResponseContent) -> Self {
        Self::Content(part)
    }
}

impl From<AIResponseSources> for AIResponsePart {
    fn from(part: AIResponseSources) -> Self {
        Self::Sources(part)
    }
}

impl From<AIResponseToolsSummary> for AIResponsePart {
    fn from(part: AIResponseToolsSummary) -> Self {
        Self::ToolsSummary(part)
    }
}

impl From<AIResponseActions> for AIResponsePart {
    fn from(part: AIResponseActions) -> Self {
        Self::Actions(part)
    }
}

impl From<AnyElement> for AIResponsePart {
    fn from(element: AnyElement) -> Self {
        Self::Element(element)
    }
}

/// An AI response. See the [module](self).
#[derive(IntoElement)]
pub struct AIResponse {
    id: ElementId,
    content: SharedString,
    status: AIResponseStatus,
    model_name: SharedString,
    sources: Vec<AIResponseSource>,
    accent_color: Option<Hsla>,
    on_regenerate: Option<Handler>,
    on_feedback: Option<FeedbackHandler>,
    parts: Option<Vec<AIResponsePart>>,
    colors: Option<ColorsEdit>,
    metrics: Option<MetricsEdit>,
    selectors: Option<SelectorsEdit>,
    copy_text: Option<CopyText>,
    on_copy: Option<Handler>,
    animated: bool,
}

impl AIResponse {
    /// A response `id`.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            content: SharedString::default(),
            status: AIResponseStatus::Complete,
            model_name: "EasyAI 2.0".into(),
            sources: Vec::new(),
            accent_color: None,
            on_regenerate: None,
            on_feedback: None,
            parts: None,
            colors: None,
            metrics: None,
            selectors: None,
            copy_text: None,
            on_copy: None,
            animated: true,
        }
    }

    /// Its Markdown. Safe to stream into: an unclosed code fence or list draws as it is.
    pub fn content(mut self, content: impl Into<SharedString>) -> Self {
        self.content = content.into();
        self
    }

    /// Where it is in its life.
    pub fn status(mut self, status: AIResponseStatus) -> Self {
        self.status = status;
        self
    }

    /// The model's name, by the title ("EasyAI 2.0" by default).
    pub fn model_name(mut self, name: impl Into<SharedString>) -> Self {
        self.model_name = name.into();
        self
    }

    /// The sources it cites.
    pub fn sources(mut self, sources: impl IntoIterator<Item = AIResponseSource>) -> Self {
        self.sources = sources.into_iter().collect();
        self
    }

    /// The color of the orb.
    pub fn accent_color(mut self, color: impl Into<Hsla>) -> Self {
        self.accent_color = Some(color.into());
        self
    }

    /// Shows a Regenerate button, and "Try again" on an error.
    pub fn on_regenerate(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_regenerate = Some(Rc::new(handler));
        self
    }

    /// Runs when the user rates it.
    pub fn on_feedback(mut self, handler: impl Fn(&Feedback, &mut Window, &mut App) + 'static) -> Self {
        self.on_feedback = Some(Rc::new(handler));
        self
    }

    /// Adds a part: with any, it shows its parts in place of the header, content, sources and actions.
    pub fn child(mut self, part: impl Into<AIResponsePart>) -> Self {
        self.parts.get_or_insert_with(Vec::new).push(part.into());
        self
    }

    /// Changes the theme's colors of the response.
    pub fn colors(mut self, edit: impl Fn(&mut AIResponseColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// Changes the sizes of the response.
    pub fn metrics(mut self, edit: impl Fn(&mut AIResponseMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }

    /// Names the response's parts for a window test to find them by.
    pub fn selectors(mut self, edit: impl Fn(&mut AIResponseSelectors) + 'static) -> Self {
        self.selectors = Some(Box::new(edit));
        self
    }

    /// What the copy button copies, in place of the content.
    pub fn copy_text(mut self, text: impl Into<SharedString>) -> Self {
        self.copy_text = Some(CopyText::Text(text.into()));
        self
    }

    /// What the copy button copies, made when it is pressed (for a text that takes work to make).
    pub fn copy_text_with(mut self, text: impl Fn(&App) -> String + 'static) -> Self {
        self.copy_text = Some(CopyText::With(Rc::new(text)));
        self
    }

    /// Runs after the copy button has copied.
    pub fn on_copy(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_copy = Some(Rc::new(handler));
        self
    }

    /// Whether the orb turns, the "Thinking" shimmer runs, the buttons' ground, color and press change over time, the
    /// blocks of the Markdown come in, and the lists of sources and tools open and close with motion (they do by
    /// default). Without it, they are where they end at once, as for a person who asked for less motion. The pulsing
    /// dot, the spinning arrow of a busy regenerate button, and the caret still move.
    pub fn animated(mut self, animated: bool) -> Self {
        self.animated = animated;
        self
    }

    /// Adds parts.
    pub fn children(mut self, parts: impl IntoIterator<Item = impl Into<AIResponsePart>>) -> Self {
        self.parts
            .get_or_insert_with(Vec::new)
            .extend(parts.into_iter().map(Into::into));
        self
    }
}

impl RenderOnce for AIResponse {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let mut colors = AIResponseColors::of(&theme);
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        let mut metrics = AIResponseMetrics::of();
        if let Some(edit) = &self.metrics {
            edit(&mut metrics);
        }
        let mut selectors = AIResponseSelectors::default();
        if let Some(edit) = &self.selectors {
            edit(&mut selectors);
        }
        let ink = colors.ink(theme.is_dark());
        let sm = window.viewport_size().width >= px(metrics.wide_from);
        let copied = window.use_keyed_state(child_id(&self.id, "copy"), cx, |_, _| Copied::default());
        let feedback = window.use_keyed_state(child_id(&self.id, "feedback"), cx, |_, _| None::<Feedback>);
        let has_sources = !self.sources.is_empty();
        let ctx = Ctx {
            id: self.id.clone(),
            content: self.content,
            status: self.status,
            model_name: self.model_name,
            sources: self.sources,
            copied,
            on_regenerate: self.on_regenerate,
            feedback,
            on_feedback: self.on_feedback,
            accent: self.accent_color,
            ink,
            colors,
            metrics,
            selectors,
            copy_text: self.copy_text,
            on_copy: self.on_copy,
            animated: self.animated,
            sm,
        };
        let parts = self.parts.unwrap_or_else(|| {
            let mut parts: Vec<AIResponsePart> = vec![AIResponseHeader::new().into(), AIResponseContent::new().into()];
            if has_sources {
                parts.push(AIResponseSources::new().into());
            }
            parts.push(AIResponseActions::new().into());
            parts
        });
        let children: Vec<AnyElement> = parts
            .into_iter()
            .enumerate()
            .filter_map(|(index, part)| {
                let key = child_id(&ctx.id, format!("part-{index}"));
                match part {
                    AIResponsePart::Header(part) => Some(part.render(&ctx, key, window, cx)),
                    AIResponsePart::Content(_) => Some(content(&ctx, key, window, cx)),
                    AIResponsePart::Sources(part) => part.render(&ctx, key, window, cx),
                    AIResponsePart::ToolsSummary(part) => part.render(&ctx, key, window, cx),
                    AIResponsePart::Actions(part) => Some(actions(part, &ctx, key, window, cx)),
                    AIResponsePart::Element(element) => Some(element),
                }
            })
            .collect();
        let ctx_metrics = ctx.metrics;
        let ctx_colors = &ctx.colors;
        selected(div(), &ctx.selectors.root)
            .w_full()
            .relative()
            .rounded(px(ctx_metrics.radius))
            .bg(ctx_colors.background)
            .p(px(if sm {
                ctx_metrics.padding
            } else {
                ctx_metrics.padding_narrow
            }))
            .text_color(ctx_colors.text)
            .when_some(ctx_metrics.line_height, |response, height| {
                response.line_height(relative(height))
            })
            .when(!ctx_colors.shadow.is_empty(), |response| {
                response.shadow(ctx_colors.shadow.clone())
            })
            // `ring-1`: a line outside it, which takes no room.
            .when(ctx_colors.ring.a > 0., |response| {
                response.child(ring(px(ctx_metrics.radius), ctx_colors.ring))
            })
            .children(children)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Header

/// The header of a response: the orb, the title and the model, and its state.
pub struct AIResponseHeader {
    title: SharedString,
    model_badge: Option<SharedString>,
    timestamp: Option<SharedString>,
    timestamp_always: bool,
    icon: Option<AnyElement>,
    no_icon: bool,
    state: Option<AnyElement>,
}

impl Default for AIResponseHeader {
    fn default() -> Self {
        Self::new()
    }
}

impl AIResponseHeader {
    /// A header titled "Assistant".
    pub fn new() -> Self {
        Self {
            title: "Assistant".into(),
            model_badge: None,
            timestamp: None,
            timestamp_always: false,
            icon: None,
            no_icon: false,
            state: None,
        }
    }

    /// Its title.
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = title.into();
        self
    }

    /// The model's name it shows, in place of the response's.
    pub fn model_badge(mut self, badge: impl Into<SharedString>) -> Self {
        self.model_badge = Some(badge.into());
        self
    }

    /// When the response came (shown in windows at least 640px wide).
    pub fn timestamp(mut self, timestamp: impl Into<SharedString>) -> Self {
        self.timestamp = Some(timestamp.into());
        self
    }

    /// Shows the timestamp in a narrow window too (it shows from `metrics.wide_from` by default), and keeps it on one
    /// line.
    pub fn timestamp_always(mut self, always: bool) -> Self {
        self.timestamp_always = always;
        self
    }

    /// An icon in place of the orb.
    pub fn icon(mut self, icon: impl IntoElement) -> Self {
        self.icon = Some(icon.into_any_element());
        self
    }

    /// Without an icon or the orb.
    pub fn without_icon(mut self) -> Self {
        self.no_icon = true;
        self
    }

    /// What the header says of the response's state, at its right and before the timestamp, in place of what the
    /// status makes it say. It is drawn in the muted color at the state's font size.
    pub fn state(mut self, state: impl IntoElement) -> Self {
        self.state = Some(state.into_any_element());
        self
    }

    fn render(self, ctx: &Ctx, key: ElementId, window: &mut Window, cx: &mut App) -> AnyElement {
        let ink = ctx.ink;
        let badge = self
            .model_badge
            .filter(|badge| !badge.is_empty())
            .or_else(|| Some(ctx.model_name.clone()).filter(|name| !name.is_empty()));
        let metrics = ctx.metrics;
        let icon = match self.icon {
            Some(icon) => Some(icon),
            None if self.no_icon => None,
            None => Some(
                orb(
                    child_id(&key, "orb"),
                    ctx.status.busy() && ctx.animated,
                    ctx.accent,
                    window,
                    cx,
                )
                .into_any_element(),
            ),
        };
        let title = selected(div(), &ctx.selectors.title)
            .min_w_0()
            .text_size(px(metrics.title_size))
            .font_weight(FontWeight::MEDIUM)
            .text_color(ink.strong());
        let left = div()
            .flex()
            .min_w_0()
            .items_center()
            .gap(px(10.))
            .children(icon)
            .child(if metrics.title_tracking == 0. {
                title.truncate().child(self.title)
            } else {
                // `truncate tracking-[-0.01em]`
                title.child(TrackedText::new(self.title, metrics.title_tracking).truncate())
            })
            .children(badge.map(|badge| {
                let element = selected(div(), &ctx.selectors.model)
                    .truncate()
                    .text_size(px(metrics.badge_size))
                    .text_color(ink.muted());
                if metrics.badge_gpui_text {
                    element.min_w_0().child(badge)
                } else {
                    element.child(TruncatedText::new(badge))
                }
            }));
        let state: Option<AnyElement> = self.state.map(Some).unwrap_or_else(|| match ctx.status {
            AIResponseStatus::Streaming => Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(pulse(
                        div().size(px(6.)).rounded_full().bg(data::hex(EMERALD_500)),
                        child_id(&key, "pulse"),
                    ))
                    .child("Streaming")
                    .into_any_element(),
            ),
            AIResponseStatus::Generating => {
                Some(shimmer("Thinking", child_id(&key, "shimmer"), ctx.animated).into_any_element())
            }
            AIResponseStatus::Cancelled => Some(div().child("Stopped").into_any_element()),
            _ => None,
        });
        let right = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .text_size(px(metrics.state_size))
            .text_color(ink.muted())
            .children(state)
            .children(
                self.timestamp
                    .filter(|_| ctx.sm || self.timestamp_always)
                    .map(|timestamp| {
                        selected(div(), &ctx.selectors.timestamp)
                            .child(timestamp)
                            .tw_tabular_nums()
                            .when(self.timestamp_always, |timestamp| timestamp.whitespace_nowrap())
                    }),
            );
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .child(left)
            .child(right)
            .into_any_element()
    }
}

/// How the orb turns: a turn every 7s while the response is busy, back to 0 over 0.3s after.
struct Spin {
    active: bool,
    since: Instant,
    from: f32,
}

impl Spin {
    fn angle(&self, now: Instant) -> f32 {
        let t = now.duration_since(self.since).as_secs_f32();
        if self.active {
            // `repeat: Infinity` replays the keyframes from where the turning started to 360.
            self.from + (360. - self.from) * (t / 7.).fract()
        } else {
            motion::lerp(self.from, 0., Easing::EASE_IN_OUT.apply((t / 0.3).min(1.)))
        }
    }
}

/// The orb by the title: a conic gradient that turns while the response is busy.
fn orb(id: ElementId, active: bool, accent: Option<Hsla>, window: &mut Window, cx: &mut App) -> Div {
    let state = window.use_keyed_state(id, cx, |_, _| Spin {
        active: false,
        since: Instant::now(),
        from: 0.,
    });
    let now = Instant::now();
    let angle = state.update(cx, |spin, _| {
        if spin.active != active {
            spin.from = spin.angle(now);
            spin.since = now;
            spin.active = active;
        }
        spin.angle(now)
    });
    if active || angle != 0. {
        window.request_animation_frame();
    }
    let colors: Vec<Hsla> = match accent {
        Some(accent) => vec![accent, motion::mix_css(accent, gpui::white(), 0.7), accent],
        None => [0xc7d2fe, 0xfbcfe8, 0xfde68a, 0xa7f3d0, 0xc7d2fe]
            .map(data::hex)
            .to_vec(),
    };
    // Spaced evenly round the circle.
    let last = (colors.len() - 1) as f32;
    let stops: Vec<(f32, Hsla)> = colors.iter().enumerate().map(|(i, &c)| (i as f32 / last, c)).collect();
    let gradient = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            const WEDGES: usize = 120;
            let center = (
                f32::from(bounds.origin.x + bounds.size.width / 2.),
                f32::from(bounds.origin.y + bounds.size.height / 2.),
            );
            let radius = f32::from(bounds.size.width) / 2.;
            let at = |degrees: f32| {
                let radians = degrees.to_radians();
                (center.0 + radius * radians.sin(), center.1 - radius * radians.cos())
            };
            for k in 0..WEDGES {
                let start = 200. + angle + k as f32 * 360. / WEDGES as f32;
                // A little past the next wedge, so no seam shows between them.
                let end = start + 360. / WEDGES as f32 + 0.6;
                let color = Hsla::from(gradient_at(
                    &stops,
                    (k as f32 + 0.5) / WEDGES as f32,
                    Mix::Premultiplied,
                ));
                data::paint_fill(window, &[vec![center, at(start), at(end)]], color);
            }
        },
    )
    .absolute()
    .inset_0();
    div()
        .relative()
        .flex_none()
        .size(px(18.))
        .rounded_full()
        .shadow(vec![crate::theme::shadow(
            0.,
            1.,
            4.,
            0.,
            gpui::rgba(0x7878a059).into(),
        )])
        .child(gradient)
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded_full()
                .border_1()
                .border_color(gpui::white().opacity(0.45)),
        )
}

/// The gray of the "Thinking" shimmer at `x` (0 to 1 across the word), `t` (0 to 1) into its 1.8s: a band of
/// `rgb(212 212 212)` on `rgb(115 115 115)`, on a background 250% as wide moving from 120% to -120%.
fn shimmer_gray(x: f32, t: f32) -> f32 {
    let position = 1.2 - 2.4 * t;
    let offset = -1.5 * position;
    let u = ((x - offset) / 2.5).rem_euclid(1.);
    let level = if u <= 0.35 || u >= 0.65 {
        115.
    } else if u <= 0.5 {
        motion::lerp(115., 212., (u - 0.35) / 0.15)
    } else {
        motion::lerp(212., 115., (u - 0.5) / 0.15)
    };
    level / 255.
}

/// "Thinking", its gray band `t` (0 to 1) into its round: it keeps running with `animated`, and stays where it starts
/// without.
fn shimmer(text: &'static str, id: ElementId, animated: bool) -> AnyElement {
    let draw = move |element: Div, t: f32| {
        let count = text.chars().count() as f32;
        let highlights = text.char_indices().enumerate().map(|(i, (start, c))| {
            let gray = shimmer_gray((i as f32 + 0.5) / count, t);
            let color = gpui::Rgba {
                r: gray,
                g: gray,
                b: gray,
                a: 1.,
            };
            (
                start..start + c.len_utf8(),
                HighlightStyle {
                    color: Some(color.into()),
                    ..Default::default()
                },
            )
        });
        element.child(StyledText::new(text).with_highlights(highlights))
    };
    if animated {
        div()
            .with_animation(id, Animation::new(Duration::from_secs_f32(1.8)).repeat(), draw)
            .into_any_element()
    } else {
        draw(div(), 0.).into_any_element()
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Inline text

/// How a run of inline text looks, from the elements around it.
#[derive(Clone, Copy, Default, PartialEq)]
struct Look {
    strong: bool,
    em: bool,
    /// The underline of a blocked link.
    underline: Option<Hsla>,
}

enum Token {
    Word(String, Look),
    Space(Look),
    Atom(AnyElement),
}

/// What inline text is laid out with.
/// The content's `tracking-[-0.003em]` at its 14.5px, which its quotes, lists and tables keep.
const CONTENT_SPACING: f32 = 14.5 * -0.003;

/// easyui.site's -0.011em on `p`, at the content's 14.5px.
const P_SPACING: f32 = 14.5 * -0.011;

struct Flow<'a> {
    key: &'a ElementId,
    ink: Ink,
    theme: &'a Theme,
    font_size: f32,
    /// The letter spacing of the text, in px: CSS turns an `em` spacing into px where it is set, and the text inside
    /// (bold, inline code) keeps those px.
    spacing: f32,
}

impl Flow<'_> {
    fn styled(&self, element: Div, look: Look) -> Div {
        element
            .when(look.strong, |element| {
                element
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(self.ink.strongest())
            })
            .when(look.em, |element| element.italic())
            .when_some(look.underline, |element, color| {
                element.underline().text_decoration_color(color)
            })
    }

    fn tokens(
        &self,
        nodes: &[Inline],
        look: Look,
        path: &str,
        out: &mut Vec<Token>,
        window: &mut Window,
        cx: &mut App,
    ) {
        for (index, node) in nodes.iter().enumerate() {
            let path = format!("{path}.{index}");
            match node {
                Inline::Text(text) => {
                    let mut word = String::new();
                    for c in text.chars() {
                        if is_js_space(c) {
                            if !word.is_empty() {
                                out.push(Token::Word(std::mem::take(&mut word), look));
                            }
                            out.push(Token::Space(look));
                        } else {
                            word.push(c);
                        }
                    }
                    if !word.is_empty() {
                        out.push(Token::Word(word, look));
                    }
                }
                Inline::Code(code) => out.push(Token::Atom(self.code(code, look))),
                Inline::Strong(children) => {
                    self.tokens(children, Look { strong: true, ..look }, &path, out, window, cx)
                }
                Inline::Em(children) => self.tokens(children, Look { em: true, ..look }, &path, out, window, cx),
                Inline::Link { href, children } => match safe_href(href) {
                    Some(href) => out.push(Token::Atom(self.link(&path, href, children, look, window, cx))),
                    None => self.tokens(
                        children,
                        Look {
                            underline: Some(data::hex(NEUTRAL_400)),
                            ..look
                        },
                        &path,
                        out,
                        window,
                        cx,
                    ),
                },
            }
        }
    }

    /// The boxes of `tokens` in a line that wraps between them (or not, for table cells): each word carries the space
    /// after it, and runs of spaces count as one.
    fn boxes(&self, tokens: Vec<Token>, spacing: f32) -> Vec<AnyElement> {
        enum Piece {
            Text(String, Look),
            Atom(AnyElement),
        }
        let mut pieces: Vec<Piece> = Vec::new();
        let mut space: Option<Look> = None;
        for token in tokens {
            match token {
                Token::Space(look) => {
                    if !pieces.is_empty() && space.is_none() {
                        space = Some(look);
                    }
                }
                token => {
                    if let Some(look) = space.take() {
                        match pieces.last_mut() {
                            Some(Piece::Text(text, last)) if *last == look => text.push(' '),
                            _ => pieces.push(Piece::Text(" ".into(), look)),
                        }
                    }
                    match token {
                        Token::Word(word, look) => match pieces.last_mut() {
                            Some(Piece::Text(text, last)) if *last == look && !text.ends_with(' ') => {
                                text.push_str(&word)
                            }
                            _ => pieces.push(Piece::Text(word, look)),
                        },
                        Token::Atom(atom) => pieces.push(Piece::Atom(atom)),
                        Token::Space(_) => {}
                    }
                }
            }
        }
        pieces
            .into_iter()
            .map(|piece| match piece {
                // `TrackedText` paints no underline, so an underlined word keeps GPUI's text.
                Piece::Text(text, look) if spacing != 0. && look.underline.is_none() => self
                    .styled(div().flex_none().whitespace_nowrap(), look)
                    .child(TrackedText::px(text, px(spacing)))
                    .into_any_element(),
                Piece::Text(text, look) => self
                    .styled(div().flex_none().whitespace_nowrap(), look)
                    .child(text)
                    .into_any_element(),
                Piece::Atom(atom) => atom,
            })
            .collect()
    }

    /// `nodes` laid out in a line that wraps, followed by the caret while streaming.
    fn line(&self, nodes: &[Inline], caret: Option<Hsla>, window: &mut Window, cx: &mut App) -> Div {
        let mut tokens = Vec::new();
        self.tokens(nodes, Look::default(), "inline", &mut tokens, window, cx);
        let mut boxes = self.boxes(tokens, self.spacing);
        if let Some(color) = caret {
            boxes.push(caret_element(child_id(self.key, "caret"), self.font_size, color).into_any_element());
        }
        div().flex().flex_wrap().items_center().children(boxes)
    }

    /// Inline `code`: `rounded-md px-1.5 py-0.5 font-mono text-[0.86em]`, washed and ringed.
    fn code(&self, code: &str, look: Look) -> AnyElement {
        self.styled(
            div(),
            Look {
                underline: None,
                ..look
            },
        )
        .flex_none()
        .whitespace_nowrap()
        .px(px(6.))
        .py(px(2.))
        .relative()
        .rounded(self.theme.rounded_md())
        .bg(self.ink.wash())
        .font_family(self.theme.font_mono.clone())
        .text_size(px(self.font_size * 0.86))
        // The background covers the mono font's ascent and descent, which inline padding does not make taller.
        .line_height(relative(1.32))
        .text_color(self.ink.strong())
        .child(TrackedText::px(code.to_string(), px(self.spacing)))
        .child(ring(self.theme.rounded_md(), self.ink.hair()))
        .into_any_element()
    }

    /// A safe link: an `inline-flex` box that does not wrap, underlined, with an arrow when it leaves the page.
    fn link(
        &self,
        path: &str,
        href: String,
        children: &[Inline],
        look: Look,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let id = child_id(self.key, format!("link-{path}"));
        let pointer = Pointer::of(window, cx, &id);
        let hovered = pointer.hovered;
        let strong = self.ink.strong();
        let decoration = transition_color(
            window,
            cx,
            child_id(&id, "decoration"),
            if hovered {
                strong
            } else {
                self.ink.hex(NEUTRAL_300, NEUTRAL_600)
            },
            Tween::tailwind(0.15),
        );
        let focus = keyed_focus(window, cx, child_id(&id, "focus"), true);
        let focused = crate::focus::is_focus_visible(&focus, window, cx);
        let external = is_external(&href);
        let look = Look {
            strong: false,
            underline: None,
            ..look
        };
        // Each child of the `inline-flex` box is a box of its own, 2px from the next.
        let parts: Vec<AnyElement> = children
            .iter()
            .enumerate()
            .map(|(index, node)| {
                let mut tokens = Vec::new();
                self.tokens(
                    std::slice::from_ref(node),
                    look,
                    &format!("{path}.{index}"),
                    &mut tokens,
                    window,
                    cx,
                );
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    // The link's underline is the box's text decoration, which `TrackedText` does not paint.
                    .children(self.boxes(tokens, 0.))
                    .into_any_element()
            })
            .collect();
        let size = self.font_size * 0.7;
        let theme = self.theme.clone();
        let open = href.clone();
        let element = div()
            .id(id)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .whitespace_nowrap()
            .font_weight(FontWeight::MEDIUM)
            .text_color(strong)
            .underline()
            .text_decoration_color(decoration)
            .cursor_pointer()
            .children(parts)
            .when(external, |element| {
                element.child(div().relative().top(px(self.font_size * 0.05)).child(ico(
                    EXTERNAL,
                    size,
                    2.,
                    self.ink.faint(),
                )))
            })
            .when(focused, |element| {
                element.children(data::focus_rings(
                    theme.rounded_sm(),
                    data::focus_ring_color(&theme),
                    &theme,
                ))
            })
            // A link opens on Enter, not on Space.
            .on_click(move |event, _, cx| {
                if crate::focus::clicked_by(event, KeyboardButton::Enter) {
                    cx.open_url(&open)
                }
            });
        data::tab_button(pointer.track(element), &focus).into_any_element()
    }
}

/// EasyUI's `Caret`: a 2px bar, `1.05em` tall, blinking every 1.1s.
fn caret_element(id: ElementId, font_size: f32, color: Hsla) -> impl IntoElement {
    div()
        .flex_none()
        .ml(px(3.))
        .w(px(2.))
        .h(px(font_size * 1.05))
        .rounded_full()
        .bg(color)
        .with_animation(id, Animation::new(Duration::from_secs_f32(1.1)).repeat(), |caret, t| {
            caret.opacity(motion::opacity_keyframes(&[1., 0.15, 1.], t, Easing::EASE_IN_OUT))
        })
}

// ---------------------------------------------------------------------------------------------------------------
// Content

/// The skeleton while generating, the error, "Ready when you are.", or the Markdown.
fn content(ctx: &Ctx, key: ElementId, window: &mut Window, cx: &mut App) -> AnyElement {
    let theme = cx.theme().clone();
    let ink = ctx.ink;
    if ctx.status == AIResponseStatus::Generating && ctx.content.is_empty() {
        return div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .py_5()
            .children([0.75, 11. / 12., 0.5].into_iter().enumerate().map(|(i, width)| {
                div()
                    .h(px(10.))
                    .w(relative(width))
                    .rounded_full()
                    .bg(ink.alpha(0.06, 0.07))
                    .with_animation(
                        child_id(&key, format!("skeleton-{i}")),
                        Animation::new(Duration::from_secs_f32(1.6)).repeat(),
                        move |bar, t| {
                            let t = crate::overlay::delayed(t, 1.6, i as f32 * 0.15);
                            bar.opacity(motion::opacity_keyframes(&[0.5, 1., 0.5], t, Easing::EASE_IN_OUT))
                        },
                    )
            }))
            .into_any_element();
    }
    if ctx.status == AIResponseStatus::Error {
        let retry = ctx.on_regenerate.clone().map(|regenerate| {
            let (button, _) = data::button(
                window,
                cx,
                child_id(&key, "retry"),
                true,
                theme.rounded_md(),
                1.,
                |_| gpui::transparent_black(),
            );
            button
                .mt_2()
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(ink.strong())
                .child(
                    div()
                        .relative()
                        .underline()
                        .text_decoration_color(data::hex(NEUTRAL_300))
                        .child("Try again"),
                )
                .on_click(move |_, window, cx| regenerate(window, cx))
        });
        let message: SharedString = if ctx.content.is_empty() {
            "The connection dropped or the model timed out.".into()
        } else {
            ctx.content.clone()
        };
        return div()
            .my_5()
            .flex()
            .items_start()
            .gap_3()
            .relative()
            .rounded(theme.rounded_xl())
            .bg(data::hex(ROSE_500).opacity(0.06))
            .p_4()
            .child(div().mt(px(2.)).child(ico(ALERT, 16., 1.7, data::hex(ROSE_500))))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .flex_1()
                    .text_size(px(13.))
                    .line_height(relative(1.625))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ink.strong())
                            .child("Couldn\u{2019}t finish this response"),
                    )
                    .child(div().mt(px(2.)).text_color(ink.muted()).child(message))
                    .children(retry.map(|retry| div().flex().child(retry))),
            )
            .child(ring(theme.rounded_xl(), data::hex(ROSE_500).opacity(0.2)))
            .into_any_element();
    }
    if ctx.content.is_empty() {
        return div()
            .py_8()
            .flex()
            .justify_center()
            .text_size(px(13.))
            .text_color(ink.muted())
            .child("Ready when you are.")
            .into_any_element();
    }

    let blocks = parse_markdown(&ctx.content);
    let streaming = ctx.status == AIResponseStatus::Streaming;
    let last = blocks.len().saturating_sub(1);
    let text = ink.text();
    let mut children: Vec<AnyElement> = Vec::new();
    for (idx, block) in blocks.iter().enumerate() {
        let block_key = child_id(&key, format!("{idx}-{}", block.kind()));
        let caret = (streaming && idx == last).then_some(());
        let flow = |font_size: f32, spacing: f32| Flow {
            key: &block_key,
            ink,
            theme: &theme,
            font_size,
            spacing,
        };
        let node: AnyElement = match block {
            Block::Heading { level, text } => {
                let size = [19., 16.5, 15., 14.5][level.clamp(&1, &4) - 1];
                let color = ink.strongest();
                div()
                    .pt_2()
                    .text_size(px(size))
                    .line_height(relative(1.375))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color)
                    // `tracking-[-0.02em]`
                    .child(flow(size, size * -0.02).line(&parse_inline(text), caret.map(|_| color), window, cx))
                    .into_any_element()
            }
            // easyui.site gives `p` -0.011em.
            Block::Paragraph(paragraph) => flow(14.5, P_SPACING)
                .line(&parse_inline(paragraph), caret.map(|_| text), window, cx)
                .into_any_element(),
            Block::Code { lang, code } => {
                let figure = code_figure(
                    child_id(&block_key, "code"),
                    lang.into(),
                    code.into(),
                    None,
                    ink,
                    window,
                    cx,
                );
                // The figure's `my-4` adds to the content's padding at its ends; between blocks it collapses into
                // their 16px.
                div()
                    .when(idx == 0, |wrapper| wrapper.mt_4())
                    .when(idx == last && !streaming, |wrapper| wrapper.mb_4())
                    .child(figure)
                    .into_any_element()
            }
            Block::List { ordered, items } => {
                let count = items.len();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .children(items.iter().enumerate().map(|(j, item)| {
                        let marker = if *ordered {
                            div()
                                .child(format!("{}.", j + 1))
                                .tw_tabular_nums()
                                // The marker's trailing space.
                                .mr(px(14.5 * 0.25))
                        } else {
                            // Chrome paints `disc` as a circle (ascent × 2/3 + 1) / 2 wide, 7px and its 1px inset
                            // before the item, in the middle of the line (Geist's ascent at 14.5px is 15px).
                            div().mr(px(7.5)).size(px(5.5)).rounded_full().bg(ink.faint())
                        };
                        let item_caret = (caret.is_some() && j + 1 == count).then_some(text);
                        let item_key = child_id(&block_key, format!("item-{j}"));
                        let item_flow = Flow {
                            key: &item_key,
                            ink,
                            theme: &theme,
                            font_size: 14.5,
                            spacing: CONTENT_SPACING,
                        };
                        div()
                            .flex()
                            .child(
                                div()
                                    .w(px(20.))
                                    .h(px(14.5 * 1.7))
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .text_color(ink.faint())
                                    .child(marker),
                            )
                            .child(div().flex_1().min_w_0().pl_1().child(item_flow.line(
                                &parse_inline(item),
                                item_caret,
                                window,
                                cx,
                            )))
                    }))
                    .into_any_element()
            }
            Block::Quote(quote) => {
                let color = ink.muted();
                div()
                    .border_l_2()
                    .border_color(ink.alpha(0.1, 0.15))
                    .pl_4()
                    .text_color(color)
                    .child(flow(14.5, CONTENT_SPACING).line(&parse_inline(quote), caret.map(|_| color), window, cx))
                    .into_any_element()
            }
            Block::Rule => div().h(px(1.)).bg(ink.alpha(0.08, 0.08)).into_any_element(),
            Block::Table { headers, rows } => {
                md_table(child_id(&block_key, "table"), headers, rows, ink, &theme, window, cx).into_any_element()
            }
        };
        let progress = motion::animate_from(
            window,
            cx,
            child_id(&block_key, "enter"),
            if streaming && ctx.animated { 0. } else { 1. },
            1.,
            Tween::new(0.28, data::EASE_OUT),
        );
        children.push(
            div()
                .relative()
                .top(px(5. * (1. - progress)))
                .opacity(progress.clamp(0., 1.))
                .child(node)
                .into_any_element(),
        );
    }
    if streaming
        && blocks
            .last()
            .is_some_and(|block| matches!(block, Block::Code { .. } | Block::Table { .. } | Block::Rule))
    {
        children.push(
            div()
                .h(px(14.5 * 1.7))
                .flex()
                .items_center()
                .child(caret_element(child_id(&key, "caret"), 14.5, text))
                .into_any_element(),
        );
    }
    div()
        .flex()
        .flex_col()
        .gap_4()
        .py_5()
        .text_size(px(14.5))
        .line_height(relative(1.7))
        .text_color(text)
        .children(children)
        .into_any_element()
}

/// The widths measured for a Markdown table.
#[derive(Default)]
struct TableWidths {
    /// The widest cell of each column, with its padding.
    natural: Vec<f32>,
    room: f32,
}

fn md_table(
    id: ElementId,
    headers: &[String],
    rows: &[Vec<String>],
    ink: Ink,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let columns = rows.iter().map(Vec::len).chain([headers.len()]).max().unwrap_or(0);
    let state = window.use_keyed_state(child_id(&id, "widths"), cx, |_, _| TableWidths::default());
    let (natural, room) = {
        let state = state.read(cx);
        (state.natural.clone(), state.room)
    };
    let measuring = Rc::new(RefCell::new(vec![0f32; columns]));
    let room = room.max(320.);
    let natural: Vec<f32> = (0..columns).map(|i| natural.get(i).copied().unwrap_or(0.)).collect();
    let sum: f32 = natural.iter().sum();
    let widths: Vec<f32> = natural
        .iter()
        .map(|&width| {
            if sum >= room {
                width
            } else if sum > 0. {
                width + (room - sum) * width / sum
            } else {
                room / columns.max(1) as f32
            }
        })
        .collect();
    let total: f32 = widths.iter().sum::<f32>().max(room);
    let cell = |column: usize, font_size: f32, text: &str, key: ElementId, window: &mut Window, cx: &mut App| {
        let measuring = measuring.clone();
        let flow = Flow {
            key: &key,
            ink,
            theme,
            font_size,
            spacing: CONTENT_SPACING,
        };
        let mut tokens = Vec::new();
        flow.tokens(&parse_inline(text), Look::default(), "cell", &mut tokens, window, cx);
        let content = div()
            .flex()
            .flex_none()
            .items_center()
            .children(flow.boxes(tokens, flow.spacing))
            .child(layout::on_bounds(move |bounds, _, _| {
                let width = f32::from(bounds.size.width) + 28.;
                let mut measuring = measuring.borrow_mut();
                measuring[column] = measuring[column].max(width);
            }));
        div()
            .w(px(widths[column]))
            .flex_none()
            .px(px(14.))
            .py(px(10.))
            .child(content.relative())
    };
    let header = div()
        .flex()
        .rounded_t(theme.rounded_xl())
        .bg(ink.wash())
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(ink.muted())
        .children((0..columns).map(|column| {
            let text = headers.get(column).map_or("", String::as_str);
            cell(column, 11.5, text, child_id(&id, format!("th-{column}")), window, cx)
        }));
    let count = rows.len();
    let body: Vec<Div> = rows
        .iter()
        .enumerate()
        .map(|(r, row)| {
            div()
                .flex()
                .when(r + 1 < count, |tr| tr.border_b_1().border_color(ink.alpha(0.06, 0.06)))
                .text_color(ink.text())
                .children((0..columns).map(|column| {
                    let text = row.get(column).map_or("", String::as_str);
                    cell(column, 13., text, child_id(&id, format!("td-{r}-{column}")), window, cx)
                }))
        })
        .collect();
    let commit = layout::on_bounds(move |bounds, window, cx| {
        let room = f32::from(bounds.size.width);
        let measured = measuring.borrow().clone();
        let changed = state.update(cx, |state, _| {
            let changed = (state.room - room).abs() > 0.5
                || state.natural.len() != measured.len()
                || state.natural.iter().zip(&measured).any(|(a, b)| (a - b).abs() > 0.5);
            state.room = room;
            state.natural = measured;
            changed
        });
        if changed {
            window.request_animation_frame();
        }
    });
    // The ring goes outside the box that scrolls, which would clip it.
    div()
        .relative()
        .w_full()
        .child(
            div()
                .id(id)
                .relative()
                .w_full()
                .rounded(theme.rounded_xl())
                .overflow_x_scroll()
                .text_size(px(13.))
                .child(div().w(px(total)).child(header).children(body))
                .child(commit),
        )
        .child(ring(theme.rounded_xl(), ink.hair()))
}

/// EasyUI's `CodeBlock` without its `my-4`.
fn code_figure(
    id: ElementId,
    language: SharedString,
    code: SharedString,
    filename: Option<SharedString>,
    ink: Ink,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let theme = cx.theme().clone();
    let state = window.use_keyed_state(child_id(&id, "copy"), cx, |_, _| Copied::default());
    let copied = state.read(cx).copied;
    let button_id = child_id(&id, "copy-button");
    let (button, pointer) = data::button(window, cx, button_id.clone(), true, theme.rounded_md(), 1., |_| {
        gpui::transparent_black()
    });
    let emerald = data::hex(EMERALD_500);
    let color = transition_color(
        window,
        cx,
        child_id(&button_id, "color"),
        if pointer.hovered { ink.strong() } else { ink.muted() },
        Tween::tailwind(0.15),
    );
    let text = code.to_string();
    let button = button
        .h_7()
        .gap(px(6.))
        .px_2()
        .text_size(px(11.5))
        .text_color(if copied { emerald } else { color })
        .child(if copied {
            ico(CHECK, 12., 2.2, emerald)
        } else {
            ico(COPY, 12., 1.7, color)
        })
        .child(div().relative().child(if copied { "Copied" } else { "Copy" }))
        .on_click(move |_, _, cx| copy(&state, text.clone(), cx));
    // `<pre tabIndex={0}>`: a tab stop that ← and → scroll while it has the focus.
    let focus = keyed_focus(window, cx, child_id(&id, "pre-focus"), true);
    let focused = crate::focus::is_focus_visible(&focus, window, cx);
    let scroll = window
        .use_keyed_state(child_id(&id, "pre-scroll"), cx, |_, _| ScrollHandle::new())
        .read(cx)
        .clone();
    let keys = scroll.clone();
    let pre = div()
        .id(child_id(&id, "pre"))
        .relative()
        .overflow_x_scroll()
        .track_scroll(&scroll)
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if crate::focus::scroll_by_key(&keys, event, true, false) {
                cx.stop_propagation();
                window.refresh();
            }
        })
        .px(px(14.))
        .pb(px(14.))
        .pt(px(2.))
        .font_family(theme.font_mono.clone())
        .text_size(px(12.5))
        .line_height(relative(1.7))
        .text_color(ink.hex(NEUTRAL_800, NEUTRAL_200))
        .when(!code.is_empty(), |pre| pre.child(div().whitespace_nowrap().child(code)))
        .when(focused, |pre| {
            pre.child(
                div()
                    .absolute()
                    .inset_0()
                    .border_2()
                    .border_color(data::hex(NEUTRAL_400).opacity(0.6)),
            )
            .child(
                div()
                    .absolute()
                    .top(px(-4.))
                    .left_0()
                    .right_0()
                    .h(px(2.))
                    .bg(theme.indicator_active),
            )
        });
    div()
        .relative()
        .rounded(theme.rounded_xl())
        .bg(ink.wash())
        .child(
            div()
                .flex()
                .h_9()
                .items_center()
                .justify_between()
                .pl(px(14.))
                .pr(px(6.))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(theme.font_mono.clone())
                        .text_size(px(11.))
                        .text_color(ink.muted())
                        .child(TruncatedText::new(filename.unwrap_or(language))),
                )
                .child(button),
        )
        .child(data::tab_button(pre, &focus))
        .child(ring(theme.rounded_xl(), ink.hair()))
}

/// A block of code with its language (or file name) and a copy button: EasyUI's `CodeBlock`.
#[derive(IntoElement)]
pub struct CodeBlock {
    id: ElementId,
    language: SharedString,
    code: SharedString,
    filename: Option<SharedString>,
}

impl CodeBlock {
    /// A block `id` of `code`.
    pub fn new(id: impl Into<ElementId>, code: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            language: "text".into(),
            code: code.into(),
            filename: None,
        }
    }

    /// Its language, shown when it has no file name ("text" by default).
    pub fn language(mut self, language: impl Into<SharedString>) -> Self {
        self.language = language.into();
        self
    }

    /// The file name it shows.
    pub fn filename(mut self, filename: impl Into<SharedString>) -> Self {
        self.filename = Some(filename.into());
        self
    }
}

impl RenderOnce for CodeBlock {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let ink = Ink::of(cx.theme().is_dark());
        div().my_4().child(code_figure(
            self.id,
            self.language,
            self.code,
            self.filename,
            ink,
            window,
            cx,
        ))
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Sources and tools

/// The sources of a response, behind a button that shows and hides them.
pub struct AIResponseSources {
    sources: Option<Vec<AIResponseSource>>,
    title: SharedString,
    default_expanded: bool,
}

impl Default for AIResponseSources {
    fn default() -> Self {
        Self::new()
    }
}

impl AIResponseSources {
    /// The response's sources, titled "Sources", hidden at first.
    pub fn new() -> Self {
        Self {
            sources: None,
            title: "Sources".into(),
            default_expanded: false,
        }
    }

    /// Sources in place of the response's.
    pub fn sources(mut self, sources: impl IntoIterator<Item = AIResponseSource>) -> Self {
        self.sources = Some(sources.into_iter().collect());
        self
    }

    /// The button's title.
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = title.into();
        self
    }

    /// Whether the sources show at first.
    pub fn default_expanded(mut self, expanded: bool) -> Self {
        self.default_expanded = expanded;
        self
    }

    fn render(self, ctx: &Ctx, key: ElementId, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        let sources = self.sources.unwrap_or_else(|| ctx.sources.clone());
        if sources.is_empty() {
            return None;
        }
        let ink = ctx.ink;
        let theme = cx.theme().clone();
        let expanded = self.default_expanded;
        let state = window.use_keyed_state(child_id(&key, "open"), cx, move |_, _| expanded);
        let open = *state.read(cx);
        let (button, pointer) = data::button(
            window,
            cx,
            child_id(&key, "toggle"),
            true,
            theme.rounded_lg(),
            1.,
            |_| gpui::transparent_black(),
        );
        let color = transition_color(
            window,
            cx,
            child_id(&key, "toggle-color"),
            if pointer.hovered { ink.strong() } else { ink.muted() },
            ctx.tween(Tween::tailwind(0.15)),
        );
        let angle = motion::animate(
            window,
            cx,
            child_id(&key, "chevron"),
            if open { 180. } else { 0. },
            ctx.tween(Tween::tailwind(0.2)),
        );
        let toggle = button
            .h_8()
            .gap(px(6.))
            .pr_2()
            .text_size(px(12.5))
            .text_color(color)
            .child(ico(CHEVRON, 14., 1.7, color).rotate(angle.to_radians()))
            .child(div().relative().child(self.title))
            .child(
                div()
                    .relative()
                    .text_color(ink.faint())
                    .child(sources.len().to_string())
                    .tw_tabular_nums(),
            )
            .on_click(move |_, _, cx| {
                state.update(cx, |open, cx| {
                    *open = !*open;
                    cx.notify();
                })
            });
        let progress = shown(ctx, window, cx, child_id(&key, "list"), open);
        let list = progress.map(|progress| {
            let rows: Vec<AnyElement> = sources
                .iter()
                .enumerate()
                .map(|(i, source)| {
                    source_row(
                        child_id(&key, format!("source-{i}")),
                        i,
                        source,
                        ink,
                        &theme,
                        window,
                        cx,
                    )
                })
                .collect();
            crate::layout::auto_height(
                window,
                cx,
                child_id(&key, "list-height"),
                progress,
                div().flex().flex_col().children(rows),
            )
            .opacity(progress.clamp(0., 1.))
        });
        // `inline-flex`: the button is as wide as what it holds.
        Some(
            div()
                .pt_2()
                .child(div().flex().child(toggle))
                .children(list)
                .into_any_element(),
        )
    }
}

/// `AnimatePresence initial={false}` around a list that grows from `height: 0` on a 0.4s spring: its progress while
/// shown or leaving.
fn shown(ctx: &Ctx, window: &mut Window, cx: &mut App, key: ElementId, open: bool) -> Option<f32> {
    let target = if open { 1. } else { 0. };
    let transition: motion::Transition = if ctx.animated {
        Spring::from_duration(0.4, 0.).into()
    } else {
        ctx.tween(Tween::tailwind(0.)).into()
    };
    let progress = motion::animate_from(window, cx, key, target, target, transition);
    (open || progress > 0.).then_some(progress)
}

fn source_row(
    id: ElementId,
    index: usize,
    source: &AIResponseSource,
    ink: Ink,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let href = source.url.as_ref().and_then(|url| safe_href(url));
    let host = href.as_deref().map(host_of).unwrap_or_default();
    let external = href.as_deref().is_some_and(is_external);
    // `items-baseline` (GPUI aligns the bottoms): the 13px title and the 11.5px host, each on a line 1.5 times its size.
    let [title_top, host_top] = text::baseline_margins([text::baseline(13., 19.5), text::baseline(11.5, 17.25)]);
    let middle = div()
        .min_w_0()
        .flex_1()
        .child(
            div()
                .flex()
                .items_start()
                .gap_2()
                .child(
                    div()
                        .mt(title_top)
                        .min_w_0()
                        .truncate()
                        .text_size(px(13.))
                        .line_height(px(19.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(ink.strong())
                        .child(TruncatedText::new(source.title.clone())),
                )
                .when(!host.is_empty(), |row| {
                    row.child(
                        div()
                            .mt(host_top)
                            .flex_none()
                            .text_size(px(11.5))
                            .line_height(px(17.25))
                            .text_color(ink.faint())
                            .child(host),
                    )
                }),
        )
        .children(source.snippet.clone().map(|snippet| {
            div()
                .mt(px(2.))
                .truncate()
                .text_size(px(12.))
                .text_color(ink.muted())
                .child(TruncatedText::new(snippet))
        }));
    let number = div()
        .mt(px(1.))
        .w_4()
        .flex_none()
        .flex()
        .justify_end()
        .text_size(px(11.5))
        .text_color(ink.faint())
        .child((index + 1).to_string())
        .tw_tabular_nums();
    let arrow = external.then(|| div().mt(px(2.)).child(ico(EXTERNAL, 12., 1.7, ink.faint())));
    match href {
        Some(href) => {
            let hovered = Pointer::of(window, cx, &id).hovered;
            let bg = transition_color(
                window,
                cx,
                child_id(&id, "bg"),
                if hovered {
                    ink.alpha(0.035, 0.04)
                } else {
                    ink.alpha(0., 0.)
                },
                Tween::tailwind(0.15),
            );
            let (row, _) = data::button(window, cx, id, true, theme.rounded_xl(), 1., |_| bg);
            row.items_start()
                .justify_start()
                .gap_3()
                .px(px(10.))
                .py_2()
                .child(number.relative())
                .child(middle.relative())
                .children(arrow.map(|arrow| arrow.relative()))
                .on_click(move |event, _, cx| {
                    if crate::focus::clicked_by(event, KeyboardButton::Enter) {
                        cx.open_url(&href)
                    }
                })
                .into_any_element()
        }
        None => div()
            .flex()
            .items_start()
            .gap_3()
            .rounded(theme.rounded_xl())
            .px(px(10.))
            .py_2()
            .child(number)
            .child(middle)
            .children(arrow)
            .into_any_element(),
    }
}

/// "Used N tools", which shows the tools when pressed.
pub struct AIResponseToolsSummary {
    tool_count: usize,
    tools: Vec<AIResponseTool>,
    on_toggle_details: Option<Handler>,
}

impl AIResponseToolsSummary {
    /// A summary of `tool_count` tools (none shows nothing).
    pub fn new(tool_count: usize) -> Self {
        Self {
            tool_count,
            tools: Vec::new(),
            on_toggle_details: None,
        }
    }

    /// The tools it lists when open.
    pub fn tools(mut self, tools: impl IntoIterator<Item = AIResponseTool>) -> Self {
        self.tools = tools.into_iter().collect();
        self
    }

    /// Runs whenever it is pressed.
    pub fn on_toggle_details(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_toggle_details = Some(Rc::new(handler));
        self
    }

    fn render(self, ctx: &Ctx, key: ElementId, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        if self.tool_count == 0 {
            return None;
        }
        let ink = ctx.ink;
        let theme = cx.theme().clone();
        let state = window.use_keyed_state(child_id(&key, "open"), cx, |_, _| false);
        let open = *state.read(cx);
        let button_id = child_id(&key, "toggle");
        let (button, pointer) = ButtonLook {
            enabled: true,
            radius: px(16.),
            press_scale: 0.98,
            press: Tween::tailwind(0.15).into(),
            ring: Some(data::focus_ring_color(&theme)),
            outline: true,
            shadow: crate::tailwind::ShadowSize::None,
        }
        .build(window, cx, button_id.clone(), |_| Ground {
            bg: ink.alpha(0.03, 0.03),
            border: None,
            ring: Some(ink.hair()),
        });
        let color = transition_color(
            window,
            cx,
            child_id(&button_id, "color"),
            if pointer.hovered { ink.strong() } else { ink.muted() },
            ctx.tween(Tween::tailwind(0.15)),
        );
        let angle = motion::animate(
            window,
            cx,
            child_id(&key, "chevron"),
            if open { 180. } else { 0. },
            ctx.tween(Tween::tailwind(0.2)),
        );
        let count = self.tool_count;
        let on_toggle = self.on_toggle_details.clone();
        let toggle = button
            .h_8()
            .gap_2()
            .pl_3()
            .pr(px(10.))
            .text_size(px(12.5))
            .text_color(color)
            .child(ico(TOOL, 12., 1.7, color))
            .child(
                div()
                    .relative()
                    .child(format!("Used {count} {}", if count == 1 { "tool" } else { "tools" })),
            )
            .child(ico(CHEVRON, 12., 1.7, color).rotate(angle.to_radians()))
            .on_click(move |_, window, cx| {
                state.update(cx, |open, cx| {
                    *open = !*open;
                    cx.notify();
                });
                if let Some(on_toggle) = &on_toggle {
                    on_toggle(window, cx);
                }
            });
        let progress = shown(ctx, window, cx, child_id(&key, "list"), open && !self.tools.is_empty());
        let list = progress.map(|progress| {
            let rows: Vec<AnyElement> = self
                .tools
                .iter()
                .enumerate()
                .map(|(i, tool)| {
                    let dot = div().flex_none().size(px(6.)).rounded_full();
                    let dot: AnyElement = match tool.status {
                        ToolStatus::Success => dot.bg(data::hex(EMERALD_500)).into_any_element(),
                        ToolStatus::Running => {
                            pulse(dot.bg(data::hex(AMBER_400)), child_id(&key, format!("dot-{i}"))).into_any_element()
                        }
                        _ => dot.bg(data::hex(ROSE_500)).into_any_element(),
                    };
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .px_1()
                        .py(px(6.))
                        .text_size(px(12.5))
                        .child(
                            div().flex().min_w_0().items_center().gap(px(10.)).child(dot).child(
                                div()
                                    .truncate()
                                    .font_family(theme.font_mono.clone())
                                    .text_color(ink.text())
                                    .child(TruncatedText::new(tool.name.clone())),
                            ),
                        )
                        .children(tool.duration.clone().map(|duration| {
                            div()
                                .flex_none()
                                .text_color(ink.faint())
                                .child(duration)
                                .tw_tabular_nums()
                        }))
                        .into_any_element()
                })
                .collect();
            crate::layout::auto_height(
                window,
                cx,
                child_id(&key, "list-height"),
                progress,
                div().flex().flex_col().children(rows),
            )
            .opacity(progress.clamp(0., 1.))
        });
        // `inline-flex`: the button is as wide as what it holds.
        Some(
            div()
                .pt_1()
                .child(div().flex().child(toggle))
                .children(list)
                .into_any_element(),
        )
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Content and actions

/// The content of a response: the skeleton while it generates, the error, or its Markdown.
#[derive(Default)]
pub struct AIResponseContent;

impl AIResponseContent {
    /// The response's content.
    pub fn new() -> Self {
        Self
    }
}

type TooltipBuilder = Rc<dyn Fn(&mut Window, &mut App) -> AnyView>;
type CopyIcon = Rc<dyn Fn(bool, Pixels, f32, Hsla) -> AnyElement>;
type RegenerateIcon = Rc<dyn Fn(bool, Pixels, f32, Hsla) -> AnyElement>;

/// The buttons under a response: copy, regenerate (with [`AIResponse::on_regenerate`]), good and poor.
pub struct AIResponseActions {
    feedback: bool,
    focusable: bool,
    copy_focus: Option<FocusHandle>,
    regenerate_focus: Option<FocusHandle>,
    copy_scroll: Option<ScrollHandle>,
    regenerate_scroll: Option<ScrollHandle>,
    focus_outline: bool,
    copy_tooltip: Option<TooltipBuilder>,
    regenerate_tooltip: Option<TooltipBuilder>,
    copy_icon: Option<CopyIcon>,
    regenerate_icon: Option<RegenerateIcon>,
}

impl Default for AIResponseActions {
    fn default() -> Self {
        Self::new()
    }
}

impl AIResponseActions {
    /// The response's actions.
    pub fn new() -> Self {
        Self {
            feedback: true,
            focusable: true,
            copy_focus: None,
            regenerate_focus: None,
            copy_scroll: None,
            regenerate_scroll: None,
            focus_outline: true,
            copy_tooltip: None,
            regenerate_tooltip: None,
            copy_icon: None,
            regenerate_icon: None,
        }
    }

    /// Whether the good and poor buttons show (they do by default). Without them, the line between them and the
    /// regenerate button goes too.
    pub fn feedback(mut self, feedback: bool) -> Self {
        self.feedback = feedback;
        self
    }

    /// Whether the buttons take the focus: by Tab, and by a press (`true` by default). Without it, the focus stays
    /// where it is, and the handles of [`AIResponseActions::copy_focus_handle`] and
    /// [`AIResponseActions::regenerate_focus_handle`] are not used.
    pub fn focusable(mut self, focusable: bool) -> Self {
        self.focusable = focusable;
        self
    }

    /// The focus handle of the copy button, in place of one of its own.
    pub fn copy_focus_handle(mut self, handle: &FocusHandle) -> Self {
        self.copy_focus = Some(handle.clone());
        self
    }

    /// The focus handle of the regenerate button, in place of one of its own. It is a tab stop only while the button
    /// is enabled.
    pub fn regenerate_focus_handle(mut self, handle: &FocusHandle) -> Self {
        self.regenerate_focus = Some(handle.clone());
        self
    }

    /// Whether a button that a key reached also shows the page's `:focus-visible` outline (2px of the theme's
    /// `indicator_active`, 2px out) round its own ring (`true` by default). Without it, only the ring shows.
    pub fn focus_outline(mut self, outline: bool) -> Self {
        self.focus_outline = outline;
        self
    }

    /// A scroll handle that follows the copy button (GPUI's `track_scroll`): its `bounds()` are where the button was
    /// drawn last, for an app that scrolls the button into view when Tab reaches it.
    pub fn copy_scroll_handle(mut self, handle: &ScrollHandle) -> Self {
        self.copy_scroll = Some(handle.clone());
        self
    }

    /// A scroll handle that follows the regenerate button, as [`AIResponseActions::copy_scroll_handle`] does the copy
    /// button.
    pub fn regenerate_scroll_handle(mut self, handle: &ScrollHandle) -> Self {
        self.regenerate_scroll = Some(handle.clone());
        self
    }

    /// The tooltip of the copy button, which the pointer rests on.
    pub fn copy_tooltip(mut self, tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self {
        self.copy_tooltip = Some(Rc::new(tooltip));
        self
    }

    /// The tooltip of the regenerate button.
    pub fn regenerate_tooltip(mut self, tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self {
        self.regenerate_tooltip = Some(Rc::new(tooltip));
        self
    }

    /// The copy button's icon, in place of the sheets: `icon(copied, size, press, color)` draws it `size` wide in `color`
    /// (the check's color once it has copied), and `press` is the scale a pressed button shrinks to (1 while it is not
    /// pressed). `size` is not shrunk: to shrink as a browser does, draw an [`svg`](gpui::svg) of `size` with
    /// `with_transformation(Transformation::scale(size(press, press)))`, which scales the icon drawn at its size (an icon
    /// drawn again at a smaller size has lines of another weight).
    pub fn copy_icon(mut self, icon: impl Fn(bool, Pixels, f32, Hsla) -> AnyElement + 'static) -> Self {
        self.copy_icon = Some(Rc::new(icon));
        self
    }

    /// The regenerate button's icon: `icon(busy, size, press, color)` draws it, with `size` and `press` as
    /// [`AIResponseActions::copy_icon`] gives them. While busy, it is the icon that turns in place of the arrow EasyUI
    /// turns, so it is for the caller to turn it.
    pub fn regenerate_icon(mut self, icon: impl Fn(bool, Pixels, f32, Hsla) -> AnyElement + 'static) -> Self {
        self.regenerate_icon = Some(Rc::new(icon));
        self
    }
}

/// EasyUI's `iconBtn`: `h-8 min-w-8 rounded-lg`, washed and darkened under the pointer, shrinking to 0.94 when
/// pressed. `icon` draws the icon at a size and in a color.
#[allow(clippy::too_many_arguments)]
fn icon_button(
    id: ElementId,
    enabled: bool,
    pressed: bool,
    focus: ButtonFocus,
    outline: bool,
    ctx: &Ctx,
    window: &mut Window,
    cx: &mut App,
    icon: impl FnOnce(f32, f32, Hsla) -> AnyElement,
) -> Stateful<Div> {
    let colors = &ctx.colors;
    let theme = cx.theme().clone();
    let hovered = enabled && Pointer::of(window, cx, &id).hovered;
    let bg = transition_color(
        window,
        cx,
        child_id(&id, "bg"),
        if hovered {
            colors.button_hover_background
        } else if pressed {
            colors.button_pressed_background
        } else {
            colors.button_hover_background.opacity(0.)
        },
        ctx.tween(Tween::tailwind(0.15)),
    );
    let color = transition_color(
        window,
        cx,
        child_id(&id, "color"),
        if pressed {
            colors.button_active_text
        } else if hovered {
            colors.button_hover_text
        } else {
            colors.button_text
        },
        ctx.tween(Tween::tailwind(0.15)),
    );
    let (button, _, scale) = ButtonLook {
        enabled,
        radius: ctx.metrics.button_radius.map_or(theme.rounded_lg(), px),
        press_scale: 0.94,
        press: ctx.tween(Tween::tailwind(0.15)).into(),
        ring: Some(colors.focus_ring),
        outline,
        shadow: crate::tailwind::ShadowSize::None,
    }
    .build_focused(window, cx, id, focus, |_| Ground::from(bg));
    let size = px(if ctx.sm {
        ctx.metrics.button_size
    } else {
        ctx.metrics.button_size_narrow
    });
    button
        .h(size)
        .min_w(size)
        .when(!enabled, |button| button.opacity(0.3))
        .child(div().relative().child(icon(ctx.metrics.icon_size, scale, color)))
}

fn actions(part: AIResponseActions, ctx: &Ctx, key: ElementId, window: &mut Window, cx: &mut App) -> AnyElement {
    let busy = ctx.status.busy();
    let copied = ctx.copied.read(cx).copied;
    let emerald = ctx.colors.copied;
    let focus_of = |handle: Option<FocusHandle>| match (part.focusable, handle) {
        (false, _) => ButtonFocus::None,
        (true, Some(handle)) => ButtonFocus::Handle(handle),
        (true, None) => ButtonFocus::Own,
    };
    let state = ctx.copied.clone();
    let text = ctx.copy_text.clone().unwrap_or(CopyText::Text(ctx.content.clone()));
    let on_copy = ctx.on_copy.clone();
    let copy_icon = part.copy_icon.clone();
    let copy_button = icon_button(
        child_id(&key, "copy"),
        true,
        false,
        focus_of(part.copy_focus.clone()),
        part.focus_outline,
        ctx,
        window,
        cx,
        move |size, press, color| match &copy_icon {
            Some(icon) => icon(copied, px(size), press, if copied { emerald } else { color }),
            None if copied => ico(CHECK, size, 2.2, emerald).pressed(press).into_any_element(),
            None => ico(COPY, size, 1.7, color).pressed(press).into_any_element(),
        },
    )
    .on_click(move |_, window, cx| {
        let text = match &text {
            CopyText::Text(text) => text.to_string(),
            CopyText::With(make) => make(cx),
        };
        copy(&state, text, cx);
        if let Some(on_copy) = &on_copy {
            on_copy(window, cx);
        }
    });
    let copy_button = selected(copy_button, &ctx.selectors.copy);
    let copy_button = match &part.copy_scroll {
        Some(handle) => copy_button.track_scroll(handle),
        None => copy_button,
    };
    let copy_button = match part.copy_tooltip.clone() {
        Some(tooltip) => copy_button.tooltip(move |window, cx| tooltip(window, cx)),
        None => copy_button,
    };
    let regenerate = ctx.on_regenerate.clone().map(|regenerate| {
        let spin = child_id(&key, "spin");
        let regenerate_icon = part.regenerate_icon.clone();
        let button = icon_button(
            child_id(&key, "regenerate"),
            !busy,
            false,
            focus_of(part.regenerate_focus.clone()),
            part.focus_outline,
            ctx,
            window,
            cx,
            move |size, press, color| {
                if let Some(icon) = &regenerate_icon {
                    icon(busy, px(size), press, color)
                } else if busy {
                    // `animate-spin`: a turn a second.
                    div()
                        .with_animation(spin, Animation::new(Duration::from_secs(1)).repeat(), move |icon, t| {
                            icon.child(ico(RETRY, size, 1.7, color).rotate(t * TAU))
                        })
                        .into_any_element()
                } else {
                    ico(RETRY, size, 1.7, color).pressed(press).into_any_element()
                }
            },
        );
        let button = selected(button, &ctx.selectors.regenerate);
        let button = match &part.regenerate_scroll {
            Some(handle) => button.track_scroll(handle),
            None => button,
        };
        let button = match part.regenerate_tooltip.clone() {
            Some(tooltip) => button.tooltip(move |window, cx| tooltip(window, cx)),
            None => button,
        };
        if busy {
            button
        } else {
            button.on_click(move |_, window, cx| regenerate(window, cx))
        }
    });
    let feedback = *ctx.feedback.read(cx);
    let rate = |choice: Feedback, window: &mut Window, cx: &mut App| {
        let state = ctx.feedback.clone();
        let on_feedback = ctx.on_feedback.clone();
        let name = if choice == Feedback::Like { "like" } else { "dislike" };
        icon_button(
            child_id(&key, name),
            true,
            feedback == Some(choice),
            focus_of(None),
            part.focus_outline,
            ctx,
            window,
            cx,
            move |size, press, color| {
                ico(THUMB, size, 1.7, color)
                    .pressed(press)
                    .flip(choice == Feedback::Dislike)
                    .into_any_element()
            },
        )
        .on_click(move |_, window, cx| {
            state.update(cx, |feedback, cx| {
                *feedback = if *feedback == Some(choice) { None } else { Some(choice) };
                cx.notify();
            });
            if let Some(on_feedback) = &on_feedback {
                on_feedback(&choice, window, cx);
            }
        })
    };
    let rating = part.feedback.then(|| {
        let like = rate(Feedback::Like, window, cx);
        let dislike = rate(Feedback::Dislike, window, cx);
        (like, dislike)
    });
    div()
        .ml(px(-8.))
        .flex()
        .items_center()
        .gap(px(2.))
        .pt_3()
        .child(copy_button)
        .children(regenerate)
        .children(rating.map(|(like, dislike)| {
            div()
                .flex()
                .items_center()
                .gap(px(2.))
                .child(div().mx_1().h_4().w(px(1.)).bg(ctx.colors.divider))
                .child(like)
                .child(dislike)
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Platform as _;

    #[test]
    fn safe_href_lets_only_safe_links_through() {
        assert_eq!(
            safe_href("https://easyui.site/docs").as_deref(),
            Some("https://easyui.site/docs")
        );
        assert_eq!(
            safe_href("https://easyui.site").as_deref(),
            Some("https://easyui.site/")
        );
        assert_eq!(
            safe_href("  HTTPS://EasyUI.site:443/a\\b ").as_deref(),
            Some("https://easyui.site/a/b")
        );
        assert_eq!(
            safe_href("mailto:hi@easyui.site").as_deref(),
            Some("mailto:hi@easyui.site")
        );
        assert_eq!(safe_href("/docs").as_deref(), Some("/docs"));
        assert_eq!(safe_href("#section").as_deref(), Some("#section"));
        assert_eq!(safe_href("//evil.com/x").as_deref(), Some("https://evil.com/x"));
        assert_eq!(safe_href("javascript:alert(1)"), None);
        assert_eq!(safe_href("JavaScript:alert(1)"), None);
        assert_eq!(safe_href("java\tscript:alert(1)"), None);
        assert_eq!(safe_href("data:text/html,x"), None);
        assert_eq!(safe_href("https://good.com@evil.com"), None);
        assert_eq!(safe_href("https://"), None);
        assert_eq!(safe_href(""), None);
        assert_eq!(host_of("https://www.w3.org/WAI/"), "w3.org");
        assert_eq!(host_of("mailto:a@b.c"), "email");
        assert_eq!(host_of("/docs"), "");
        assert!(is_external("mailto:a@b.c"));
        assert!(!is_external("/docs"));
    }

    #[test]
    fn markdown_parses_as_easyui_does() {
        let blocks = parse_markdown(
            "## Title\n\nOne\ntwo\n- a\n- b\n\n```ts\nlet x;\n```\n| A | B |\n| --- | :--: |\n| 1 | 2 |\n> q\n> r\n---\n1. x",
        );
        assert_eq!(
            blocks,
            vec![
                Block::Heading {
                    level: 2,
                    text: "Title".into()
                },
                Block::Paragraph("One two".into()),
                Block::List {
                    ordered: false,
                    items: vec!["a".into(), "b".into()]
                },
                Block::Code {
                    lang: "ts".into(),
                    code: "let x;".into()
                },
                Block::Table {
                    headers: vec!["A".into(), "B".into()],
                    rows: vec![vec!["1".into(), "2".into()]]
                },
                Block::Quote("q r".into()),
                Block::Rule,
                Block::List {
                    ordered: true,
                    items: vec!["x".into()]
                },
            ]
        );
        // An unclosed fence runs to the end, as while streaming.
        assert_eq!(
            parse_markdown("```\nlet"),
            vec![Block::Code {
                lang: "text".into(),
                code: "let".into()
            }]
        );
        assert!(!rule("--"));
        assert!(rule(" * * *"));
        assert!(table_divider("|---|---|"));
        assert!(!table_divider("|-|"));
    }

    #[test]
    fn inline_markdown_parses_as_easyui_does() {
        assert_eq!(
            parse_inline("a `b` **c [d](e) f** *g* [h](i \"t\") j"),
            vec![
                Inline::Text("a ".into()),
                Inline::Code("b".into()),
                Inline::Text(" ".into()),
                Inline::Strong(vec![
                    Inline::Text("c ".into()),
                    Inline::Link {
                        href: "e".into(),
                        children: vec![Inline::Text("d".into())]
                    },
                    Inline::Text(" f".into()),
                ]),
                Inline::Text(" ".into()),
                Inline::Em(vec![Inline::Text("g".into())]),
                Inline::Text(" ".into()),
                Inline::Link {
                    href: "i".into(),
                    children: vec![Inline::Text("h".into())]
                },
                Inline::Text(" j".into()),
            ]
        );
        // `* x*` is not italic, and an unclosed mark stays text.
        assert_eq!(parse_inline("* x* **y"), vec![Inline::Text("* x* **y".into())]);
    }

    #[test]
    fn shimmer_band_crosses_the_word() {
        // At the start the band is off the word; a quarter in, it is over its middle.
        assert!((shimmer_gray(0.5, 0.) - 115. / 255.).abs() < 1e-4);
        let t = (0.5 + 0.55) / 3.6;
        assert!((shimmer_gray(0.5, t) - 212. / 255.).abs() < 1e-3);
    }

    // The colors start as the neutral palette's, and a changed one reaches the parts that read the palette.
    #[test]
    fn colors_start_as_the_palette_and_an_edit_reaches_it() {
        for theme in [Theme::dark(), Theme::light()] {
            let ink = Ink::of(theme.is_dark());
            let mut colors = AIResponseColors::of(&theme);
            assert_eq!(
                (colors.text, colors.muted, colors.hair),
                (ink.text(), ink.muted(), ink.hair())
            );
            assert_eq!(colors.ring.a, 0.);
            assert_eq!(colors.shadow.len(), 2);
            colors.strong = gpui::red();
            colors.wash = gpui::blue();
            let ink = colors.ink(theme.is_dark());
            assert_eq!((ink.strong(), ink.wash()), (gpui::red(), gpui::blue()));
            assert_eq!(ink.text(), colors.text);
        }
        let metrics = AIResponseMetrics::of();
        assert_eq!(
            (metrics.radius, metrics.padding, metrics.line_height),
            (20., 24., Some(1.5))
        );
    }

    /// A window with the response `make` makes, drawn at the top left.
    fn response_window(
        cx: &mut gpui::TestAppContext,
        make: impl Fn() -> AIResponse + 'static,
    ) -> gpui::VisualTestContext {
        let (_, cx) = cx.add_window_view(move |_, _| crate::focus::Holder {
            draw: Rc::new(move || make().into_any_element()),
            keys: Default::default(),
        });
        cx.run_until_parked_with_frame();
        cx
    }

    /// The center of the copy button of a response of the actions only: 24px of padding, the 8px the row moves left,
    /// 12px above the buttons, and half of a 32px button.
    fn copy_button() -> gpui::Point<gpui::Pixels> {
        gpui::point(px(24. - 8. + 16.), px(24. + 12. + 16.))
    }

    // What the button copies is made when it is pressed, and the response says when it has copied.
    #[gpui::test]
    fn the_copy_button_copies_the_text_it_is_given_when_pressed(cx: &mut gpui::TestAppContext) {
        let made = Rc::new(std::cell::Cell::new(0));
        let copied = Rc::new(std::cell::Cell::new(0));
        let mut cx = response_window(cx, {
            let (made, copied) = (made.clone(), copied.clone());
            move || {
                let (made, copied) = (made.clone(), copied.clone());
                AIResponse::new("r")
                    .content("the content")
                    .copy_text_with(move |_| {
                        made.set(made.get() + 1);
                        "made when pressed".to_string()
                    })
                    .on_copy(move |_, _| copied.set(copied.get() + 1))
                    .child(AIResponseActions::new())
            }
        });
        let cx = &mut cx;
        assert_eq!(made.get(), 0);
        cx.simulate_click(copy_button(), gpui::Modifiers::default());
        assert_eq!((made.get(), copied.get()), (1, 1));
        let text = cx
            .platform()
            .read_clipboard(gpui::ClipboardKind::Standard)
            .and_then(|item| item.text());
        assert_eq!(text.as_deref(), Some("made when pressed"));
    }

    // Without a copy text the button copies the content; a given text takes its place.
    #[gpui::test]
    fn the_copy_button_copies_the_content_without_a_text_of_its_own(cx: &mut gpui::TestAppContext) {
        for text in [None, Some("given")] {
            let mut cx = response_window(cx, move || {
                let response = AIResponse::new("r").content("the content");
                match text {
                    Some(text) => response.copy_text(text),
                    None => response,
                }
                .child(AIResponseActions::new())
            });
            let cx = &mut cx;
            cx.simulate_click(copy_button(), gpui::Modifiers::default());
            let copied = cx
                .platform()
                .read_clipboard(gpui::ClipboardKind::Standard)
                .and_then(|item| item.text());
            assert_eq!(copied.as_deref(), Some(text.unwrap_or("the content")));
        }
    }

    // Which handle a press focuses does not show in a picture.
    #[gpui::test]
    fn the_copy_button_takes_the_focus_handle_it_is_given_unless_it_may_not_be_focused(cx: &mut gpui::TestAppContext) {
        for focusable in [true, false] {
            let handle = cx.update(|cx| cx.focus_handle());
            let mut window = response_window(cx, {
                let handle = handle.clone();
                move || {
                    AIResponse::new("r")
                        .content("x")
                        .child(AIResponseActions::new().focusable(focusable).copy_focus_handle(&handle))
                }
            });
            window.simulate_click(copy_button(), gpui::Modifiers::default());
            assert_eq!(window.update(|window, _| handle.is_focused(window)), focusable);
            // The press focused something only when it could.
            assert_eq!(window.update(|window, cx| window.focused(cx).is_some()), focusable);
        }
    }

    // A window test finds the parts by the names it gave, and a part without a name has none.
    #[gpui::test]
    fn the_parts_are_found_by_the_names_given_to_them(cx: &mut gpui::TestAppContext) {
        let mut cx = response_window(cx, || {
            AIResponse::new("r")
                .model_name("Model")
                .on_regenerate(|_, _| {})
                .selectors(|s| {
                    s.root = Some("card".into());
                    s.title = Some("speaker".into());
                    s.model = Some("model".into());
                    s.timestamp = Some("time".into());
                    s.copy = Some("copy".into());
                    s.regenerate = Some("regenerate".into());
                })
                .child(AIResponseHeader::new().title("Claude").timestamp("15:07"))
                .child(AIResponseActions::new())
        });
        let cx = &mut cx;
        let card = cx.debug_bounds("card").expect("the response is drawn");
        for name in ["speaker", "model", "time", "copy", "regenerate"] {
            let part = cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is drawn"));
            assert!(card.contains(&part.origin), "{name} is in the response");
        }
        // The copy button is the first of the buttons, and the regenerate button the next.
        assert!(cx.debug_bounds("copy").unwrap().origin.x < cx.debug_bounds("regenerate").unwrap().origin.x);
    }

    // A scroll handle given to a button follows it: its bounds are where the button is drawn.
    #[gpui::test]
    fn a_scroll_handle_given_to_a_button_follows_where_it_is_drawn(cx: &mut gpui::TestAppContext) {
        let copy = ScrollHandle::new();
        let regenerate = ScrollHandle::new();
        let mut cx = response_window(cx, {
            let (copy, regenerate) = (copy.clone(), regenerate.clone());
            move || {
                AIResponse::new("r")
                    .on_regenerate(|_, _| {})
                    .selectors(|s| {
                        s.copy = Some("copy".into());
                        s.regenerate = Some("regenerate".into());
                    })
                    .child(
                        AIResponseActions::new()
                            .copy_scroll_handle(&copy)
                            .regenerate_scroll_handle(&regenerate),
                    )
            }
        });
        let cx = &mut cx;
        assert_eq!(Some(copy.bounds()), cx.debug_bounds("copy"));
        assert_eq!(Some(regenerate.bounds()), cx.debug_bounds("regenerate"));
        assert_ne!(copy.bounds(), regenerate.bounds());
    }

    // The icon a caller gives is drawn at its size, and told by how much a pressed button shrinks it: it shrinks the icon
    // drawn at its size (an SVG scaled), and an icon drawn again at a smaller size would have another weight of line.
    #[gpui::test]
    fn the_icons_a_caller_gives_get_their_size_and_the_scale_of_the_press(cx: &mut gpui::TestAppContext) {
        let seen = Rc::new(std::cell::RefCell::new(Vec::<(bool, f32, f32)>::new()));
        let mut cx = response_window(cx, {
            let seen = seen.clone();
            move || {
                let (copy, regenerate) = (seen.clone(), seen.clone());
                AIResponse::new("r").on_regenerate(|_, _| {}).child(
                    AIResponseActions::new()
                        .copy_icon(move |copied, size, press, _| {
                            copy.borrow_mut().push((copied, f32::from(size), press));
                            div().into_any_element()
                        })
                        .regenerate_icon(move |busy, size, press, _| {
                            regenerate.borrow_mut().push((!busy, f32::from(size), press));
                            div().into_any_element()
                        }),
                )
            }
        });
        let cx = &mut cx;
        // Both at the metrics' icon size and unscaled while no button is pressed.
        let at_rest = seen.borrow().clone();
        assert!(!at_rest.is_empty());
        assert!(
            at_rest.iter().all(|&(_, size, press)| size == 15. && press == 1.),
            "{at_rest:?}"
        );
        seen.borrow_mut().clear();
        cx.simulate_mouse_move(copy_button(), None, gpui::Modifiers::default());
        cx.simulate_mouse_down(copy_button(), gpui::MouseButton::Left, gpui::Modifiers::default());
        for _ in 0..20 {
            cx.background_executor()
                .advance_clock(std::time::Duration::from_millis(20));
            cx.run_until_parked_with_frame();
            cx.update(|window, _| window.refresh());
            cx.run_until_parked_with_frame();
        }
        // The copy button's icon is told a scale below 1 while the size stays the icon's own; the other button, not
        // pressed, is told 1.
        let pressed = seen.borrow().clone();
        let copy = pressed.iter().filter(|&&(copied, ..)| !copied);
        let mut regenerate = pressed.iter().filter(|&&(not_busy, ..)| not_busy);
        let last = copy.clone().next_back().expect("it is drawn again");
        assert!(
            last.2 < 1. && copy.clone().all(|&(_, size, _)| size == 15.),
            "{pressed:?}"
        );
        assert!(regenerate.clone().next().is_some() && regenerate.all(|&(_, size, press)| size == 15. && press == 1.));
    }
}
