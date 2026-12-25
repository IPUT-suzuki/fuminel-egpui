//! EasyUI's Money Card (<https://easyui.site/components/money-card>): a wallet card with an animated balance,
//! contacts to send money to, the last transaction, and sheets to send and receive money (with a keypad), list the
//! activity and change settings.
//!
//! The parent owns the balance and the transactions, as in EasyUI: [`MoneyCard::on_send`] and
//! [`MoneyCard::on_request`] run when a transfer is submitted, and their task's success shows the success screen,
//! its error the error under the keypad. Update the card's balance and transactions in them.
//!
//! ```no_run
//! use egpui::MoneyCard;
//! use gpui::{Context, Entity, Task, Window, prelude::*};
//!
//! struct Page {
//!     card: Entity<MoneyCard>,
//! }
//!
//! impl Page {
//!     fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
//!         let card = cx.new(|cx| {
//!             MoneyCard::new(window, cx)
//!                 .balance(1200.)
//!                 .on_send(|request, _, _| {
//!                     println!("{} to {}", request.amount, request.contact.name);
//!                     Task::ready(Ok(()))
//!                 })
//!         });
//!         Self { card }
//!     }
//! }
//! # impl Render for Page {
//! #     fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { self.card.clone() }
//! # }
//! ```
//!
//! # EasyUI との違い
//!
//! - `avatar` and `icon` (`ReactNode`) are an [`Avatar`]: text (an emoji, or an image's address), a Lucide icon,
//!   Dribbble's ball (`BallIcon`), or an element built by a function. A transaction's `date` is a [`SystemTime`].
//! - `onSend` and `onRequest` return a [`Task`]; its error is the message shown (`e.message`; an empty one shows
//!   `"Something went wrong. Please try again."`).
//! - `Intl` is not there: numbers, currency symbols and dates are written as `Intl` writes them for the locales of
//!   the table in `format.rs` (English, Japanese, Chinese, Korean, German, French, Spanish and the languages that
//!   group digits as they do), and as American English writes them otherwise. Dates are in the system's time zone,
//!   read with the C library's `localtime_r` on 64-bit Unix (in UTC elsewhere).
//! - The card's sizes in `cqw` (hundredths of its width) follow its width as last drawn: 480px wide, as on
//!   easyui.site, it has their values there.
//! - What scales (`scale` of the sheet as it opens, of the buttons as they are pressed, of a contact pressed, of the
//!   info popover, of the success check's circle) scales its ground, its icon and its text about its center, or, for
//!   the sheet and the popover, is left out: GPUI cannot scale an element. They fade and move as in EasyUI.
//! - The radial gradient of the balance panel is painted in rings; the blurs (`backdrop-blur-[2px]` of the sheet's
//!   backdrop, `blur(3px)` of the last transaction as it changes, `blur-[9px]` of the Send button's shine) are left out
//!   or drawn as a blurred shadow; the shadows `inset` are drawn as borders.
//! - GPUI has no letter spacing. The `tracking-*` of the texts is drawn by `text::TrackedText`, which paints each
//!   glyph after the spacing of the characters before it; the page's `letter-spacing: -0.011em` is left out, so the
//!   info popover's text wraps a word earlier. The amounts use tabular figures (`tnum`).
//! - The sheet's buttons take no focus from Tab, and show no ring; Tab stays on the sheet and its note field, Escape
//!   closes it, and the keys type the amount as in EasyUI. Enter and Space press no button.
//! - The bottom sheet of a narrow window (under 640px) is dragged down by its top with the mouse; GPUI has no touch.
//!   The page under the sheet is not locked: GPUI has no page scroll.
//! - `className` and `style` are left out. `useReducedMotion` is not read: everything moves.

mod art;
mod format;
mod sheet;
mod transfer;

use std::rc::Rc;
use std::sync::Arc;
use web_time::{Duration, SystemTime};

use gpui::{
    AlignSelf, AnyElement, App, BoxShadow, Context, ElementId, FocusHandle, FontWeight, Hsla, IntoElement,
    ParentElement, Render, SharedString, Styled, Subscription, Task, Window, canvas, deferred, div, linear_color_stop,
    linear_gradient, point, prelude::*, px, rgb,
};

use crate::focus::{self, keyed_focus};
use crate::icon::IconName;
use crate::layout::Measured;
use crate::motion::{self, Easing, Spring, Tween};
use crate::overlay::child_id;
use crate::pointer::Pointer;
use crate::pressable::{self};
use crate::tailwind::{BLUE_500, EMERALD_600, NEUTRAL_400, NEUTRAL_800, NEUTRAL_900, WHITE};
use crate::tailwind::{TailwindShadow, TailwindText};
use crate::text::TrackedText;
use crate::theme::{ActiveTheme, gaussian_shadow, shadow};
use crate::truncate::TruncatedText;
use crate::vector::{self, Affine, Radial};

use art::{DOWN, SWAP, UP, face, hex_icon, ico_scaled, tx_icon};
use format::Money;
use transfer::Transfer;

/// `EASE_OUT`: `[0.23, 1, 0.32, 1]`.
const EASE_OUT: Easing = Easing::CubicBezier(0.23, 1., 0.32, 1.);
/// `MAX_VISIBLE_CONTACTS`
const MAX_VISIBLE_CONTACTS: usize = 5;

fn hex(color: u32) -> Hsla {
    rgb(color).into()
}

/// Builds an [`Avatar::Custom`].
pub type BuildAvatar = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement + 'static>;

