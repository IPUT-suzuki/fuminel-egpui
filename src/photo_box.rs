//! EasyUI's Photo Box (<https://easyui.site/components/photo-box>).
//!
//! ## Differences from EasyUI
//!
//! - The prints are drawn on `canvas`es, turned and scaled as EasyUI's transforms turn and scale them. GPUI cannot
//!   turn text, so their titles are pictures that resvg draws turned with them. Their shadows, and the cover's, are
//!   faint copies of the shape, grown to where the Gaussian blur reaches each share of its opacity.
//! - A print's picture is one of EasyUI's three drawings ([`PhotoArt`]); `src` images and other `art` nodes are not
//!   offered, as GPUI cannot turn an image.
//! - `filter: blur(2px)` on what recedes behind an opened print, and the cover's `backdrop-filter`, are not drawn:
//!   GPUI has neither. The cover's frosted strip is its gradient through its mask, without the blur.
//! - `inset` shadows are a 1px light line along the top edge; the latch's inner shadow is not drawn.
//! - Text that EasyUI sets in `"Hiragino Sans","Noto Sans JP",…` is in Hiragino Sans on desktop and Noto Sans CJK JP on the web. The box's
//!   `tracking-[0.24em]` label is drawn glyph by glyph.
//! - The cursor is a pointing hand over the prints (`zoom-in`) and over the opened print (`zoom-out`).
//! - Touch is not handled: GPUI has no touch events.

use std::rc::Rc;

use gpui::{
    App, ElementId, FocusHandle, FontWeight, Hsla, IntoElement, KeyDownEvent, KeyUpEvent, MouseButton, MouseMoveEvent,
    ParentElement, RenderOnce, SharedString, Styled, Window, canvas, div, linear_color_stop, linear_gradient,
    prelude::*, px, relative,
};

use crate::canvas_2d::{Mix, gradient_at};
use crate::card_canvas::{
    Align, Lettering, P2, Text, cubic, ellipse, fill, fill_clipped, fill_outside, hex, hexa, indexed_key, key,
    lettered_line, paint_linear_gradient, paint_turned, quadratic, rounded_rect, soft_shadow, stroke, stroke_round,
};
use crate::focus::{focus_from_key, focus_visible, is_focus_visible, keyed_focus};
use crate::layout::measure;
use crate::motion::Spring;
use crate::motion::{self, Easing, Transition, Tween};
use crate::text::TrackedText;
use crate::theme::{ActiveTheme, shadow};

/// The picture on a print: one of EasyUI's three drawings.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhotoArt {
    /// `SeaArt`: the sun setting over the sea.
    Sea,
    /// `CatArt`: a cat at a window.
    Cat,
    /// `ToriiArt`: a torii under clouds.
    Torii,
}

/// One print in a [`PhotoBox`] (`PhotoPrint`).
#[derive(Clone, Debug)]
pub struct PhotoPrint {
    id: SharedString,
    title: SharedString,
    caption: SharedString,
    art: PhotoArt,
}

impl PhotoPrint {
    /// A print with its id, the title on its border, the caption shown when it is opened, and its picture.
    pub fn new(
        id: impl Into<SharedString>,
        title: impl Into<SharedString>,
        caption: impl Into<SharedString>,
        art: PhotoArt,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            caption: caption.into(),
            art,
        }
    }
}

type OpenHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
type SelectHandler = Rc<dyn Fn(&Option<SharedString>, &mut Window, &mut App)>;

/// An orange frosted cover on a paper box of polaroid prints: hovering slides the box out and fans the prints,
/// clicking a print shows it large with its caption, and a click anywhere puts it back.
///
/// ```no_run
/// use egpui::PhotoBox;
/// # fn view() -> impl gpui::IntoElement {
/// PhotoBox::new("photos").on_select(|id, _, _| println!("{id:?}"))
/// # }
/// ```
#[derive(IntoElement)]
pub struct PhotoBox {
    id: ElementId,
    prints: Vec<PhotoPrint>,
    title: SharedString,
    subtitle: Option<SharedString>,
    open: Option<bool>,
    on_open_change: Option<OpenHandler>,
    on_select: Option<SelectHandler>,
}

