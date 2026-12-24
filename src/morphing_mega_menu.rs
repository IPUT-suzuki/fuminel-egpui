//! EasyUI's Morphing Mega Menu (<https://easyui.site/components/morphing-mega-menu>).
//!
//! ## EasyUI との違い
//!
//! - panel が閉じるときの `scale` 0.97（開くときは 0.97 から 1）は無く、opacity だけで出入りする。trigger を押したときの
//!   `active:scale-[0.97]` も無い。
//! - 中身が入れ替わるときの `filter: blur(2px)` は無い（opacity と x だけ）。
//! - 45° 回した四角の矢印は、canvas にひし形として描く（上の 2 辺に線を引き、上の角を丸める）。
//! - panel と矢印は、後ろの要素より上に描くため（`z-50`・`z-20`）、ウィンドウの最後に描く。
//! - 選んでいない中身は、選んでいる中身の後ろに描き、マウスの出来事を受けない。閉じきった panel は大きさを 0 にして、
//!   マウスの出来事を受けない（閉じる途中の 0.12 秒は受ける）。
//! - リンク（`href`）の代わりに、中身の無い項目を押すと [`MorphingMegaMenu::on_navigate`] にその `href` を渡す。
//!   [`MenuLink`] は [`MenuLink::on_click`] で受ける。
//! - [`MenuLink`] のアイコン（EasyUI の部品の中の SVG の path）は、同じ path の SVG を画像として描く。
//! - panel をウィンドウの最後に描くので、Tab で panel のリンクへ移る順も、ページのほかの要素の後になる（EasyUI は
//!   trigger の並びのすぐ後）。
//! - 選んでいない中身と閉じた panel の中身（`inert`）は、消えきるまでの 0.18 秒（閉じるときは 0.12 秒）は Tab で
//!   止まる。消えきった後は描かず、Tab で止まらない。
//! - メニューの中の、フォーカスを取らない所を押しても閉じない（EasyUI はフォーカスが body へ移って閉じる）。
//! - `sm:`（640px）は、ウィンドウの幅で分ける。`className` と `useReducedMotion`・`aria-*` は無い。

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, App, ClickEvent, DispatchPhase, ElementId, Entity, FocusHandle, FontWeight, Hsla, Image, ImageFormat,
    IntoElement, KeyDownEvent, MouseDownEvent, ParentElement, PathBuilder, RenderOnce, SharedString, Styled, Window,
    canvas, div, img, point, prelude::*, px, relative, rgb,
};

use crate::focus::{self, keyed_focus};
use crate::layout::{Slots, slot_probe, use_slots};
use crate::motion::{self, Easing, Spring, Transition, Tween};
use crate::nav_layout::{key, key_n, ring};
use crate::pointer::Hover;
use crate::tailwind::TailwindText;
use crate::tailwind::{
    BREAKPOINT_SM, NEUTRAL_50, NEUTRAL_100, NEUTRAL_200, NEUTRAL_300, NEUTRAL_400, NEUTRAL_500, NEUTRAL_600,
    NEUTRAL_700, NEUTRAL_800, NEUTRAL_900, NEUTRAL_950,
};
use crate::theme::ActiveTheme;
use crate::truncate::TruncatedText;

const EASE_OUT: Easing = Easing::CubicBezier(0.23, 1., 0.32, 1.);
const GAP: f32 = 12.;
const ARROW: f32 = 12.;
const CLOSE_DELAY: Duration = Duration::from_millis(120);
const ARROW_SPRING: Spring = Spring::new(600., 45., 0.6);
const FADE: Tween = Tween::new(0.18, EASE_OUT);
const FADE_OUT: Tween = Tween::new(0.12, EASE_OUT);
/// Tailwind's `transition-[background-color,transform] duration-150 ease-out`.
const TRIGGER_BG: Tween = Tween::new(0.15, Easing::CubicBezier(0., 0., 0.2, 1.));

fn hsla(color: u32) -> Hsla {
    rgb(color).into()
}

/// The icons of EasyUI's [`MenuLink`]: lucide-like strokes drawn by the component itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MenuIcon {
    /// A card.
    Card,
    /// A lightning bolt.
    Zap,
    /// A globe.
    Globe,
    /// A shield.
    Shield,
    /// Angle brackets.
    Code,
    /// A terminal prompt.
    Terminal,
    /// An open book.
    Book,
    /// Two people.
    Users,
    /// A briefcase.
    Briefcase,
    /// A bar chart.
    Chart,
}