/// An avatar, or a transaction's icon (`ReactNode`).
#[derive(Clone)]
#[non_exhaustive]
pub enum Avatar {
    /// An emoji or other text, or an image at an address (`https:`, `/`, `data:`, `blob:`).
    Text(SharedString),
    /// A Lucide icon `size` of the avatar (0 to 1) wide.
    Icon {
        /// The icon.
        name: IconName,
        /// Its color.
        color: Hsla,
        /// Its width, as a fraction of the avatar's.
        size: f32,
        /// Its `strokeWidth`.
        stroke_width: f32,
    },
    /// Dribbble's ball (`BallIcon`).
    Ball,
    /// An element of your own.
    Custom(BuildAvatar),
}

impl Avatar {
    /// An emoji or other text, or an image at an address.
    pub fn text(text: impl Into<SharedString>) -> Self {
        Self::Text(text.into())
    }

    /// A Lucide icon `size` of the avatar wide.
    pub fn icon(name: IconName, color: impl Into<Hsla>, size: f32, stroke_width: f32) -> Self {
        Self::Icon {
            name,
            color: color.into(),
            size,
            stroke_width,
        }
    }

    /// An element built by `build`.
    pub fn custom(build: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        Self::Custom(Rc::new(build))
    }
}

impl std::fmt::Debug for Avatar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text(text) => f.debug_tuple("Text").field(text).finish(),
            Self::Icon { name, .. } => f.debug_struct("Icon").field("name", name).finish_non_exhaustive(),
            Self::Ball => f.write_str("Ball"),
            Self::Custom(_) => f.write_str("Custom"),
        }
    }
}

/// The card's owner.
#[derive(Clone, Debug)]
pub struct MoneyCardUser {
    /// The name.
    pub name: SharedString,
    /// The avatar.
    pub avatar: Avatar,
}

/// Someone to send money to and ask money from.
#[derive(Clone, Debug)]
pub struct Contact {
    /// What tells them apart.
    pub id: SharedString,
    /// The name.
    pub name: SharedString,
    /// The avatar.
    pub avatar: Avatar,
    /// The avatar's ground.
    pub tint: Hsla,
}

impl Contact {
    /// A contact.
    pub fn new(
        id: impl Into<SharedString>,
        name: impl Into<SharedString>,
        avatar: Avatar,
        tint: impl Into<Hsla>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            avatar,
            tint: tint.into(),
        }
    }
}

/// A payment in or out.
#[derive(Clone, Debug)]
pub struct Transaction {
    /// What tells it apart.
    pub id: SharedString,
    /// The title.
    pub title: SharedString,
    /// When.
    pub date: SystemTime,
    /// The amount in major units: negative is money out, positive money in.
    pub amount: f64,
    /// The icon; without one, an arrow.
    pub icon: Option<Avatar>,
}

impl Transaction {
    /// A transaction without an icon.
    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>, date: SystemTime, amount: f64) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            date,
            amount,
            icon: None,
        }
    }

    /// The icon.
    pub fn icon(mut self, icon: Avatar) -> Self {
        self.icon = Some(icon);
        self
    }
}

/// What a submitted transfer asks for.
#[derive(Clone, Debug)]
pub struct TransferRequest {
    /// Who gets the money, or is asked for it.
    pub contact: Contact,
    /// How much, in major units.
    pub amount: f64,
    /// The note, trimmed.
    pub note: String,
}

/// `DEFAULT_USER`: Ana.
pub fn default_user() -> MoneyCardUser {
    MoneyCardUser {
        name: "Ana".into(),
        avatar: Avatar::icon(IconName::CircleUserRound, hex(NEUTRAL_800), 0.65, 2.),
    }
}

/// `DEFAULT_CONTACTS`: Zane, Maya, Remy, Arjun and Nova.
pub fn default_contacts() -> Vec<Contact> {
    vec![
        Contact::new("zane", "Zane", Avatar::text("🦖"), rgb(0xa6e3b0)),
        Contact::new("maya", "Maya", Avatar::text("🐱"), rgb(0xd3c8f7)),
        Contact::new("remy", "Remy", Avatar::text("🦊"), rgb(0xf7b5bc)),
        Contact::new("arjun", "Arjun", Avatar::text("🐼"), rgb(0xecc9a6)),
        Contact::new(
            "nova",
            "Nova",
            Avatar::icon(IconName::CircleUserRound, rgb(0x0d4b73), 0.54, 2.2),
            rgb(0xaedcf9),
        ),
    ]
}

/// `DEFAULT_TRANSACTIONS`: now, four hours ago and a day ago.
pub fn default_transactions() -> Vec<Transaction> {
    let now = SystemTime::now();
    vec![
        Transaction::new("t0", "Dribbble Pro", now, -60.).icon(Avatar::Ball),
        Transaction::new("t1", "Elena Rostova", now - Duration::from_secs(3600 * 4), 350.),
        Transaction::new("t2", "Coffee Roasters", now - Duration::from_secs(86_400), -14.5),
    ]
}

type TransferHandler = Rc<dyn Fn(&TransferRequest, &mut Window, &mut App) -> Task<Result<(), SharedString>> + 'static>;
type Handler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// Which sheet shows.
#[derive(Clone, Debug, PartialEq)]
enum SheetConfig {
    Send(Option<SharedString>),
    Request,
    Activity,
    Settings,
}

impl SheetConfig {
    fn title(&self) -> &'static str {
        match self {
            Self::Send(_) => "Send money",
            Self::Request => "Receive money",
            Self::Activity => "Activity",
            Self::Settings => "Settings",
        }
    }
}

/// The last transaction as it goes, after another took its place.
struct Leaving {
    transaction: Transaction,
    generation: u64,
}