impl PhotoBox {
    /// EasyUI's box of three prints. `id` tells it apart from the other elements of its parent.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            prints: vec![
                PhotoPrint::new("sea", "朝の海", "The sea at first light", PhotoArt::Sea),
                PhotoPrint::new("cat", "ねこ", "The cat at the window", PhotoArt::Cat),
                PhotoPrint::new("torii", "旅", "A torii on the way", PhotoArt::Torii),
            ],
            title: "写真箱".into(),
            subtitle: None,
            open: None,
            on_open_change: None,
            on_select: None,
        }
    }

    /// The prints; only the first 3 are used, as the box has 3 slots (`prints`).
    pub fn prints(mut self, prints: impl IntoIterator<Item = PhotoPrint>) -> Self {
        self.prints = prints.into_iter().take(3).collect();
        self
    }

    /// The title on the cover (`title`).
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = title.into();
        self
    }

    /// The line under the title; without it, "Photo Box · N prints" (`subtitle`).
    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// Opens or closes the box from the parent, instead of from the pointer (`open`).
    pub fn open(mut self, open: bool) -> Self {
        self.open = Some(open);
        self
    }

    /// Runs `handler` with whether the box is open, at first and each time it changes (`onOpenChange`).
    pub fn on_open_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_open_change = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` with the opened print's id, or `None`, at first and each time it changes (`onSelect`).
    pub fn on_select(mut self, handler: impl Fn(&Option<SharedString>, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

/* -------------------------------- Design space ------------------------------- */

const W: f32 = 490.;
const COVER: (f32, f32, f32, f32) = (16., 150., 247., 156.);
const BOX_LEFT: f32 = 97.;
const BOX_W: f32 = 273.;
const BOX_BACK_TOP: f32 = 157.;
const BOX_LIP_TOP: f32 = 241.;
const BOX_BOTTOM: f32 = 301.;
const SHIFT: f32 = 85.;
const PRINT_W: f32 = 120.;
const PRINT_H: f32 = 150.;
const PRINT_S: f32 = 0.7;
/// Print centres relative to the box's left edge, and turns, per slot: closed and open.
const IDLE: [(f32, f32, f32); 3] = [(118., 226., -6.), (170., 226., -1.), (222., 226., 4.)];
const OPEN: [(f32, f32, f32); 3] = [(97., 184., -12.), (154., 176., -2.), (227., 194., 9.)];
const EASE_OUT: Easing = Easing::CubicBezier(0.23, 1., 0.32, 1.);
#[cfg(target_arch = "wasm32")]
const JP: &str = crate::assets::JAPANESE_FAMILY;
#[cfg(not(target_arch = "wasm32"))]
const JP: &str = "Hiragino Sans";

/// The stage's height, its vertical offset, the opened print's scale and its centre's height.
fn metrics(compact: bool) -> (f32, f32, f32, f32) {
    if compact {
        (530., 45., 2.4, 208.)
    } else {
        (440., 0., 2.05, 172.)
    }
}

/// Where a print is: its offset from its slot, its turn in degrees, its scale and its opacity.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Pose {
    x: f32,
    y: f32,
    rotate: f32,
    scale: f32,
    opacity: f32,
}

#[derive(Default)]
struct PhotoState {
    hover: bool,
    pinned: bool,
    selected: Option<usize>,
    lifted: Option<usize>,
    /// The last print opened, whose caption stays while the layer fades out.
    caption: Option<usize>,
    over_print: bool,
    /// The print to give the focus back to when the key that put it back is released, so that its release does not
    /// click the print.
    refocus: Option<usize>,
    reported_open: Option<bool>,
    reported_selected: Option<Option<usize>>,
}

fn update(state: &gpui::Entity<PhotoState>, cx: &mut App, change: impl FnOnce(&mut PhotoState)) {
    state.update(cx, |state, cx| {
        change(state);
        cx.notify();
    });
}

impl RenderOnce for PhotoBox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let list: Vec<PhotoPrint> = self.prints.iter().take(3).cloned().collect();
        let count = list.len();
        let subtitle = self
            .subtitle
            .clone()
            .unwrap_or_else(|| format!("Photo Box · {count} prints").into());
        let state = window.use_keyed_state(key(&id, "state"), cx, |_, _| PhotoState::default());
        // The prints' `<button>`s, the cover's, and the layer over an opened print (`tabIndex={-1}`).
        let handle =
            |name, window: &mut Window, cx: &mut App| -> FocusHandle { keyed_focus(window, cx, key(&id, name), false) };
        let cover_focus = handle("cover-focus", window, cx).tab_stop(true);
        let layer_focus = handle("layer-focus", window, cx);
        let print_focus: Rc<Vec<FocusHandle>> = Rc::new(
            (0..count)
                .map(|i| keyed_focus(window, cx, indexed_key(&id, "print-focus", i), false))
                .collect(),
        );
        let (bounds, probe) = measure(window, cx, key(&id, "wrap"));
        let width = bounds.map_or(0., |b| f32::from(b.size.width));
        let origin = bounds.map_or((0., 0.), |b| (f32::from(b.origin.x), f32::from(b.origin.y)));
        let compact = width > 0. && width < 520.;
        let (stage_h, oy, s_exp, exp_cy) = metrics(compact);
        let k = if width > 0. { width / W } else { 1. };

        let (hover, pinned, selected, lifted, caption, over_print) = {
            let s = state.read(cx);
            (s.hover, s.pinned, s.selected, s.lifted, s.caption, s.over_print)
        };
        let selected = selected.filter(|i| *i < count);
        let open = self.open.unwrap_or(hover) || pinned || selected.is_some();
        let expanded = selected.is_some();
        self.report(&state, open, selected, &list, window, cx);
        let indicator = cx.theme().indicator_active;
        let label_font = cx.theme().font_sans.clone();
        let print_ring = (0..count).find(|i| is_focus_visible(&print_focus[*i], window, cx));
        let cover_ring = is_focus_visible(&cover_focus, window, cx);
        let layer_ring = is_focus_visible(&layer_focus, window, cx);

        let fade = Tween::new(0.28, EASE_OUT);
        let away = motion::animate(window, cx, key(&id, "away"), if expanded { 1. } else { 0. }, fade);
        let dim = motion::lerp(1., 0.14, away);
        let box_x = motion::animate(
            window,
            cx,
            key(&id, "box-x"),
            if open { SHIFT } else { 0. },
            Spring::from_duration(0.55, 0.12),
        );

        // Each print's pose, from framer-motion's `printAnim` and `printTransition`.
        let mut poses = Vec::with_capacity(count);
        let mut landed = true;
        for i in 0..count {
            let (icx, icy, ir) = IDLE[i];
            let (ocx, ocy, or) = OPEN[i];
            let target = if selected == Some(i) {
                Pose {
                    x: SHIFT + (W / 2. - (BOX_LEFT + icx + SHIFT)),
                    y: exp_cy - (icy + oy),
                    rotate: 0.,
                    scale: s_exp,
                    opacity: 1.,
                }
            } else if open {
                Pose {
                    x: SHIFT + (ocx - icx),
                    y: ocy - icy,
                    rotate: or,
                    scale: PRINT_S,
                    opacity: if expanded { 0.14 } else { 1. },
                }
            } else {
                Pose {
                    x: 0.,
                    y: 0.,
                    rotate: ir,
                    scale: PRINT_S,
                    opacity: 1.,
                }
            };
            let spring = if selected == Some(i) {
                Transition::from(Spring::from_duration(0.55, 0.1))
            } else {
                let delay = if open {
                    i as f32 * 0.04
                } else {
                    (count - 1 - i) as f32 * 0.03
                };
                Transition::from(Spring::from_duration(0.55, 0.24)).delay(delay)
            };
            let channel = |name, target, window: &mut Window, cx: &mut App, transition: Transition| {
                motion::animate(window, cx, indexed_key(&id, name, i), target, transition)
            };
            let pose = Pose {
                x: channel("print-x", target.x, window, cx, spring),
                y: channel("print-y", target.y, window, cx, spring),
                rotate: channel("print-r", target.rotate, window, cx, spring),
                scale: channel("print-s", target.scale, window, cx, spring),
                opacity: channel("print-o", target.opacity, window, cx, fade.into()),
            };
            if lifted == Some(i) {
                landed = (pose.x - target.x).abs() < 0.05
                    && (pose.y - target.y).abs() < 0.05
                    && (pose.rotate - target.rotate).abs() < 0.05
                    && (pose.scale - target.scale).abs() < 0.001;
            }
            poses.push(pose);
        }
        if selected.is_none() && lifted.is_some() && landed {
            state.update(cx, |state, _| state.lifted = None);
        }

        let layer = motion::animate_from(
            window,
            cx,
            key(&id, "layer"),
            0.,
            if expanded { 1. } else { 0. },
            Tween::new(0.2, EASE_OUT),
        );

        let place = |x: f32, y: f32, w: f32, h: f32| {
            div()
                .absolute()
                .left(px(x * k))
                .top(px(y * k))
                .w(px(w * k))
                .h(px(h * k))
        };
        let highlight = |alpha: f32, inset: f32| {
            div()
                .absolute()
                .top_0()
                .left(px(inset * k))
                .right(px(inset * k))
                .h(px(1.))
                .bg(hexa(0xffffff, alpha))
        };
        let gradient = |top: u32, bottom: u32| {
            linear_gradient(
                180.,
                linear_color_stop(hex(top), 0.),
                linear_color_stop(hex(bottom), 1.),
            )
        };

        let back = place(BOX_LEFT + box_x, BOX_BACK_TOP + oy, BOX_W, BOX_BOTTOM - BOX_BACK_TOP)
            .rounded_t(px(10. * k))
            .bg(gradient(0xbba67c, 0xad9669))
            .opacity(dim)
            .child(highlight(0.25, 10.));
        let lip = place(BOX_LEFT + box_x, BOX_LIP_TOP + oy, BOX_W, BOX_BOTTOM - BOX_LIP_TOP)
            .rounded_t(px(3. * k))
            .rounded_b(px(10. * k))
            .bg(gradient(0xecdcb9, 0xe3d1a9))
            .shadow(vec![shadow(0., 10. * k, 16. * k, -8. * k, hexa(0x5a3c14, 0.35))])
            .opacity(dim)
            .child(highlight(0.55, 3.))
            .child(
                div()
                    .absolute()
                    .left(px((BOX_W / 2. - 15.) * k))
                    .top(px(-3. * k))
                    .size(px(30. * k))
                    .rounded_full()
                    .bg(hex(0xcdb584)),
            )
            .child(
                // `text-[9px] uppercase tracking-[0.24em]`
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(px(13. * k))
                    .child(lettered_line(
                        Text {
                            text: format!("PRINTS · {count}").into(),
                            family: label_font.clone(),
                            weight: FontWeight::MEDIUM,
                            size: 9. * k,
                            color: hexa(0x6e5a37, 0.6),
                            align: Align::Center,
                        },
                        Lettering {
                            spacing: 0.24,
                            line_height: 1.,
                        },
                    )),
            );
        let tab = place(BOX_LEFT + BOX_W - 4. + box_x, 207. + oy, 18., 38.)
            .rounded_l(px(2. * k))
            .rounded_r(px(7. * k))
            .bg(gradient(0xd1522a, 0xbd4320))
            .shadow(vec![shadow(0., 4. * k, 8. * k, -3. * k, hexa(0x78280a, 0.4))])
            .opacity(dim)
            .child(highlight(0.25, 2.));

        let cover = {
            let (cx0, cy0, cw, ch) = COVER;
            let cover_dim = dim;
            place(cx0, cy0 + oy, cw, ch)
                .child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, window, _| {
                            paint_cover(
                                window,
                                (f32::from(bounds.origin.x), f32::from(bounds.origin.y)),
                                k,
                                cover_dim,
                            )
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
                // Its style's `boxShadow` takes the place of `focus-visible:ring-2`, so only the page's outline shows.
                .when(cover_ring, |cover| cover.child(focus_visible(px(14. * k), indicator)))
                .child(
                    div()
                        .absolute()
                        .left(px(18. * k))
                        .right(px(18. * k))
                        .bottom(px(16. * k))
                        .opacity(dim)
                        .child(
                            div()
                                .font_family(JP)
                                .text_size(px(23. * k))
                                .line_height(relative(1.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(hex(0xffffff))
                                .child(TrackedText::new(self.title.clone(), 0.02).wrap()),
                        )
                        .child(
                            div()
                                .mt(px(7. * k))
                                .text_size(px(13. * k))
                                .line_height(relative(1.))
                                .text_color(hexa(0xffffff, 0.75))
                                .child(subtitle.clone()),
                        )
                        .child(div().mt(px(9. * k)).h(px(1.)).bg(hexa(0xffffff, 0.3)))
                        .child(div().mt(px(5. * k)).h(px(1.)).bg(hexa(0xffffff, 0.3))),
                )
        };

        let print_layer = |i: usize| {
            let (print, pose, ring) = (list[i].clone(), poses[i], print_ring == Some(i));
            canvas(
                |_, _, _| {},
                move |bounds, _, window, cx| {
                    let at = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
                    paint_print(window, cx, &print, i, pose, at, k, oy, ring.then_some(indicator))
                },
            )
            .absolute()
            .inset_0()
        };
        let on_top = selected.or(lifted);

        let mut stage = div().absolute().top_0().left_0().size_full().child(probe).child(back);
        for i in 0..count {
            if on_top != Some(i) {
                stage = stage.child(print_layer(i));
            }
        }
        stage = stage.child(lip).child(tab).child(cover);
        if let Some(i) = on_top {
            stage = stage.child(print_layer(i));
        }

        if let Some(i) = caption.filter(|i| *i < count && (expanded || layer > 0.)) {
            let print = &list[i];
            let rise = motion::animate_from(
                window,
                cx,
                indexed_key(&id, "caption", i),
                0.,
                1.,
                Transition::from(Tween::new(0.3, EASE_OUT)).delay(0.2),
            );
            let top = (exp_cy + PRINT_H * s_exp / 2. + 16.) * k;
            stage = stage.child(
                div().absolute().inset_0().opacity(layer.clamp(0., 1.)).child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(top + 8. * (1. - rise)))
                        .px_5()
                        .opacity(rise.clamp(0., 1.))
                        .flex()
                        .flex_col()
                        .items_center()
                        .text_center()
                        .child(
                            div()
                                .font_family(JP)
                                .text_size(px(17.))
                                .line_height(relative(1.25))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(hex(0x262626))
                                .child(print.title.clone()),
                        )
                        .child(
                            div()
                                .mt_1()
                                .text_size(px(14.))
                                .line_height(relative(1.375))
                                .text_color(hex(0x737373))
                                .child(print.caption.clone()),
                        )
                        .child(
                            div()
                                .mt_2()
                                .text_size(px(12.))
                                .line_height(px(16.))
                                .text_color(hex(0xa1a1a1))
                                .child("Click anywhere to put it back"),
                        ),
                ),
            );
        }

        // What takes the focus. GPUI needs an element for each; they take no room, as the drawing does the rest.
        let anchor = |name, i: usize| div().id(indexed_key(&id, name, i)).absolute().size_0();
        let mut anchors = Vec::with_capacity(count + 2);
        for (i, focus) in print_focus.iter().enumerate() {
            let (state, layer_focus) = (state.clone(), layer_focus.clone());
            anchors.push(
                anchor("print-anchor", i)
                    .track_focus(&focus.clone().tab_stop(open && !expanded))
                    .on_click(move |_, window, cx| {
                        if !open || expanded {
                            return;
                        }
                        update(&state, cx, |s| {
                            s.lifted = Some(i);
                            s.selected = Some(i);
                            s.caption = Some(i);
                        });
                        // `layerRef.current?.focus()` after a key: the layer matches `:focus-visible`.
                        focus_from_key(&layer_focus, window, cx);
                    }),
            );
        }
        let cover_state = state.clone();
        anchors.push(
            anchor("cover-anchor", 0)
                .track_focus(&cover_focus)
                // `onTap`: only a click from the keyboard (`detail === 0`) pins the box; the mouse opens it by hovering.
                .on_click(move |event, _, cx| {
                    if event.is_keyboard() {
                        update(&cover_state, cx, |s| s.pinned = !s.pinned);
                    }
                }),
        );
        let (down_state, up_state, up_focus) = (state.clone(), state.clone(), print_focus.clone());
        anchors.push(
            anchor("layer-anchor", 0)
                .track_focus(&layer_focus)
                .on_key_down(move |event: &KeyDownEvent, _, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "space" | "escape") {
                        update(&down_state, cx, |s| {
                            if let Some(i) = s.selected.take() {
                                s.refocus = Some(i);
                            }
                        });
                        cx.stop_propagation();
                    }
                })
                .on_key_up(move |_: &KeyUpEvent, window, cx| {
                    let refocus = up_state.update(cx, |s, _| s.refocus.take());
                    if let Some(focus) = refocus.and_then(|i| up_focus.get(i)) {
                        focus_from_key(focus, window, cx);
                    }
                }),
        );

        let mut wrap = div()
            .id(id.clone())
            .relative()
            .mx_auto()
            .w_full()
            .max_w(px(640.))
            .h(px(width * stage_h / W))
            .opacity(if width > 0. { 1. } else { 0. })
            .child(stage)
            .children(anchors)
            // The layer's `outline-none` gives way to the page's outline, which fades with the layer.
            .when(layer_ring, |wrap| {
                wrap.child(focus_visible(px(0.), indicator.opacity(layer.clamp(0., 1.))))
            });
        if over_print || expanded {
            wrap = wrap.cursor_pointer();
        }

        let (hit_poses, down_poses) = (poses.clone(), poses.clone());
        let (click_focus, click_layer) = (print_focus.clone(), layer_focus.clone());
        let (down_focus, down_layer, down_cover) = (print_focus.clone(), layer_focus.clone(), cover_focus.clone());
        let key_focus = print_focus.clone();
        let (move_state, leave_state, click_state, key_state, out_state) = (
            state.clone(),
            state.clone(),
            state.clone(),
            state.clone(),
            state.clone(),
        );
        let stage_point = move |position: gpui::Point<gpui::Pixels>| {
            (
                (f32::from(position.x) - origin.0) / k,
                (f32::from(position.y) - origin.1) / k - oy,
            )
        };
        wrap.on_mouse_move(move |event: &MouseMoveEvent, _, cx| {
            if expanded {
                return;
            }
            let (x, y) = stage_point(event.position);
            let inside = if open {
                (8. ..=480.).contains(&x) && (106. ..=314.).contains(&y)
            } else {
                (14. ..=392.).contains(&x) && (148. ..=310.).contains(&y)
            };
            let over = open && hit_print(&hit_poses, on_top, (x, y + oy), oy).is_some();
            let state = move_state.read(cx);
            if state.hover != inside || state.over_print != over {
                update(&move_state, cx, |s| {
                    s.hover = inside;
                    s.over_print = over;
                });
            }
        })
        .on_hover(move |hovered, _, cx| {
            if !hovered {
                update(&leave_state, cx, |s| {
                    s.hover = false;
                    s.over_print = false;
                });
            }
        })
        // A press focuses what is under it, as a browser focuses a clicked `<button>` or `tabIndex` element.
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            let (x, y) = stage_point(event.position);
            let target = if expanded {
                Some(&down_layer)
            } else if let Some(i) = open.then(|| hit_print(&down_poses, on_top, (x, y + oy), oy)).flatten() {
                down_focus.get(i)
            } else {
                in_cover((x, y + oy), oy).then_some(&down_cover)
            };
            if let Some(target) = target {
                window.focus(target, cx);
                window.prevent_default();
            }
        })
        .on_mouse_down_out(move |_, _, cx| {
            if out_state.read(cx).pinned {
                update(&out_state, cx, |s| s.pinned = false);
            }
        })
        .on_click(move |event, window, cx| {
            if expanded {
                // `collapse`, and the focus back on the print.
                let back = click_state.update(cx, |s, cx| {
                    cx.notify();
                    s.selected.take()
                });
                if let Some(focus) = back.and_then(|i| click_focus.get(i)) {
                    window.focus(focus, cx);
                }
                return;
            }
            if !open {
                return;
            }
            let (x, y) = stage_point(event.position());
            if let Some(i) = hit_print(&poses, on_top, (x, y + oy), oy) {
                update(&click_state, cx, |s| {
                    s.lifted = Some(i);
                    s.selected = Some(i);
                    s.caption = Some(i);
                    s.over_print = false;
                });
                window.focus(&click_layer, cx);
            }
        })
        // The root's `onKeyDown`: Escape puts an opened print back, or unpins the box.
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if event.keystroke.key != "escape" {
                return;
            }
            let back = key_state.update(cx, |s, cx| {
                cx.notify();
                let back = s.selected.take();
                if back.is_none() {
                    s.pinned = false;
                }
                back
            });
            if let Some(focus) = back.and_then(|i| key_focus.get(i)) {
                focus_from_key(focus, window, cx);
            }
        })
    }
}

impl PhotoBox {
    /// `useEffect(() => onOpenChange?.(open), [open])` and the same for `onSelect`: after the frame, when the value
    /// is new.
    fn report(
        &self,
        state: &gpui::Entity<PhotoState>,
        open: bool,
        selected: Option<usize>,
        list: &[PhotoPrint],
        window: &mut Window,
        cx: &mut App,
    ) {
        let (reported_open, reported_selected) = {
            let s = state.read(cx);
            (s.reported_open, s.reported_selected)
        };
        if reported_open != Some(open) {
            state.update(cx, |s, _| s.reported_open = Some(open));
            if let Some(handler) = self.on_open_change.clone() {
                window.defer(cx, move |window, cx| handler(&open, window, cx));
            }
        }
        if reported_selected != Some(selected) {
            state.update(cx, |s, _| s.reported_selected = Some(selected));
            if let Some(handler) = self.on_select.clone() {
                let id = selected.map(|i| list[i].id.clone());
                window.defer(cx, move |window, cx| handler(&id, window, cx));
            }
        }
    }
}

/// The print under `at` (stage coordinates), the one drawn on top first.
fn hit_print(poses: &[Pose], on_top: Option<usize>, at: P2, oy: f32) -> Option<usize> {
    let order = on_top
        .into_iter()
        .chain((0..poses.len()).rev().filter(|i| Some(*i) != on_top));
    for i in order {
        // The cover (`z-index: 20`) lies over every print but the lifted or opened one (30).
        if Some(i) != on_top && in_cover(at, oy) {
            return None;
        }
        let pose = poses[i];
        let (icx, icy, _) = IDLE[i];
        let center = (BOX_LEFT + icx + pose.x, icy + oy + pose.y);
        let (sin, cos) = (-pose.rotate.to_radians()).sin_cos();
        let (dx, dy) = (at.0 - center.0, at.1 - center.1);
        let (lx, ly) = ((dx * cos - dy * sin) / pose.scale, (dx * sin + dy * cos) / pose.scale);
        if lx.abs() <= PRINT_W / 2. && ly.abs() <= PRINT_H / 2. {
            return Some(i);
        }
    }
    None
}

/// Whether `at` (stage coordinates) is on the frosted cover.
fn in_cover(at: P2, oy: f32) -> bool {
    let (x, y, w, h) = COVER;
    (x..=x + w).contains(&at.0) && (y + oy..=y + oy + h).contains(&at.1)
}

/// The frosted cover's glass, its strip and its top highlight, with its shadows outside it; `at` is its top-left
/// corner and `k` the stage's scale.
fn paint_cover(window: &mut Window, at: P2, k: f32, dim: f32) {
    let (_, _, w, h) = COVER;
    let (w, h, r) = (w * k, h * k, 14. * k);
    let outline = rounded_rect(at.0, at.1, w, h, [r; 4]);

    // The button's shadows, which stay when the glass fades.
    for (offset, blur, spread, color) in [
        (22., 30., -14., hexa(0xa0460a, 0.5)),
        (4., 8., 0., hexa(0xa0460a, 0.18)),
    ] {
        soft_shadow(
            window,
            |grow| {
                rounded_rect(
                    at.0 - grow,
                    at.1 - grow,
                    w + 2. * grow,
                    h + 2. * grow,
                    [(r + grow).max(0.); 4],
                )
            },
            (0., offset * k),
            (blur * k, spread * k),
            color,
            Some(&outline),
        );
    }

    // `linear-gradient(135deg, …)`
    let dimmed = |(t, color): (f32, Hsla)| {
        (
            t,
            Hsla {
                a: color.a * dim,
                ..color
            },
        )
    };
    let stops = [
        (0., hexa(0xf28e54, 0.94)),
        (0.55, hexa(0xe8742f, 0.92)),
        (1., hexa(0xe26a24, 0.92)),
    ]
    .map(dimmed);
    paint_linear_gradient(window, &outline, (at.0, at.1, w, h), 135., &stops);

    // The frosted strip: the right 36%, `rgba(255,236,220, 0 → 0.3)` through a mask from clear to solid at 75%,
    // whose product is drawn as a line through eight of its points.
    let frost = |u: f32| dimmed((u, hexa(0xffecdc, 0.3 * u * (u / 0.75).min(1.))));
    let stops = [0., 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 1.].map(frost);
    paint_linear_gradient(window, &outline, (at.0 + w * 0.64, at.1, w * 0.36, h), 90., &stops);

    // `inset 0 1px 0 rgba(255,255,255,0.4)`
    let line = [(at.0, at.1), (at.0 + w, at.1), (at.0 + w, at.1 + 1.), (at.0, at.1 + 1.)];
    fill_clipped(window, &line, &[&outline], hexa(0xffffff, 0.4 * dim));
}

/// Paints print `i` at its pose; `at` is the stage's top-left corner on the window, `k` its scale. `ring` is the
/// page's outline color when the print matches `:focus-visible`.
#[allow(clippy::too_many_arguments)]
fn paint_print(
    window: &mut Window,
    cx: &mut App,
    print: &PhotoPrint,
    i: usize,
    pose: Pose,
    at: P2,
    k: f32,
    oy: f32,
    ring: Option<Hsla>,
) {
    let (icx, icy, _) = IDLE[i];
    let center = (BOX_LEFT + icx + pose.x, icy + oy + pose.y);
    let (sin, cos) = pose.rotate.to_radians().sin_cos();
    let s = pose.scale;
    // From the print's own coordinates (its centre at 0, 0) to the window.
    let map = move |(x, y): P2| {
        let (x, y) = (x * s, y * s);
        (
            at.0 + (center.0 + x * cos - y * sin) * k,
            at.1 + (center.1 + x * sin + y * cos) * k,
        )
    };
    let map_all = |points: Vec<P2>| points.into_iter().map(map).collect::<Vec<_>>();
    let o = pose.opacity.clamp(0., 1.);
    let alpha = |color: Hsla| Hsla {
        a: color.a * o,
        ..color
    };
    let (hw, hh) = (PRINT_W / 2., PRINT_H / 2.);
    // The band from `from` to `to` px outside the button's `rounded-[4px]` box, turned with it.
    let band = |from: f32, to: f32| {
        let edge = |d: f32| {
            map_all(rounded_rect(
                -hw - d,
                -hh - d,
                PRINT_W + 2. * d,
                PRINT_H + 2. * d,
                [4. + d; 4],
            ))
        };
        (edge(to), edge(from))
    };
    // `focus-visible:ring-2 ring-offset-2`: the offset's white, under the print. Its #e8742f ring lies where the
    // page's outline is drawn over it.
    if ring.is_some() {
        let (outer, inner) = band(0., 2.);
        fill_outside(window, &outer, &inner, alpha(hex(0xffffff)));
    }

    // `0 1px 2px rgba(60,40,20,0.28), 0 8px 16px -6px rgba(60,40,20,0.3)`, turned with the print.
    for (offset, blur, spread, color) in [(1., 2., 0., hexa(0x3c2814, 0.28)), (8., 16., -6., hexa(0x3c2814, 0.3))] {
        soft_shadow(
            window,
            |grow| {
                map_all(rounded_rect(
                    -hw - grow,
                    -hh - grow + offset,
                    PRINT_W + 2. * grow,
                    PRINT_H + 2. * grow,
                    [(4. + grow).max(0.); 4],
                ))
            },
            (0., 0.),
            (blur, spread),
            alpha(color),
            None,
        );
    }

    // The paper: `linear-gradient(180deg, #fbf9f5, #f3efe8)`, in bands.
    let paper = map_all(rounded_rect(-hw, -hh, PRINT_W, PRINT_H, [4.; 4]));
    let paper_stops = [(0., hex(0xfbf9f5)), (1., hex(0xf3efe8))];
    let bands = 6;
    for b in 0..bands {
        let (t0, t1) = (b as f32 / bands as f32, (b + 1) as f32 / bands as f32);
        let band = map_all(vec![
            (-hw - 1., -hh + PRINT_H * t0 - 0.3),
            (hw + 1., -hh + PRINT_H * t0 - 0.3),
            (hw + 1., -hh + PRINT_H * t1 + 0.3),
            (-hw - 1., -hh + PRINT_H * t1 + 0.3),
        ]);
        let color: Hsla = gradient_at(&paper_stops, (t0 + t1) / 2., Mix::Premultiplied).into();
        fill_clipped(window, &band, &[&paper], alpha(color));
    }

    // The picture, 7px in, 104px high, and its drawing.
    let (px0, py0) = (-hw + 7., -hh + 7.);
    let picture = map_all(rounded_rect(px0, py0, 106., 104., [2.; 4]));
    fill(window, &picture, alpha(hex(0xe5e5e5)));
    let art = move |(x, y): P2| map((px0 + x, py0 + y));
    paint_art(window, print.art, &art, &picture, s * k, o);
    stroke(
        window,
        &map_all(rounded_rect(px0 + 0.5, py0 + 0.5, 105., 103., [1.5; 4])),
        true,
        1. * s * k,
        alpha(hexa(0x000000, 0.06)),
    );

    // The title, 11px under the picture (`leading-none`), turned with the print.
    let title_center = map((0., py0 + 104. + 11. + 7.5));
    let title = Text {
        text: print.title.clone(),
        family: JP.into(),
        weight: FontWeight::MEDIUM,
        size: 15. * s * k,
        color: alpha(hex(0x525252)),
        align: Align::Center,
    };
    let lettering = Lettering {
        spacing: 0.,
        line_height: 1.,
    };
    paint_turned(window, cx, &title, lettering, title_center, pose.rotate);

    // The page's `:focus-visible` outline, 2px wide and 2px out, over the print.
    if let Some(color) = ring {
        let (outer, inner) = band(2., 4.);
        fill_outside(window, &outer, &inner, alpha(color));
    }
}