impl MenuIcon {
    fn path(self) -> &'static str {
        match self {
            MenuIcon::Card => "M3 7h18v10H3z M3 11h18",
            MenuIcon::Zap => "M13 3L5 13h6l-1 8 8-10h-6z",
            MenuIcon::Globe => "M12 3a9 9 0 100 18 9 9 0 000-18z M3 12h18 M12 3c3 3 3 15 0 18 M12 3c-3 3-3 15 0 18",
            MenuIcon::Shield => "M12 3l8 3v6c0 5-3.5 8-8 9-4.5-1-8-4-8-9V6z",
            MenuIcon::Code => "M8 8l-4 4 4 4 M16 8l4 4-4 4",
            MenuIcon::Terminal => "M4 6l6 6-6 6 M12 18h8",
            MenuIcon::Book => "M4 5h6a2 2 0 012 2v12a2 2 0 00-2-2H4z M20 5h-6a2 2 0 00-2 2v12a2 2 0 012-2h6z",
            MenuIcon::Users => {
                "M9 11a3 3 0 100-6 3 3 0 000 6z M3 20c0-3 3-5 6-5s6 2 6 5 M17 11a3 3 0 000-6 M21 20c0-2-1.5-4-4-4.5"
            }
            MenuIcon::Briefcase => "M3 8h18v11H3z M9 8V5h6v3",
            MenuIcon::Chart => "M4 20V10 M10 20V4 M16 20v-7 M22 20H2",
        }
    }

    /// The icon as an SVG image stroked with `color`.
    fn image(self, color: Hsla) -> Arc<Image> {
        let color = gpui::Rgba::from(color);
        let hex = |value: f32| (value.clamp(0., 1.) * 255.).round() as u8;
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#{:02x}{:02x}{:02x}" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="{}"/></svg>"##,
            hex(color.r),
            hex(color.g),
            hex(color.b),
            self.path()
        );
        Arc::new(Image::from_bytes(ImageFormat::SVG, svg.into_bytes()))
    }
}

type Handler<T> = Rc<dyn Fn(&T, &mut Window, &mut App) + 'static>;

/// A link with an icon, a title and a description, for the panels of a [`MorphingMegaMenu`].
#[derive(IntoElement)]
pub struct MenuLink {
    id: ElementId,
    icon: MenuIcon,
    title: SharedString,
    desc: SharedString,
    href: SharedString,
    on_click: Option<Handler<ClickEvent>>,
}

impl MenuLink {
    /// A link titled `title`, told apart from the others of its panel by it.
    pub fn new(icon: MenuIcon, title: impl Into<SharedString>, desc: impl Into<SharedString>) -> Self {
        let title = title.into();
        Self {
            id: ElementId::Name(title.clone()),
            icon,
            title,
            desc: desc.into(),
            href: "#".into(),
            on_click: None,
        }
    }

    /// Where the link leads (`#` by default).
    pub fn href(mut self, href: impl Into<SharedString>) -> Self {
        self.href = href.into();
        self
    }