/// A wallet card. See the [module](self).
pub struct MoneyCard {
    user: MoneyCardUser,
    balance: f64,
    contacts: Vec<Contact>,
    transactions: Vec<Transaction>,
    on_send: Option<TransferHandler>,
    on_request: Option<TransferHandler>,
    on_view_all: Option<Handler>,
    currency: SharedString,
    locale: SharedString,
    payment_link: Option<SharedString>,
    money: Money,
    sheet: Option<SheetConfig>,
    open: bool,
    /// Whether a key opened the sheet: its focus then shows the page's outline, as a browser's does.
    opened_from_key: bool,
    hidden: bool,
    info: bool,
    transfer: Option<Transfer>,
    /// Which copy buttons show "Link copied".
    copied: Vec<&'static str>,
    /// The last transaction drawn, and those going (`AnimatePresence mode="popLayout"`).
    last: Option<Transaction>,
    last_drawn: bool,
    leaving: Vec<Leaving>,
    generation: u64,
    /// The balance as drawn, and the motion to the balance (`AnimatedAmount`).
    amount: AmountMotion,
    _escape: Subscription,
}

#[derive(Clone, Copy, Debug, Default)]
struct AmountMotion {
    from: f64,
    to: f64,
    generation: u64,
    started: bool,
}

impl MoneyCard {
    /// A card with EasyUI's defaults: Ana's, with $52,002.50, five contacts and three transactions.
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        // The info popover closes on Escape wherever the focus is, as on `document`'s keydown.
        let escape = cx.observe_keystrokes(|this: &mut Self, event, _, cx| {
            if this.info && event.keystroke.key == "escape" {
                this.info = false;
                cx.notify();
            }
        });
        Self {
            user: default_user(),
            balance: 52002.5,
            contacts: default_contacts(),
            transactions: default_transactions(),
            on_send: None,
            on_request: None,
            on_view_all: None,
            currency: "USD".into(),
            locale: "en-US".into(),
            payment_link: Some("pay.example/ana".into()),
            money: Money::new("en-US", "USD"),
            sheet: None,
            open: false,
            opened_from_key: false,
            hidden: false,
            info: false,
            transfer: None,
            copied: Vec::new(),
            last: None,
            last_drawn: false,
            leaving: Vec::new(),
            generation: 0,
            amount: AmountMotion::default(),
            _escape: escape,
        }
    }

    /// The owner ([`default_user`]).
    pub fn user(mut self, user: MoneyCardUser) -> Self {
        self.user = user;
        self
    }

    /// The balance in major units (`52002.5`).
    pub fn balance(mut self, balance: f64) -> Self {
        self.balance = balance;
        self
    }

    /// Changes the balance: the card counts to it.
    pub fn set_balance(&mut self, balance: f64, cx: &mut Context<Self>) {
        self.balance = balance;
        cx.notify();
    }

    /// The contacts ([`default_contacts`]); the card shows the first five.
    pub fn contacts(mut self, contacts: impl IntoIterator<Item = Contact>) -> Self {
        self.contacts = contacts.into_iter().collect();
        self
    }

    /// The transactions, newest first ([`default_transactions`]).
    pub fn transactions(mut self, transactions: impl IntoIterator<Item = Transaction>) -> Self {
        self.transactions = transactions.into_iter().collect();
        self
    }

    /// Changes the transactions: a new first one takes the last one's place.
    pub fn set_transactions(&mut self, transactions: impl IntoIterator<Item = Transaction>, cx: &mut Context<Self>) {
        self.transactions = transactions.into_iter().collect();
        cx.notify();
    }

    /// Runs `handler` when a payment is submitted (in its place, the card waits 600ms).
    pub fn on_send(
        mut self,
        handler: impl Fn(&TransferRequest, &mut Window, &mut App) -> Task<Result<(), SharedString>> + 'static,
    ) -> Self {
        self.on_send = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` when a request for money is submitted (in its place, the card waits 600ms).
    pub fn on_request(
        mut self,
        handler: impl Fn(&TransferRequest, &mut Window, &mut App) -> Task<Result<(), SharedString>> + 'static,
    ) -> Self {
        self.on_request = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` for "View all", in place of opening the activity sheet.
    pub fn on_view_all(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_view_all = Some(Rc::new(handler));
        self
    }

    /// The currency's ISO code (`"USD"`).
    pub fn currency(mut self, currency: impl Into<SharedString>) -> Self {
        self.currency = currency.into();
        self.money = Money::new(&self.locale, &self.currency);
        self
    }

    /// The locale of the numbers and dates (`"en-US"`).
    pub fn locale(mut self, locale: impl Into<SharedString>) -> Self {
        self.locale = locale.into();
        self.money = Money::new(&self.locale, &self.currency);
        self
    }

    /// The payment link, shown in the settings and on the receive sheet with a copy button (`"pay.example/ana"`);
    /// `None` shows none.
    pub fn payment_link(mut self, link: Option<impl Into<SharedString>>) -> Self {
        self.payment_link = link.map(Into::into);
        self
    }

    /// `show`: opens a sheet, and closes the info popover.
    fn show(&mut self, config: SheetConfig, window: &mut Window, cx: &mut Context<Self>) {
        let transfer = matches!(config, SheetConfig::Send(_) | SheetConfig::Request);
        // A transfer sheet still going keeps its state, as React keeps the same `TransferSheet`.
        if transfer && self.transfer.is_none() {
            let contact = match &config {
                SheetConfig::Send(contact) => contact.clone(),
                _ => None,
            };
            self.transfer = Some(Transfer::new(contact, window, cx));
        } else if !transfer {
            self.transfer = None;
        }
        self.opened_from_key = !self.open
            && window
                .focused(cx)
                .is_some_and(|focused| focus::is_focus_visible(&focused, window, cx));
        self.sheet = Some(config);
        self.open = true;
        self.info = false;
        cx.notify();
    }

    /// `close`: closes the sheet, unless a transfer is pending.
    fn close(&mut self, cx: &mut Context<Self>) {
        if self.transfer.as_ref().is_some_and(|transfer| transfer.pending) {
            return;
        }
        self.open = false;
        cx.notify();
    }

    /// `CopyLink`'s copy: "Link copied" for 1.6 seconds.
    fn copy_link(&mut self, which: &'static str, cx: &mut Context<Self>) {
        let Some(link) = self.payment_link.clone() else {
            return;
        };
        cx.write_clipboard(
            gpui::ClipboardKind::Standard,
            gpui::ClipboardItem::new_string(link.to_string()),
        );
        if !self.copied.contains(&which) {
            self.copied.push(which);
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1600)).await;
            this.update(cx, |this, cx| {
                this.copied.retain(|copied| *copied != which);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// The card's sizes: `clamp(min, v cqw, max)` for its width as last drawn.
#[derive(Clone, Copy)]
struct Cq(f32);

impl Cq {
    fn of(&self, v: f32) -> f32 {
        self.0 * v
    }

    fn clamp(&self, min: f32, v: f32, max: f32) -> f32 {
        self.of(v).clamp(min, max)
    }
}

/// The scale of an element pressed (`active:scale-[…]`), along `transition`.
fn pressed_scale(
    window: &mut Window,
    cx: &mut App,
    id: &ElementId,
    scale: f32,
    transition: impl Into<motion::Transition>,
) -> (Pointer, f32, bool) {
    let pointer = Pointer::of(window, cx, id);
    let (pressed, hovered) = (pointer.pressed, pointer.hovered);
    let value = motion::animate(
        window,
        cx,
        child_id(id, "press"),
        if pressed { scale } else { 1. },
        transition,
    );
    (pointer, value, hovered)
}

/// `circleBtn` with `lightSurface`, `height` square, its ground at `scale`.
fn circle_button(id: ElementId, pointer: &Pointer, height: f32, scale: f32) -> gpui::Stateful<gpui::Div> {
    pointer
        .track(div().id(id))
        .relative()
        .flex_none()
        .size(px(height))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .child(light_surface(pressable::scaled(scale).rounded_full()))
}

/// `ring-blue-500/60`: the ring of most of the card's buttons while a key focused them.
fn blue_ring() -> Hsla {
    hex(BLUE_500).opacity(0.6)
}

/// What a button with corners of `radius` shows when a key moved the focus to it: its `focus-visible:ring-2` of
/// `ring` (none when the button's inline `boxShadow` takes its place), with `ring-offset-2` of white when `offset`,
/// and the page's `:focus-visible` outline (2px of `indicator_active`, 2px out), which `outline-none` leaves.
pub(super) fn focus_marks(radius: f32, ring: Option<Hsla>, offset: bool, cx: &App) -> Vec<gpui::Div> {
    let radius = px(radius);
    let mut marks = Vec::new();
    if let Some(ring) = ring {
        let gap = if offset { 2. } else { 0. };
        if offset {
            marks.push(focus::outline(radius, 2., 0., gpui::white()));
        }
        marks.push(focus::outline(radius, 2., gap, ring));
    }
    marks.push(focus::focus_visible(radius, cx.theme().indicator_active));
    marks
}

/// The focus of the `<button>` `id`: a tab stop, and whether a key moved the focus to it.
pub(super) fn button_focus(window: &mut Window, cx: &mut App, id: &ElementId) -> (FocusHandle, bool) {
    let focus = keyed_focus(window, cx, child_id(id, "focus"), true);
    let shown = focus::is_focus_visible(&focus, window, cx);
    (focus, shown)
}

/// A radius for `rounded-full`.
const FULL: f32 = 9999.;

/// `lightSurface`: the white buttons' ground and shadows (its `inset` highlight left out).
fn light_surface(element: gpui::Div) -> gpui::Div {
    element
        .bg(linear_gradient(
            180.,
            linear_color_stop(hex(WHITE), 0.),
            linear_color_stop(hex(0xf1f1f3), 1.),
        ))
        .shadow(vec![
            shadow(0., 1., 1., 0., gpui::black().opacity(0.05)),
            shadow(0., 6., 14., -6., gpui::black().opacity(0.14)),
        ])
}

impl MoneyCard {
    fn key(&self, cx: &Context<Self>, name: &'static str) -> ElementId {
        ElementId::NamedChild(
            Arc::new(("money-card", cx.entity_id().as_u64() as usize).into()),
            name.into(),
        )
    }

    /// `AnimatedAmount`: the balance, counting to a new one in 0.9 seconds.
    fn animated_amount(&mut self, window: &mut Window, cx: &mut Context<Self>) -> String {
        if !self.amount.started {
            self.amount = AmountMotion {
                from: self.balance,
                to: self.balance,
                generation: 0,
                started: true,
            };
        }
        let key = ElementId::NamedChild(
            Arc::new(self.key(cx, "amount")),
            self.amount.generation.to_string().into(),
        );
        let t = motion::animate_from(window, cx, key, 0., 1., Tween::new(0.9, EASE_OUT));
        let shown = if t >= 1. {
            // Done: drawn again after the balance was hidden, it starts there.
            self.amount.from = self.amount.to;
            self.amount.to
        } else {
            self.amount.from + (self.amount.to - self.amount.from) * f64::from(t)
        };
        if self.balance != self.amount.to {
            self.amount = AmountMotion {
                from: shown,
                to: self.balance,
                generation: self.amount.generation + 1,
                started: true,
            };
            window.request_animation_frame();
        }
        self.money.num(shown)
    }

    fn balance_panel(&mut self, window: &mut Window, cx: &mut Context<Self>, cq: Cq) -> AnyElement {
        let av = cq.clamp(44., 12.6, 62.);
        let (top, bottom) = (cq.clamp(26., 11., 52.), cq.clamp(30., 13., 62.));
        let white = gpui::white();

        let avatar_size = cq.clamp(28., 7.4, 36.);
        let avatar = div()
            .relative()
            .flex_none()
            .size(px(avatar_size))
            .child(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .rounded_full()
                    .bg(white.opacity(0.7))
                    .text_size(px(cq.clamp(16., 4.2, 20.)))
                    .child(face(&self.user.avatar, avatar_size, window, cx)),
            )
            .child(crate::focus::outline(px(avatar_size / 2.), 2., 0., white.opacity(0.6)));

        let info_id = self.key(cx, "info");
        let (pointer, scale, hovered) = pressed_scale(window, cx, &info_id, 0.94, Tween::tailwind(0.15));
        let (focus, focus_shown) = button_focus(window, cx, &info_id);
        let info_button = pointer
            .track(div().id(info_id.clone()))
            .track_focus(&focus)
            .relative()
            .size_9()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.info = !this.info;
                cx.notify();
            }))
            .child(
                pressable::scaled(scale)
                    .rounded_full()
                    .bg(white.opacity(if hovered { 0.3 } else { 0.2 }))
                    // `ring-1 ring-white/30`, and `focus-visible:ring-2 focus-visible:ring-white` in its place.
                    .map(|ground| {
                        if focus_shown {
                            ground.child(focus::outline(px(18. * scale), 2., 0., white))
                        } else {
                            ground.child(focus::outline(px(18. * scale), 1., 0., white.opacity(0.3)))
                        }
                    }),
            )
            .child(
                div()
                    .relative()
                    .text_size(px(14. * scale))
                    .line_height(px(21. * scale))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(white)
                    .child("i"),
            )
            .when(focus_shown, |button| {
                button.children(focus_marks(FULL, None, false, cx))
            });
        let info_bounds = Measured::new(window, cx, child_id(&child_id(&info_id, "wrap"), "bounds"));
        let popover = self.info_popover(&info_bounds, window, cx);

        let balance = if self.hidden {
            format!("{} ••••••", self.money.symbol)
        } else {
            let amount = self.animated_amount(window, cx);
            format!("{} {amount}", self.money.symbol)
        };
        let font = cq.clamp(30., 10.6, 54.);

        let stops = [
            (0., hex(0xe6edff)),
            (0.24, hex(0xb4c8f7)),
            (0.52, hex(0x6f98ee)),
            (0.78, hex(0x4f80e8)),
            (1., hex(0x4a79e3)),
        ];
        let ground = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let (w, h) = vector::size_of(bounds);
                let shape = corner_rect(w, h, top, bottom);
                // `radial-gradient(120% 95% at 36% 0%, …)`
                let gradient = Radial {
                    center: (w * 0.36, 0.),
                    radius: (w * 1.2, h * 0.95),
                    stops: &stops,
                };
                let (x, y) = vector::origin_of(bounds);
                vector::fill_radial(window, &shape, gradient, &Affine::translate(x, y), 1.);
            },
        )
        // `inset_0`: an absolute child left without insets is placed inside the padding.
        .absolute()
        .inset_0();

        div()
            .relative()
            .px(px(cq.of(5.)))
            .pt(px(cq.of(4.6)))
            .pb(px(av / 2. + cq.of(4.4)))
            .rounded_tl(px(top))
            .rounded_tr(px(top))
            .rounded_bl(px(bottom))
            .rounded_br(px(bottom))
            .shadow(vec![shadow(0., 18., 30., -20., gpui::rgba(0x3b64d299).into())])
            .child(ground)
            // `inset 0 1px 0 rgba(255,255,255,0.55)`
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded_tl(px(top))
                    .rounded_tr(px(top))
                    .rounded_bl(px(bottom))
                    .rounded_br(px(bottom))
                    .border_t_1()
                    .border_color(white.opacity(0.55)),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .min_w_0()
                            .items_center()
                            .gap(px(cq.of(2.)))
                            .child(avatar)
                            .child({
                                let size = cq.clamp(13., 3.5, 16.);
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(size))
                                    .line_height(px(size * 1.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(white.opacity(0.85))
                                    .child(TruncatedText::new(self.user.name.clone()))
                            }),
                    )
                    .child(
                        div()
                            .relative()
                            .child(info_bounds.probe())
                            .child(info_button)
                            .children(popover),
                    ),
            )
            .child(div().relative().mt(px(cq.of(1.6))).flex().justify_center().child({
                let size = cq.clamp(10., 2.9, 13.);
                div()
                    .rounded_full()
                    .border_1()
                    .border_color(white.opacity(0.35))
                    .bg(white.opacity(0.15))
                    .px(px(cq.of(3.4)))
                    .py(px(cq.of(1.2)))
                    .text_size(px(size))
                    .line_height(px(size * 1.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(white.opacity(0.85))
                    .child(TrackedText::new("YOUR BALANCE", 0.05))
            }))
            .child(
                div()
                    .relative()
                    .mt(px(cq.of(4.4)))
                    .text_size(px(font))
                    .line_height(px(font))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(white)
                    // As wide as the panel: a row sized by its characters is centred at a width taffy measured first.
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .justify_center()
                            .child(TrackedText::new(balance, -0.035)),
                    )
                    .tw_tabular_nums(),
            )
            .into_any_element()
    }

    /// The popover of "i": it fades in 0.16 seconds, closes on a press outside it or Escape.
    fn info_popover(&mut self, button: &Measured, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let button = button.clone();
        let key = self.key(cx, "info-popover");
        let progress = motion::presence(window, cx, key.clone(), self.info, Tween::new(0.16, EASE_OUT))?;
        let open = self.info;
        // `y: -4` as it comes; it goes where it is.
        let y = if open { -4. * (1. - progress) } else { 0. };
        Some(
            deferred(
                div()
                    .id(key)
                    .absolute()
                    .right_0()
                    .top(px(36. + 8. + y))
                    .w(px(210.))
                    .rounded(px(25.2))
                    .bg(gpui::white())
                    .p_3()
                    .text_size(px(13.))
                    .line_height(px(13. * 1.375))
                    .text_color(hex(crate::tailwind::NEUTRAL_600))
                    .opacity(progress.clamp(0., 1.))
                    .tw_shadow_xl()
                    .border_1()
                    .border_color(gpui::black().opacity(0.05))
                    .when(open, |popover| {
                        // A press on "i" is inside too: its click toggles the popover.
                        popover.on_mouse_down_out(cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                            if !button.bounds_or_default(cx).contains(&event.position) {
                                this.info = false;
                                cx.notify();
                            }
                        }))
                    })
                    .child("Your available balance. It updates the moment a payment is sent or received."),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    fn contacts_row(&mut self, window: &mut Window, cx: &mut Context<Self>, cq: Cq) -> AnyElement {
        let av = cq.clamp(44., 12.6, 62.);
        let tap = Spring::from_duration(0.25, 0.2);
        let people: Vec<Contact> = self.contacts.iter().take(MAX_VISIBLE_CONTACTS).cloned().collect();
        let mut buttons = Vec::new();
        for contact in people {
            let id = ElementId::NamedChild(Arc::new(self.key(cx, "contact")), contact.id.clone());
            let (pointer, scale, hovered) = pressed_scale(window, cx, &id, 0.93, tap);
            let lift = motion::animate(
                window,
                cx,
                child_id(&id, "lift"),
                if hovered { -3. } else { 0. },
                Tween::new(0.2, Easing::TAILWIND_EASE_OUT),
            );
            // `color-mix(in srgb, tint 45%, white)`
            let ring = motion::mix_css(contact.tint, gpui::white(), 0.55);
            let (focus, focus_shown) = button_focus(window, cx, &id);
            let contact_id = contact.id.clone();
            buttons.push(
                pointer
                    .track(div().id(id))
                    .track_focus(&focus)
                    .relative()
                    .top(px(lift))
                    .flex_none()
                    .size(px(av))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.show(SheetConfig::Send(Some(contact_id.clone())), window, cx)
                    }))
                    .child(
                        pressable::scaled(scale)
                            .rounded_full()
                            .bg(contact.tint)
                            .shadow(vec![
                                BoxShadow {
                                    inset: false,
                                    color: ring,
                                    offset: point(px(0.), px(0.)),
                                    blur_radius: px(0.),
                                    spread_radius: px(3. * scale),
                                },
                                shadow(0., 8., 16., -6., gpui::rgba(0x28468c59).into()),
                            ])
                            .overflow_hidden()
                            .text_size(px(av * 0.56 * scale))
                            .child(face(&contact.avatar, av * scale, window, cx)),
                    )
                    // The inline `boxShadow` takes the place of `focus-visible:ring-2`.
                    .when(focus_shown, |button| {
                        button.children(focus_marks(FULL, None, false, cx))
                    }),
            );
        }
        div()
            .relative()
            .flex()
            .justify_center()
            .gap(px(cq.of(2.2)))
            .mt(px(-av / 2.))
            .children(buttons)
            .into_any_element()
    }

    /// The last transaction's row.
    fn transaction_row(&self, transaction: &Transaction, window: &mut Window, cx: &mut App, cq: Cq) -> gpui::Div {
        let icon = cq.clamp(44., 12.4, 58.);
        let (title, date, amount) = (
            cq.clamp(15., 4.2, 19.),
            cq.clamp(12., 3.3, 15.),
            cq.clamp(18., 5.2, 24.),
        );
        let incoming = transaction.amount > 0.;
        div()
            .flex()
            .items_center()
            .gap(px(cq.of(3.2)))
            .child(div().flex_none().size(px(icon)).child(tx_icon(
                transaction.icon.as_ref(),
                transaction.amount,
                icon,
                cq.clamp(20., 5.6, 26.),
                window,
                cx,
            )))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(title))
                            .line_height(px(title * 1.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(hex(NEUTRAL_900))
                            .child(TrackedText::new(transaction.title.clone(), -0.01).truncate()),
                    )
                    .child(
                        div()
                            .mt_0p5()
                            .text_size(px(date))
                            .line_height(px(date * 1.5))
                            .text_color(hex(NEUTRAL_400))
                            .child(format::format_date(transaction.date, &self.locale)),
                    ),
            )
            .child(
                {
                    let mut amount = div();
                    amount.style().align_self = Some(AlignSelf::FlexEnd);
                    amount
                }
                .flex_none()
                .text_size(px(amount))
                .line_height(px(amount * 1.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(hex(if incoming { EMERALD_600 } else { NEUTRAL_900 }))
                .child(TrackedText::new(
                    format!(
                        "{}{}",
                        if incoming { "+" } else { "" },
                        self.money.full(transaction.amount.abs())
                    ),
                    -0.02,
                ))
                .tw_tabular_nums(),
            )
    }

    fn last_transaction(&mut self, window: &mut Window, cx: &mut Context<Self>, cq: Cq) -> AnyElement {
        // `AnimatePresence mode="popLayout" initial={false}` keyed by the first transaction.
        let first = self.transactions.first().cloned();
        if first.as_ref().map(|t| &t.id) != self.last.as_ref().map(|t| &t.id) {
            if let Some(previous) = self.last.take() {
                self.generation += 1;
                self.leaving.push(Leaving {
                    transaction: previous,
                    generation: self.generation,
                });
            }
            if self.last_drawn {
                self.generation += 1;
            }
        }
        // The same transaction, as it is now.
        self.last = first;
        let transition = Tween::new(0.28, EASE_OUT);
        let base = self.key(cx, "last");
        let row_key = |id: &SharedString, generation: u64| {
            ElementId::NamedChild(
                Arc::new(ElementId::NamedChild(Arc::new(base.clone()), id.clone())),
                generation.to_string().into(),
            )
        };

        let current = self.last.clone().map(|transaction| {
            let key = row_key(&transaction.id, self.generation);
            let initial = if self.last_drawn { 0. } else { 1. };
            let shown = motion::animate_from(window, cx, child_id(&key, "in"), initial, 1., transition);
            self.transaction_row(&transaction, window, cx, cq)
                .relative()
                .top(px(14. * (1. - shown)))
                .opacity(shown.clamp(0., 1.))
                .into_any_element()
        });
        self.last_drawn = true;

        let mut gone = Vec::new();
        let mut leaving = Vec::new();
        let items: Vec<(Transaction, u64)> = self
            .leaving
            .iter()
            .map(|leaving| (leaving.transaction.clone(), leaving.generation))
            .collect();
        for (transaction, generation) in items {
            let key = row_key(&transaction.id, generation);
            let left = motion::animate_from(window, cx, child_id(&key, "out"), 0., 1., transition);
            if left >= 1. {
                gone.push(generation);
                continue;
            }
            leaving.push(
                self.transaction_row(&transaction, window, cx, cq)
                    .absolute()
                    .top(px(-10. * left))
                    .left_0()
                    .right_0()
                    .opacity((1. - left).clamp(0., 1.))
                    .into_any_element(),
            );
        }
        self.leaving.retain(|leaving| !gone.contains(&leaving.generation));

        let empty = current.is_none().then(|| {
            div()
                .py_3()
                .text_size(px(15.))
                .line_height(px(22.5))
                .text_color(hex(NEUTRAL_400))
                .child("No transactions yet")
        });

        let view_all_id = child_id(&base, "view-all");
        let (view_all_focus, view_all_shown) = button_focus(window, cx, &view_all_id);
        let head = cq.clamp(12., 3.4, 15.);
        div()
            .mt(px(cq.of(3.4)))
            .rounded(px(cq.clamp(22., 6.4, 32.)))
            .p(px(cq.of(4.6)))
            .bg(linear_gradient(
                180.,
                linear_color_stop(hex(0xfcfcfc), 0.),
                linear_color_stop(hex(0xf4f4f5), 1.),
            ))
            .shadow(vec![shadow(0., 1., 2., 0., gpui::black().opacity(0.04))])
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(head))
                    .line_height(px(head * 1.5))
                    .child(div().text_color(hex(NEUTRAL_400)).child("Last transaction"))
                    .child(
                        div()
                            .id(view_all_id)
                            .track_focus(&view_all_focus)
                            .relative()
                            .m(px(-8.))
                            .p_2()
                            .rounded(px(14.))
                            .text_color(hex(NEUTRAL_800))
                            .underline()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, window, cx| match this.on_view_all.clone() {
                                Some(handler) => handler(window, cx),
                                None => this.show(SheetConfig::Activity, window, cx),
                            }))
                            .child("View all")
                            .when(view_all_shown, |button| {
                                button.children(focus_marks(14., Some(blue_ring()), false, cx))
                            }),
                    ),
            )
            .child(
                div()
                    .relative()
                    .mt(px(cq.of(3.)))
                    .min_h(px(cq.clamp(44., 12., 56.)))
                    .children(current)
                    .children(empty)
                    .children(leaving),
            )
            .into_any_element()
    }

    fn actions(&mut self, window: &mut Window, cx: &mut Context<Self>, cq: Cq) -> AnyElement {
        let height = cq.clamp(46., 13.2, 62.);
        let font = cq.clamp(15., 4.6, 21.);
        let press = Tween::new(0.15, Easing::TAILWIND_EASE_OUT);

        // The buttons' inline `boxShadow`s take the place of their `focus-visible:ring-2`.
        let settings_id = self.key(cx, "settings");
        let (pointer, scale, _) = pressed_scale(window, cx, &settings_id, 0.96, press);
        let (focus, focus_shown) = button_focus(window, cx, &settings_id);
        let settings = circle_button(settings_id, &pointer, height, scale)
            .track_focus(&focus)
            .on_click(cx.listener(|this, _, window, cx| this.show(SheetConfig::Settings, window, cx)))
            .child(div().relative().child(hex_icon(hex(NEUTRAL_800), scale)))
            .when(focus_shown, |button| {
                button.children(focus_marks(FULL, None, false, cx))
            });
        let activity_id = self.key(cx, "activity");
        let (pointer, scale, _) = pressed_scale(window, cx, &activity_id, 0.96, press);
        let (focus, focus_shown) = button_focus(window, cx, &activity_id);
        let activity = circle_button(activity_id, &pointer, height, scale)
            .track_focus(&focus)
            .on_click(cx.listener(|this, _, window, cx| this.show(SheetConfig::Activity, window, cx)))
            .child(
                div()
                    .relative()
                    .child(ico_scaled(SWAP, px(22.), 1.8, hex(NEUTRAL_800), scale)),
            )
            .when(focus_shown, |button| {
                button.children(focus_marks(FULL, None, false, cx))
            });

        let receive_id = self.key(cx, "receive");
        let (pointer, scale, _) = pressed_scale(window, cx, &receive_id, 0.97, press);
        let (focus, focus_shown) = button_focus(window, cx, &receive_id);
        let receive = pointer
            .track(div().id(receive_id))
            .track_focus(&focus)
            .relative()
            .min_w_0()
            .flex_grow_1()
            .flex_shrink_1()
            .flex_basis(gpui::relative(0.))
            .h(px(height))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(cq.of(1.4) * scale))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, window, cx| this.show(SheetConfig::Request, window, cx)))
            .child(light_surface(pressable::scaled(scale).rounded_full()))
            .child(
                div()
                    .relative()
                    .text_size(px(font * scale))
                    .line_height(px(font * 1.5 * scale))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(hex(NEUTRAL_900))
                    .child("Receive"),
            )
            .child(
                div()
                    .relative()
                    .child(art::ico(DOWN, px(font * 1.1 * scale), 2., hex(NEUTRAL_900))),
            )
            .when(focus_shown, |button| {
                button.children(focus_marks(FULL, None, false, cx))
            });
        // `flex-[1.15]`
        let mut receive = receive;
        receive.style().flex_grow = Some(1.15);

        let send_id = self.key(cx, "send");
        let (pointer, scale, _) = pressed_scale(window, cx, &send_id, 0.97, press);
        let (focus, focus_shown) = button_focus(window, cx, &send_id);
        let send = pointer
            .track(div().id(send_id))
            .track_focus(&focus)
            .relative()
            .min_w_0()
            .flex_1()
            .h(px(height))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(cq.of(1.4) * scale))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, window, cx| this.show(SheetConfig::Send(None), window, cx)))
            .child(
                pressable::scaled(scale)
                    .rounded_full()
                    .overflow_hidden()
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(hex(0x2b2b2e), 0.),
                        linear_color_stop(gpui::black(), 1.),
                    ))
                    .shadow(vec![shadow(0., 10., 20., -8., gpui::black().opacity(0.55))])
                    // The shine (`blur-[9px]` of white at 25%).
                    .child(
                        div()
                            .absolute()
                            .left(gpui::relative(0.12))
                            .top(gpui::relative(0.04))
                            .w(gpui::relative(0.46))
                            .h(gpui::relative(0.46))
                            .rounded_full()
                            .shadow(vec![gaussian_shadow(0., 0., 9., 0., gpui::white().opacity(0.25))]),
                    ),
            )
            .child(
                div()
                    .relative()
                    .text_size(px(font * scale))
                    .line_height(px(font * 1.5 * scale))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(gpui::white())
                    .child("Send"),
            )
            .child(
                div()
                    .relative()
                    .child(art::ico(UP, px(font * 1.1 * scale), 2., gpui::white())),
            )
            .when(focus_shown, |button| {
                button.children(focus_marks(FULL, None, false, cx))
            });

        div()
            .mt(px(cq.of(3.4)))
            .flex()
            .items_center()
            .gap(px(cq.of(1.8)))
            .child(settings)
            .child(activity)
            .child(receive)
            .child(send)
            .into_any_element()
    }
}