/// Paints one of the drawings (`viewBox="0 0 106 104"`); `map` takes its coordinates to the window, `clip` is the
/// picture's outline, `scale` the size of one unit and `o` the print's opacity.
fn paint_art(window: &mut Window, art: PhotoArt, map: &dyn Fn(P2) -> P2, clip: &[P2], scale: f32, o: f32) {
    let alpha = |color: u32, a: f32| hexa(color, a * o);
    let shape = |points: Vec<P2>| points.into_iter().map(map).collect::<Vec<_>>();
    let rect = |x: f32, y: f32, w: f32, h: f32| shape(rounded_rect(x, y, w, h, [0.; 4]));
    let put = |window: &mut Window, points: Vec<P2>, color: Hsla| fill_clipped(window, &points, &[clip], color);
    match art {
        PhotoArt::Sea => {
            let stops = [(0., hex(0xf7b76b)), (0.55, hex(0xf48a7b)), (1., hex(0xd9647f))];
            let bands = 14;
            for b in 0..bands {
                let (t0, t1) = (b as f32 / bands as f32, (b + 1) as f32 / bands as f32);
                let color: Hsla = gradient_at(&stops, (t0 + t1) / 2., Mix::Premultiplied).into();
                put(
                    window,
                    rect(0., 104. * t0 - 0.3, 106., 104. * (t1 - t0) + 0.6),
                    Hsla { a: o, ..color },
                );
            }
            put(
                window,
                shape(ellipse((64., 54.), 15., 15., 0., 40)),
                alpha(0xffd9a3, 0.92),
            );
            put(window, rect(0., 55., 106., 49.), alpha(0x27335e, 1.));
            for (x0, y, x1) in [
                (18., 63., 50.),
                (60., 69., 96.),
                (28., 78., 70.),
                (10., 90., 38.),
                (62., 92., 94.),
            ] {
                stroke_round(
                    window,
                    &shape(vec![(x0, y), (x1, y)]),
                    1.6 * scale,
                    alpha(0xf3a27a, 0.6),
                );
            }
        }
        PhotoArt::Cat => {
            put(window, rect(0., 0., 106., 104.), alpha(0xbfe0d1, 1.));
            let pane = shape(rounded_rect(66., 8., 30., 34., [4.; 4]));
            put(window, pane.clone(), alpha(0xd9f0e5, 1.));
            stroke(window, &pane, true, 2. * scale, alpha(0xa7cbb9, 1.));
            stroke(
                window,
                &shape(vec![(81., 8.), (81., 42.)]),
                false,
                2. * scale,
                alpha(0xa7cbb9, 1.),
            );
            stroke(
                window,
                &shape(vec![(66., 25.), (96., 25.)]),
                false,
                2. * scale,
                alpha(0xa7cbb9, 1.),
            );
            let mut body = vec![(22., 104.), (22., 70.)];
            body.extend(cubic((22., 70.), (22., 60.), (26., 54.), (30., 50.), 8));
            body.extend([(28., 30.), (42., 42.)]);
            body.extend(cubic((42., 42.), (48., 40.), (58., 40.), (64., 42.), 8));
            body.extend([(78., 30.), (76., 50.)]);
            body.extend(cubic((76., 50.), (80., 54.), (84., 60.), (84., 70.), 8));
            body.push((84., 104.));
            put(window, shape(body), alpha(0x45414f, 1.));
            for x in [40., 66.] {
                put(window, shape(ellipse((x, 62.), 6.2, 6.2, 0., 24)), alpha(0xf2c230, 1.));
                put(window, shape(ellipse((x, 62.), 1.6, 4.2, 0., 16)), alpha(0x1c1a22, 1.));
            }
            put(
                window,
                shape(vec![(50., 73.), (53., 76.2), (56., 73.)]),
                alpha(0xf19aa8, 1.),
            );
            for (a, b) in [
                ((31., 75.), (14., 72.)),
                ((31., 79.), (14., 81.)),
                ((75., 75.), (92., 72.)),
                ((75., 79.), (92., 81.)),
            ] {
                stroke_round(window, &shape(vec![a, b]), 0.9 * scale, alpha(0xffffff, 0.65));
            }
        }
        PhotoArt::Torii => {
            put(window, rect(0., 0., 106., 104.), alpha(0x8fbfee, 1.));
            put(window, shape(ellipse((26., 22.), 14., 6., 0., 32)), alpha(0xffffff, 1.));
            put(
                window,
                shape(ellipse((84., 14.), 10., 4.5, 0., 28)),
                alpha(0xffffff, 1.),
            );
            let mut hill = vec![(0., 84.)];
            hill.extend(cubic((0., 84.), (20., 66.), (46., 62.), (70., 66.), 12));
            hill.extend(cubic((70., 66.), (86., 68.), (98., 74.), (106., 80.), 10));
            hill.extend([(106., 104.), (0., 104.)]);
            put(window, shape(hill), alpha(0x3f7d46, 1.));
            let red = alpha(0xd4382b, 1.);
            put(window, rect(34., 44., 7., 46.), red);
            put(window, rect(65., 44., 7., 46.), red);
            put(window, rect(28., 54., 50., 6.), red);
            put(window, shape(rounded_rect(24., 40., 58., 6., [1.; 4])), red);
            let mut roof = vec![(19., 34.)];
            roof.extend(quadratic((19., 34.), (53., 39.), (87., 34.), 12));
            roof.push((88., 38.));
            roof.extend(quadratic((88., 38.), (53., 43.), (18., 38.), 12));
            put(window, shape(roof), alpha(0x25201f, 1.));
            let mut ground = vec![(0., 94.)];
            ground.extend(cubic((0., 94.), (30., 82.), (70., 82.), (106., 92.), 12));
            ground.extend([(106., 104.), (0., 104.)]);
            put(window, shape(ground), alpha(0x33693b, 1.));
        }
    }
}