    /// Runs `handler` when the link is clicked.
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for MenuLink {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let sm = window.viewport_size().width >= BREAKPOINT_SM;
        let hover = Hover::colors(
            window,
            cx,
            ElementId::NamedChild(Arc::new(self.id.clone()), "hover".into()),
        );
        let hover_bg = hsla(if dark { NEUTRAL_900 } else { NEUTRAL_100 });
        let icon_color = hsla(if dark { NEUTRAL_300 } else { NEUTRAL_700 });
        let on_click = self.on_click.clone();
        let desc_size = if sm { 13. } else { 12. };
        // An `<a href>`: a tab stop, `focus-visible:bg-neutral-100` and `index.css`'s outline, which `outline-none`
        // keeps. Enter follows it; Space does not.
        let focus = keyed_focus(
            window,
            cx,
            ElementId::NamedChild(Arc::new(self.id.clone()), "focus".into()),
            true,
        );
        let focus_visible = focus::is_focus_visible(&focus, window, cx);
        let focus_bg = motion::animate(
            window,
            cx,
            ElementId::NamedChild(Arc::new(self.id.clone()), "focus-bg".into()),
            if focus_visible { 1. } else { 0. },
            Tween::TAILWIND,
        );
        let radius = theme.rounded_xl();
        div()
            .id(self.id.clone())
            .track_focus(&focus)
            .relative()
            .flex()
            .gap(px(if sm { 12. } else { 10. }))
            .rounded(radius)
            .p(px(if sm { 12. } else { 8. }))
            .bg(motion::mix_css(
                hover_bg.alpha(0.),
                hover_bg,
                hover.progress.max(focus_bg),
            ))
            .on_hover(hover.listener())
            .on_click(move |event, window, cx| {
                if !crate::focus::clicked_by(event, gpui::KeyboardButton::Enter) {
                    return;
                }
                if let Some(on_click) = &on_click {
                    on_click(event, window, cx);
                }
            })
            .child(
                div()
                    .mt_0p5()
                    .size(px(if sm { 32. } else { 28. }))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(theme.rounded_lg())
                    .border_1()
                    .border_color(hsla(if dark { NEUTRAL_800 } else { NEUTRAL_200 }))
                    .child(img(self.icon.image(icon_color)).size_4()),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .tw_text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(hsla(if dark { NEUTRAL_100 } else { NEUTRAL_900 }))
                            .truncate()
                            .child(TruncatedText::new(self.title)),
                    )
                    .child(
                        div()
                            .text_size(px(desc_size))
                            .line_height(px(desc_size * 1.375))
                            .text_color(hsla(NEUTRAL_500))
                            .line_clamp(2)
                            .child(self.desc),
                    ),
            )
            .when(focus_visible, |link| {
                link.child(focus::focus_visible(radius, theme.indicator_active))
            })
    }
}

/// An entry of a [`MorphingMegaMenu`]: a trigger with a panel, or a plain link without one.
pub struct MegaMenuItem {
    id: SharedString,
    label: SharedString,
    href: Option<SharedString>,
    content: Option<AnyElement>,
}

impl MegaMenuItem {
    /// An entry labelled `label`, told apart by `id`.
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            href: None,
            content: None,
        }
    }

    /// Where the entry leads, when it has no panel.
    pub fn href(mut self, href: impl Into<SharedString>) -> Self {
        self.href = Some(href.into());
        self
    }

    /// The panel the entry opens.
    pub fn content(mut self, content: impl IntoElement) -> Self {
        self.content = Some(content.into_any_element());
        self
    }
}

/// The panels of EasyUI's default entries.
#[derive(IntoElement, Clone, Copy)]
enum DefaultPanel {
    Products,
    Developers,
    Company,
}

impl RenderOnce for DefaultPanel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let sm = window.viewport_size().width >= BREAKPOINT_SM;
        let padding = px(if sm { 8. } else { 6. });
        match self {
            DefaultPanel::Products => div()
                .grid()
                .grid_cols(if sm { 2 } else { 1 })
                .gap_1()
                .p(padding)
                .w(px(if sm { 540. } else { 260. }))
                .child(MenuLink::new(
                    MenuIcon::Card,
                    "Payments",
                    "Accept cards and wallets worldwide",
                ))
                .child(MenuLink::new(
                    MenuIcon::Chart,
                    "Analytics",
                    "Revenue insights in real time",
                ))
                .child(MenuLink::new(
                    MenuIcon::Shield,
                    "Fraud",
                    "Block bad actors automatically",
                ))
                .child(MenuLink::new(
                    MenuIcon::Globe,
                    "Global",
                    "Local methods in 40+ countries",
                ))
                .child(MenuLink::new(MenuIcon::Zap, "Billing", "Subscriptions and invoicing"))
                .child(MenuLink::new(
                    MenuIcon::Users,
                    "Identity",
                    "Verify customers in seconds",
                )),
            DefaultPanel::Developers => {
                let dark = cx.theme().is_dark();
                let radius = cx.theme().rounded_xl();
                div()
                    .flex()
                    .when(!sm, |panel| panel.flex_col())
                    .w(px(if sm { 580. } else { 260. }))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .p(padding)
                            .child(MenuLink::new(
                                MenuIcon::Book,
                                "Documentation",
                                "Guides and API reference",
                            ))
                            .child(MenuLink::new(MenuIcon::Code, "SDKs", "Libraries for every stack"))
                            .child(MenuLink::new(MenuIcon::Terminal, "CLI", "Ship from your terminal")),
                    )
                    .child(
                        div()
                            .m(padding)
                            .when(sm, |card| card.ml_0().w(px(200.)))
                            .flex()
                            .flex_col()
                            .justify_end()
                            .rounded(radius)
                            .bg(hsla(if dark { NEUTRAL_900 } else { NEUTRAL_100 }))
                            .p(px(if sm { 16. } else { 10. }))
                            .child(
                                div()
                                    .map(|title| if sm { title.tw_text_sm() } else { title.tw_text_xs() })
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(hsla(if dark { NEUTRAL_100 } else { NEUTRAL_900 }))
                                    .child("Changelog"),
                            )
                            .child(
                                div()
                                    .mt(px(if sm { 4. } else { 2. }))
                                    .text_size(px(if sm { 13. } else { 12. }))
                                    .line_height(px(if sm { 13. } else { 12. } * 1.375))
                                    .text_color(hsla(NEUTRAL_500))
                                    .child("Everything we shipped this month, in one place."),
                            ),
                    )
            }
            DefaultPanel::Company => div()
                .flex()
                .flex_col()
                .w(px(if sm { 300. } else { 260. }))
                .p(padding)
                .child(MenuLink::new(MenuIcon::Users, "About", "Our story and values"))
                .child(MenuLink::new(MenuIcon::Briefcase, "Careers", "We're hiring")),
        }
    }
}