/// A rectangle `w` by `h` with corners of `top` above and `bottom` below (each at most half the size).
fn corner_rect(w: f32, h: f32, top: f32, bottom: f32) -> Vec<vector::P> {
    let scale = (w / (2. * top.max(bottom))).min(h / (top + bottom)).min(1.);
    let (top, bottom) = (top * scale, bottom * scale);
    let mut points = Vec::new();
    let corner = |points: &mut Vec<vector::P>, cx: f32, cy: f32, r: f32, start: f32| {
        for step in 0..=12 {
            let angle = start + std::f32::consts::FRAC_PI_2 * step as f32 / 12.;
            points.push((cx + r * angle.cos(), cy + r * angle.sin()));
        }
    };
    use std::f32::consts::PI;
    corner(&mut points, w - top, top, top, -PI / 2.);
    corner(&mut points, w - bottom, h - bottom, bottom, 0.);
    corner(&mut points, bottom, h - bottom, bottom, PI / 2.);
    corner(&mut points, top, top, top, PI);
    points
}

impl Render for MoneyCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let card_key = self.key(cx, "card");
        let bounds = Measured::new(window, cx, child_id(&card_key, "bounds"));
        let width = f32::from(bounds.bounds_or_default(cx).size.width);
        let cq = Cq(if width > 0. { width.min(480.) } else { 480. } / 100.);

        let panel = self.balance_panel(window, cx, cq);
        let contacts = self.contacts_row(window, cx, cq);
        let last = self.last_transaction(window, cx, cq);
        let actions = self.actions(window, cx, cq);
        let sheet = self.sheet_view(window, cx);

        div()
            .relative()
            .mx_auto()
            .w_full()
            .max_w(px(480.))
            .font_family(cx.theme().font_sans.clone())
            .child(bounds.probe())
            .child(
                div()
                    .relative()
                    .rounded(px(cq.clamp(28., 8., 40.)))
                    .p(px(cq.of(3.)))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(hex(WHITE), 0.),
                        linear_color_stop(hex(0xf6f6f7), 1.),
                    ))
                    .shadow(vec![
                        shadow(0., 1., 2., 0., gpui::black().opacity(0.04)),
                        shadow(0., 10., 20., -10., gpui::rgba(0x141e3c24).into()),
                        shadow(0., 40., 70., -30., gpui::rgba(0x141e3c47).into()),
                    ])
                    // `inset 0 0 0 1px rgba(255,255,255,0.9)`
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(cq.clamp(28., 8., 40.)))
                            .border_1()
                            .border_color(gpui::white().opacity(0.9)),
                    )
                    .child(panel)
                    .child(contacts)
                    .child(last)
                    .child(actions),
            )
            .children(sheet)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_follows_find_spring() {
        let close = |a: f32, b: f32| (a - b).abs() < 0.05;
        let check = |duration, bounce, stiffness, damping| {
            let spring = Spring::from_duration(duration, bounce);
            assert!(
                close(spring.stiffness, stiffness),
                "{duration} {bounce}: {}",
                spring.stiffness
            );
            assert!(
                close(spring.damping, damping),
                "{duration} {bounce}: {}",
                spring.damping
            );
        };
        check(0.45, 0.1, 355.18, 33.92);
        check(0.25, 0.2, 1294.36, 57.56);
        check(0.5, 0.3, 387.27, 27.55);
        check(0.3, 0.15, 839.0, 49.24);
    }
}