/// EasyUI's entries when none are given: three panels and a plain link.
pub fn default_items() -> Vec<MegaMenuItem> {
    vec![
        MegaMenuItem::new("products", "Products").content(DefaultPanel::Products),
        MegaMenuItem::new("developers", "Developers").content(DefaultPanel::Developers),
        MegaMenuItem::new("company", "Company").content(DefaultPanel::Company),
        MegaMenuItem::new("pricing", "Pricing").href("#pricing"),
    ]
}

/// A row of triggers sharing one panel, which morphs to each trigger's content and follows it with an arrow.
///
/// ```no_run
/// use egpui::{MegaMenuItem, MenuIcon, MenuLink, MorphingMegaMenu};
/// # fn view() -> impl gpui::IntoElement {
/// MorphingMegaMenu::new("menu").items([
///     MegaMenuItem::new("docs", "Docs").content(MenuLink::new(MenuIcon::Book, "Guides", "Start here")),
///     MegaMenuItem::new("blog", "Blog").href("/blog"),
/// ])
/// # }
/// ```
#[derive(IntoElement)]
pub struct MorphingMegaMenu {
    id: ElementId,
    items: Option<Vec<MegaMenuItem>>,
    on_navigate: Option<Handler<SharedString>>,
}

impl MorphingMegaMenu {
    /// EasyUI's menu with its default entries. `id` tells it apart from the other elements of its parent.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            items: None,
            on_navigate: None,
        }
    }

    /// The entries.
    pub fn items(mut self, items: impl IntoIterator<Item = MegaMenuItem>) -> Self {
        self.items = Some(items.into_iter().collect());
        self
    }

    /// Runs `handler` with the `href` of an entry without a panel when it is clicked (unless it is `#`).
    pub fn on_navigate(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_navigate = Some(Rc::new(handler));
        self
    }
}

/// Where a panel `panel_width` wide goes under a trigger centered at `center` in a menu `root_width` wide: its
/// width and left edge, kept inside the menu.
fn place(center: f32, panel_width: f32, root_width: f32) -> (f32, f32) {
    let width = panel_width.min(root_width);
    (width, (center - width / 2.).clamp(0., (root_width - width).max(0.)))
}

/// The arrow's center for the pointer (or the trigger's center) at `x`, kept 20px inside a panel wider than 44px.
fn clamp_arrow(x: f32, (width, left): (f32, f32)) -> f32 {
    if width > 44. {
        x.clamp(left + 20., left + width - 20.)
    } else {
        x
    }
}

struct State {
    open: bool,
    index: usize,
    morph: bool,
    arrow: f32,
    arrow_epoch: usize,
    close_epoch: usize,
    over_root: bool,
    over_panel: bool,
    /// The trigger that had the focus in the last frame, for `onFocus`.
    focused: Option<usize>,
    /// Whether the focus was inside the menu in the last frame, for `onBlur`.
    focus_within: bool,
    /// Set by Escape: the next [`show`] does nothing, so that moving the focus back to the trigger does not reopen.
    just_dismissed: bool,
}

// Slots: the triggers by their index, the panels after `PANELS`, the menu and the panel.
const PANELS: usize = 1 << 20;
const ROOT: usize = usize::MAX;
const PANEL: usize = usize::MAX - 1;

/// The width and left edge of the panel of item `index`, and the center of its trigger, from the last frame.
fn geometry(measured: &Slots, index: usize) -> Option<((f32, f32), f32)> {
    let (root, trigger) = (measured.get(ROOT)?, measured.get(index)?);
    let panel = measured
        .get(PANELS + index)
        .map_or(0., |panel| f32::from(panel.size.width));
    let center = f32::from(trigger.center().x - root.left());
    Some((place(center, panel, f32::from(root.size.width)), center))
}

fn show(state: &Entity<State>, measured: &Entity<Slots>, index: usize, cx: &mut App) {
    if state.read(cx).just_dismissed {
        state.update(cx, |state, _| state.just_dismissed = false);
        return;
    }
    let Some((panel, center)) = geometry(measured.read(cx), index) else {
        return;
    };
    state.update(cx, |state, cx| {
        let was_open = state.open;
        state.close_epoch += 1;
        state.morph = was_open;
        state.index = index;
        state.open = true;
        state.arrow = clamp_arrow(center, panel);
        // The arrow jumps to its place on the first open, and springs afterwards.
        if !was_open {
            state.arrow_epoch += 1;
        }
        cx.notify();
    });
}

/// `querySelector("a,button")?.focus()` on the content of `content`: moves the focus to its first tab stop. A panel
/// that was closed draws its contents in the next frame, so this waits for it.
fn focus_first_in(content: FocusHandle, window: &mut Window) {
    window.on_next_frame(move |window, _| {
        window.on_next_frame(move |window, cx| {
            let before = window.focused(cx);
            window.focus(&content, cx);
            window.focus_next(cx);
            let focused = window.focused(cx);
            match focused {
                Some(focused) if focused != content && content.contains_focused(window, cx) => {
                    focus::focus_from_key(&focused, window, cx);
                }
                _ => match before {
                    Some(before) => window.focus(&before, cx),
                    None => window.blur(cx),
                },
            }
        });
    });
}

fn close(state: &Entity<State>, cx: &mut App) {
    state.update(cx, |state, cx| {
        state.open = false;
        cx.notify();
    });
}

fn schedule_close(state: &Entity<State>, cx: &mut App) {
    let epoch = state.update(cx, |state, _| {
        state.close_epoch += 1;
        state.close_epoch
    });
    let state = state.clone();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(CLOSE_DELAY).await;
        cx.update(|cx| {
            if state.read(cx).close_epoch == epoch {
                close(&state, cx);
            }
        });
    })
    .detach();
}

fn cancel_close(state: &Entity<State>, cx: &mut App) {
    state.update(cx, |state, _| state.close_epoch += 1);
}

impl RenderOnce for MorphingMegaMenu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let id = self.id.clone();
        let items = self.items.unwrap_or_else(default_items);
        let sm = window.viewport_size().width >= BREAKPOINT_SM;
        let state = window.use_keyed_state(key(&id, "state"), cx, |_, _| State {
            open: false,
            index: 0,
            morph: false,
            arrow: 0.,
            arrow_epoch: 0,
            close_epoch: 0,
            over_root: false,
            over_panel: false,
            focused: None,
            focus_within: false,
            just_dismissed: false,
        });
        let measured = use_slots(window, cx, key(&id, "bounds"));
        // The menu's handle tells whether the focus is inside it (`onBlur`); a content's, where its tab stops start.
        let root_focus = keyed_focus(window, cx, key(&id, "root-focus"), false);
        let content_focus: Vec<FocusHandle> = (0..items.len())
            .map(|i| keyed_focus(window, cx, key_n(&id, "content-focus", i), false))
            .collect();
        let (open, index, morph, arrow, arrow_epoch) = {
            let state = state.read(cx);
            (state.open, state.index, state.morph, state.arrow, state.arrow_epoch)
        };

        let mut triggers = div()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .gap_1()
            .py_2()
            .px_1();
        let mut focus_handles = Vec::with_capacity(items.len());
        for (i, item) in items.iter().enumerate() {
            // A `<button>`: `outline-none focus-visible:ring-2 focus-visible:ring-neutral-400`, and `index.css`'s
            // outline, which `outline-none` keeps.
            let focus = keyed_focus(window, cx, key_n(&id, "trigger-focus", i), true);
            let focus_visible = focus::is_focus_visible(&focus, window, cx);
            focus_handles.push(focus.clone());
            let active = open && index == i;
            let hover = Hover::new(window, cx, key_n(&id, "trigger-hover", i), TRIGGER_BG);
            let activeness = motion::animate(
                window,
                cx,
                key_n(&id, "trigger-active", i),
                if active { 1. } else { 0. },
                TRIGGER_BG,
            );
            let bg = hsla(if dark { NEUTRAL_900 } else { NEUTRAL_100 });
            let text = if active {
                hsla(if dark { NEUTRAL_50 } else { NEUTRAL_900 })
            } else {
                hsla(if dark { NEUTRAL_400 } else { NEUTRAL_600 })
            };
            let on_hover = hover.listener();
            let trigger = div()
                .id(key(&id, &format!("trigger-{}", item.id)))
                .track_focus(&focus)
                .rounded_full()
                .map(|trigger| {
                    if sm {
                        trigger.px(px(14.)).py_1p5().tw_text_sm()
                    } else {
                        trigger.px_2p5().py_1().tw_text_xs()
                    }
                })
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap()
                .text_color(text)
                .bg(bg.alpha(hover.progress.max(activeness).clamp(0., 1.)))
                .child(slot_probe(&measured, i))
                .child(item.label.clone())
                .when(focus_visible, |trigger| {
                    trigger
                        .child(ring(px(9999.), 2., hsla(NEUTRAL_400)))
                        .child(focus::focus_visible(px(9999.), theme.indicator_active))
                });
            let trigger = if item.content.is_some() {
                let (state, measured) = (state.clone(), measured.clone());
                let (clicked, moved) = ((state.clone(), measured.clone()), (state.clone(), measured.clone()));
                let pressed = (state.clone(), measured.clone(), content_focus[i].clone());
                trigger
                    // ArrowDown opens the panel and moves the focus to its first link.
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        if focus::modified_move(&event.keystroke) {
                            return;
                        }
                        if event.keystroke.key != "down" {
                            return;
                        }
                        let (state, measured, content) = &pressed;
                        show(state, measured, i, cx);
                        focus_first_in(content.clone(), window);
                    })
                    .on_hover(move |hovered, window, cx| {
                        on_hover(hovered, window, cx);
                        if *hovered {
                            show(&state, &measured, i, cx);
                        }
                    })
                    .on_click(move |_, _, cx| {
                        let (state, measured) = &clicked;
                        let current = state.read(cx);
                        if current.open && current.index == i {
                            close(state, cx);
                        } else {
                            show(state, measured, i, cx);
                        }
                    })
                    .on_mouse_move(move |event, _, cx| {
                        let (state, measured) = &moved;
                        let current = state.read(cx);
                        if !current.open || current.index != i {
                            return;
                        }
                        let measured = measured.read(cx);
                        let (Some((panel, _)), Some(root)) = (geometry(measured, i), measured.get(ROOT)) else {
                            return;
                        };
                        let target = clamp_arrow(f32::from(event.position.x - root.left()), panel);
                        state.update(cx, |state, cx| {
                            state.arrow = target;
                            cx.notify();
                        });
                    })
            } else {
                let (state, href, on_navigate) = (state.clone(), item.href.clone(), self.on_navigate.clone());
                trigger
                    .on_hover(move |hovered, window, cx| {
                        on_hover(hovered, window, cx);
                        if *hovered {
                            schedule_close(&state, cx);
                        }
                    })
                    .on_click(move |_, window, cx| {
                        if let (Some(href), Some(on_navigate)) = (&href, &on_navigate)
                            && href.as_ref() != "#"
                        {
                            on_navigate(href, window, cx);
                        }
                    })
            };
            triggers = triggers.child(trigger);
        }

        // `onFocus` on a trigger with a panel opens it; the focus leaving the menu (`onBlur`) closes it.
        let focused = focus_handles.iter().position(|focus| focus.is_focused(window));
        if focused != state.read(cx).focused {
            state.update(cx, |state, _| state.focused = focused);
            if let Some(i) = focused
                && items[i].content.is_some()
            {
                show(&state, &measured, i, cx);
            }
        }
        let focus_within = root_focus.contains_focused(window, cx);
        if focus_within != state.read(cx).focus_within {
            state.update(cx, |state, _| state.focus_within = focus_within);
            if !focus_within {
                close(&state, cx);
            }
        }

        // The panel: its size and place morph between the items' panels once it is open.
        let panel_size = |slot: usize, cx: &App| {
            measured.read(cx).get(slot).map_or((0., 0.), |bounds| {
                (f32::from(bounds.size.width), f32::from(bounds.size.height))
            })
        };
        let (panel_width, panel_height) = panel_size(PANELS + index, cx);
        let root_width = measured
            .read(cx)
            .get(ROOT)
            .map_or(panel_width, |root| f32::from(root.size.width));
        let center = measured
            .read(cx)
            .get(index)
            .zip(measured.read(cx).get(ROOT))
            .map_or(0., |(trigger, root)| f32::from(trigger.center().x - root.left()));
        let (panel_width, x) = place(center, panel_width, root_width);
        let morph_transition: Transition = if morph {
            Spring::from_duration(0.4, 0.1).into()
        } else {
            Tween::new(0., Easing::Linear).into()
        };
        let x = motion::animate(window, cx, key(&id, "panel-x"), x, morph_transition);
        let width = motion::animate(window, cx, key(&id, "panel-w"), panel_width, morph_transition);
        let height = motion::animate(window, cx, key(&id, "panel-h"), panel_height, morph_transition);
        let fade = if open { FADE } else { FADE_OUT };
        let shown = motion::animate(window, cx, key(&id, "panel-shown"), if open { 1. } else { 0. }, fade);
        let closed = !open && shown <= 0.;

        let border = hsla(if dark { NEUTRAL_800 } else { NEUTRAL_200 });
        let surface = hsla(if dark { NEUTRAL_950 } else { 0xffffff });
        let mut contents = Vec::new();
        let mut active_content = None;
        for (i, item) in items.into_iter().enumerate() {
            let Some(content) = item.content else {
                continue;
            };
            let active = i == index;
            let opacity = motion::animate(
                window,
                cx,
                key_n(&id, "content-shown", i),
                if active { 1. } else { 0. },
                FADE,
            );
            let offset = motion::animate(
                window,
                cx,
                key_n(&id, "content-x", i),
                if active {
                    0.
                } else if i < index {
                    -16.
                } else {
                    16.
                },
                FADE,
            );
            // `inert`: a content that is not shown takes no focus. Not drawn once it has faded out, its links are no tab
            // stops; it is still laid out, for its size.
            let inert = !(open && active) && (opacity <= 0.001 || closed);
            let wrapper = div()
                .id(key_n(&id, "content", i))
                .track_focus(&content_focus[i])
                .when(inert, |wrapper| wrapper.invisible())
                .absolute()
                .top_0()
                .left(px(offset))
                .opacity(opacity.clamp(0., 1.))
                .child(slot_probe(&measured, PANELS + i))
                .child(content);
            // The panel shown takes the pointer from the ones fading behind it.
            if active {
                active_content = Some(wrapper.occlude());
            } else {
                contents.push(wrapper);
            }
        }
        contents.extend(active_content);

        let panel = div()
            .id(key(&id, "panel"))
            .absolute()
            .left(px(x))
            .top(relative(1.))
            .pt(px(GAP))
            .opacity(shown.clamp(0., 1.))
            .child(slot_probe(&measured, PANEL))
            .when(open, |panel| {
                let state = state.clone();
                panel.on_hover(move |hovered, _, cx| {
                    let over_root = state.update(cx, |state, _| {
                        state.over_panel = *hovered;
                        state.over_root
                    });
                    if *hovered {
                        cancel_close(&state, cx);
                    } else if !over_root {
                        schedule_close(&state, cx);
                    }
                })
            })
            .child(
                div()
                    .relative()
                    .overflow_hidden()
                    // `box-content`: the border goes around the panel's size.
                    .map(|panel| {
                        if closed {
                            panel.size_0()
                        } else {
                            panel.w(px(width.max(0.) + 2.)).h(px(height.max(0.) + 2.))
                        }
                    })
                    .rounded(theme.rounded_2xl())
                    .border_1()
                    .border_color(border)
                    .bg(surface)
                    .shadow(crate::tailwind::ShadowSize::Xl.colored(gpui::black().alpha(0.05)))
                    .children(contents),
            );

        // The arrow: a square turned 45°, its center on the panel's top border.
        let arrow_x = motion::animate(window, cx, key_n(&id, "arrow", arrow_epoch), arrow, ARROW_SPRING);
        let arrow = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let half = ARROW / std::f32::consts::SQRT_2;
                let center = point(bounds.origin.x + px(arrow_x), bounds.origin.y + px(GAP));
                let at = |dx: f32, dy: f32| point(center.x + px(dx), center.y + px(dy));
                // `rounded-tl-[3px]`: the top corner, 3px along each side.
                let round = 3. / std::f32::consts::SQRT_2;
                let mut fill = PathBuilder::fill();
                fill.move_to(at(-half, 0.));
                fill.line_to(at(-round, -half + round));
                fill.curve_to(at(round, -half + round), at(0., -half));
                fill.line_to(at(half, 0.));
                fill.line_to(at(0., half));
                fill.close();
                if let Ok(path) = fill.build() {
                    window.paint_path(path, surface.alpha(surface.a * shown.clamp(0., 1.)));
                }
                let mut line = PathBuilder::stroke(px(1.));
                line.move_to(at(-half, 0.));
                line.line_to(at(-round, -half + round));
                line.curve_to(at(round, -half + round), at(0., -half));
                line.line_to(at(half, 0.));
                if let Ok(path) = line.build() {
                    window.paint_path(path, border.alpha(border.a * shown.clamp(0., 1.)));
                }
            },
        )
        .absolute()
        .left_0()
        .top(relative(1.))
        .w_full()
        .h(px(GAP * 2.));

        // A press outside the menu closes it.
        let outside = open.then(|| {
            let (state, measured) = (state.clone(), measured.clone());
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    let (state, measured) = (state.clone(), measured.clone());
                    window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                        if phase != DispatchPhase::Bubble {
                            return;
                        }
                        let inside = [ROOT, PANEL].into_iter().any(|slot| {
                            measured
                                .read(cx)
                                .get(slot)
                                .is_some_and(|bounds| bounds.contains(&event.position))
                        });
                        if !inside {
                            close(&state, cx);
                        }
                    });
                },
            )
            .absolute()
            .size_0()
        });

        div()
            .id(id.clone())
            .relative()
            .mx_auto()
            .w_full()
            .max_w(px(768.))
            .child(slot_probe(&measured, ROOT))
            .on_hover({
                let state = state.clone();
                move |hovered, _, cx| {
                    let over_panel = state.update(cx, |state, _| {
                        state.over_root = *hovered;
                        state.over_panel
                    });
                    if *hovered {
                        cancel_close(&state, cx);
                    } else if !over_panel {
                        schedule_close(&state, cx);
                    }
                }
            })
            .track_focus(&root_focus)
            .on_key_down({
                let state = state.clone();
                move |event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        let index = state.read(cx).index;
                        state.update(cx, |state, _| state.just_dismissed = true);
                        close(&state, cx);
                        if let Some(focus) = focus_handles.get(index) {
                            focus::focus_from_key(focus, window, cx);
                        }
                    }
                }
            })
            .child(triggers)
            .child(gpui::deferred(arrow))
            .child(gpui::deferred(panel))
            .children(outside)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_stays_inside_the_menu() {
        // Centered under the trigger when it fits.
        assert_eq!(place(400., 300., 768.), (300., 250.));
        // Pushed in from the edges.
        assert_eq!(place(60., 540., 768.), (540., 0.));
        assert_eq!(place(740., 540., 768.), (540., 228.));
        // No wider than the menu.
        assert_eq!(place(200., 900., 768.), (768., 0.));
        // The arrow keeps 20px from the panel's ends.
        assert_eq!(clamp_arrow(5., (540., 0.)), 20.);
        assert_eq!(clamp_arrow(5., (40., 0.)), 5.);
    }
}
