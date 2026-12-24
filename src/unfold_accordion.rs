//! EasyUI's UnfoldAccordion (<https://easyui.site/components/unfold-accordion>): sections whose content unfolds with
//! the chevron: the height follows `springGentle` while the content slides 4px down into place a little faster, so
//! they move as one.
//!
//! The accordion keeps which sections are open; [`UnfoldAccordion::default_open`] says which are open at first.
//!
//! # EasyUI との違い
//!
//! - The content's height is measured while drawing: the first frame of a section open at first is drawn closed.
//! - No `aria-expanded`.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, FocusHandle, FontWeight, Hsla, IntoElement, Pixels, Refineable, RenderOnce,
    SharedString, StyleRefinement, Styled, Window, div, prelude::*, px, relative, transparent_black,
};

use crate::focus::{is_focus_visible, keyed_focus};
use crate::icon::{Icon, IconName};
use crate::layout::{auto_height, is_height_measured};
use crate::motion::{self, Easing, Spring, Tween};
use crate::overlay::{Ring, child_id, focus_rings};
use crate::pointer::Hover;
use crate::smooth_accordion::{item_key, toggle};
use crate::tailwind::{BREAKPOINT_SM, TailwindText};
use crate::theme::{ActiveTheme, Theme};

type ToggleHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App) + 'static>;
type MetricsEdit = Box<dyn Fn(&mut UnfoldAccordionMetrics)>;
type ColorsEdit = Box<dyn Fn(&mut UnfoldAccordionColors)>;

/// How an [`UnfoldAccordion`] looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum UnfoldAccordionVariant {
    /// The items in one framed card, each with a ▾ at its end.
    #[default]
    Card,
    /// No frame: each title with a ▸ before it, and its content as you draw it.
    Section,
}

/// The sizes of an [`UnfoldAccordion`], in px, as [`UnfoldAccordion::metrics`] gets them: those of its variant.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct UnfoldAccordionMetrics {
    /// The room inside a title's button.
    pub trigger_padding: f32,
    /// The room around a title's button. Negative, it lets the button's ground reach past the text's edge.
    pub trigger_margin: f32,
    /// The corners of a title's button and its focus ring.
    pub trigger_radius: Pixels,
    /// The size of the ▾ or ▸.
    pub chevron_size: f32,
    /// The room at either side of an open item's content.
    pub content_padding_x: f32,
    /// The room under an open item's content.
    pub content_padding_bottom: f32,
    /// The weight of a subtitle. EasyUI's inherits the button's `font-medium`.
    pub subtitle_weight: FontWeight,
    /// How wide the line around a focused title is.
    pub focus_ring_width: f32,
    /// How far out of a focused title its line is.
    pub focus_ring_offset: f32,
}

/// The colors of an [`UnfoldAccordion`], as [`UnfoldAccordion::colors`] gets them.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct UnfoldAccordionColors {
    /// The card's ground.
    pub background: Hsla,
    /// The card's edge and the lines between items.
    pub border: Hsla,
    /// A title.
    pub title: Hsla,
    /// A subtitle.
    pub subtitle: Hsla,
    /// The ▾ or ▸.
    pub chevron: Hsla,
    /// The ▾ or ▸ with the pointer on its title.
    pub chevron_hover: Hsla,
    /// A title's ground under the pointer.
    pub trigger_hover_background: Hsla,
    /// The content's text, in [`UnfoldAccordionVariant::Card`].
    pub content_text: Hsla,
    /// The ring around a title that a key has the focus on.
    pub focus_ring: Hsla,
}

/// A section of an [`UnfoldAccordion`].
pub struct UnfoldAccordionItem {
    id: SharedString,
    title: SharedString,
    subtitle: Option<SharedString>,
    focus_handle: Option<FocusHandle>,
    content: AnyElement,
}

impl UnfoldAccordionItem {
    /// A section titled `title`, showing `content` when open. `id` tells it apart from the other sections.
    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>, content: impl IntoElement) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            subtitle: None,
            focus_handle: None,
            content: content.into_any_element(),
        }
    }

    /// Gives the title your focus handle in place of one of its own, to move the focus to it.
    pub fn focus_handle(mut self, handle: &FocusHandle) -> Self {
        self.focus_handle = Some(handle.clone());
        self
    }

    /// The smaller line under the title.
    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }
}

/// Sections that unfold. See the [module](self).
#[derive(IntoElement)]
pub struct UnfoldAccordion {
    id: ElementId,
    items: Vec<UnfoldAccordionItem>,
    allow_multiple: bool,
    default_open: Vec<SharedString>,
    open: Option<Vec<SharedString>>,
    on_toggle: Option<ToggleHandler>,
    variant: UnfoldAccordionVariant,
    animated: bool,
    clip_open_content: bool,
    metrics: Option<MetricsEdit>,
    colors: Option<ColorsEdit>,
    style: StyleRefinement,
}

impl UnfoldAccordion {
    /// An accordion with no sections yet, one open at a time, none open at first. `id` tells it apart from the other
    /// elements of its parent.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            items: Vec::new(),
            allow_multiple: false,
            default_open: Vec::new(),
            open: None,
            on_toggle: None,
            variant: UnfoldAccordionVariant::default(),
            animated: true,
            clip_open_content: true,
            metrics: None,
            colors: None,
            style: StyleRefinement::default(),
        }
    }

    /// The sections.
    pub fn items(mut self, items: impl IntoIterator<Item = UnfoldAccordionItem>) -> Self {
        self.items = items.into_iter().collect();
        self
    }

    /// Whether several sections can be open at once (`false`: opening one closes the others).
    pub fn allow_multiple(mut self, allow: bool) -> Self {
        self.allow_multiple = allow;
        self
    }

    /// The ids of the sections open at first.
    pub fn default_open<S: Into<SharedString>>(mut self, ids: impl IntoIterator<Item = S>) -> Self {
        self.default_open = ids.into_iter().map(Into::into).collect();
        self
    }

    /// The items open now, kept by you: a click only runs [`UnfoldAccordion::on_toggle`].
    pub fn open<S: Into<SharedString>>(mut self, ids: impl IntoIterator<Item = S>) -> Self {
        self.open = Some(ids.into_iter().map(Into::into).collect());
        self
    }

    /// Runs `handler` with the id of an item as its title is pressed.
    pub fn on_toggle(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }

    /// The look of the accordion.
    pub fn variant(mut self, variant: UnfoldAccordionVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Whether items open and close with motion (they do by default). Without it, at once.
    pub fn animated(mut self, animated: bool) -> Self {
        self.animated = animated;
        self
    }

    /// Whether a section open all the way still cuts its content to its box (`true` by default, as EasyUI's
    /// `overflow-hidden`). With `false`, what the content draws past its box, a list that opens from it, shows; the
    /// frame of [`UnfoldAccordionVariant::Card`] still cuts to itself.
    pub fn clip_open_content(mut self, clip: bool) -> Self {
        self.clip_open_content = clip;
        self
    }

    /// Changes the sizes of the variant.
    pub fn metrics(mut self, edit: impl Fn(&mut UnfoldAccordionMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }

    /// Changes the theme's colors of the accordion.
    pub fn colors(mut self, edit: impl Fn(&mut UnfoldAccordionColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// The items drawn open, when the accordion's own are `own`.
    fn open_ids(&self, own: &[SharedString]) -> Vec<SharedString> {
        self.open.clone().unwrap_or_else(|| own.to_vec())
    }

    fn resolved(&self, theme: &Theme) -> (UnfoldAccordionMetrics, UnfoldAccordionColors) {
        let section = self.variant == UnfoldAccordionVariant::Section;
        let mut metrics = UnfoldAccordionMetrics {
            trigger_padding: if section { 6. } else { 16. },
            trigger_margin: if section { -6. } else { 0. },
            trigger_radius: if section { theme.rounded_lg() } else { px(0.) },
            chevron_size: 16.,
            content_padding_x: if section { 0. } else { 16. },
            content_padding_bottom: if section { 0. } else { 16. },
            subtitle_weight: FontWeight::MEDIUM,
            focus_ring_width: 1.,
            focus_ring_offset: 1.,
        };
        if let Some(edit) = &self.metrics {
            edit(&mut metrics);
        }
        let mut colors = UnfoldAccordionColors {
            background: theme.surface,
            border: theme.border,
            title: theme.text_primary,
            subtitle: if section {
                theme.text_secondary
            } else {
                theme.text_muted
            },
            chevron: theme.text_secondary,
            chevron_hover: if section {
                theme.text_primary
            } else {
                theme.text_secondary
            },
            trigger_hover_background: if section {
                transparent_black()
            } else {
                theme.surface_raised
            },
            content_text: theme.text_secondary,
            focus_ring: theme.accent_ring,
        };
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        (metrics, colors)
    }
}

impl Styled for UnfoldAccordion {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

const SLIDE: Tween = Tween::new(0.28, Easing::CubicBezier(0.16, 1., 0.3, 1.));

/// `target` moved by `transition`, or `target` itself without `animated`.
fn moved(
    animated: bool,
    window: &mut Window,
    cx: &mut App,
    key: ElementId,
    target: f32,
    transition: impl Into<motion::Transition>,
) -> f32 {
    if animated {
        motion::animate(window, cx, key, target, transition)
    } else {
        target
    }
}

impl RenderOnce for UnfoldAccordion {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (metrics, colors) = self.resolved(&theme);
        let section = self.variant == UnfoldAccordionVariant::Section;
        let animated = self.animated;
        let clip_open_content = self.clip_open_content;
        let id = self.id.clone();
        let default_open = self.default_open.clone();
        let state = window.use_keyed_state(child_id(&id, "open"), cx, move |_, _| default_open);
        let open_ids = self.open_ids(state.read(cx));
        let controlled = self.open.is_some();
        let on_toggle = self.on_toggle.clone();
        let wide = window.viewport_size().width >= BREAKPOINT_SM;
        let allow_multiple = self.allow_multiple;

        let sections: Vec<AnyElement> = self
            .items
            .into_iter()
            .enumerate()
            .map(|(index, item)| {
                let open = open_ids.contains(&item.id);
                let target = if open { 1. } else { 0. };
                let half_turn = std::f32::consts::PI;
                let turn = moved(
                    animated,
                    window,
                    cx,
                    item_key(&id, "chevron", &item.id),
                    target * if section { half_turn / 2. } else { half_turn },
                    Spring::SNAPPY,
                );
                // `AnimatePresence initial={false}`: a section open at first does not unfold.
                let shown = moved(
                    animated,
                    window,
                    cx,
                    item_key(&id, "content", &item.id),
                    target,
                    Spring::GENTLE,
                );
                let slid = moved(animated, window, cx, item_key(&id, "slide", &item.id), target, SLIDE);
                let content = (open || shown > 0.001 || slid > 0.001).then(|| {
                    let body = div()
                        .relative()
                        .top(px(-4. * (1. - slid)))
                        .opacity(slid.clamp(0., 1.))
                        .px(px(metrics.content_padding_x))
                        .pb(px(metrics.content_padding_bottom))
                        // A section's content has its own look.
                        .when(!section, |body| {
                            body.map(|body| if wide { body.tw_text_sm() } else { body.tw_text_xs() })
                                .text_color(colors.content_text)
                                .line_height(relative(1.625))
                        })
                        .child(item.content);
                    let height_key = item_key(&id, "height", &item.id);
                    let mut fold = auto_height(window, cx, height_key.clone(), shown, body);
                    // Until the height is measured the box is 0 high, and the content would be drawn past it.
                    if !clip_open_content && open && shown > 0.999 && is_height_measured(window, cx, height_key) {
                        fold.style().overflow = Default::default();
                    }
                    fold.opacity(shown.clamp(0., 1.))
                });
                let toggle_open = {
                    let state = state.clone();
                    let item_id = item.id.clone();
                    let on_toggle = on_toggle.clone();
                    move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                        if !controlled {
                            state.update(cx, |open, cx| {
                                toggle(open, &item_id, allow_multiple);
                                cx.notify();
                            });
                        }
                        if let Some(on_toggle) = &on_toggle {
                            on_toggle(&item_id, window, cx);
                        }
                    }
                };
                let focus = match &item.focus_handle {
                    Some(handle) => handle.clone().tab_stop(true),
                    None => keyed_focus(window, cx, item_key(&id, "trigger-focus", &item.id), true),
                };
                let focus_visible = is_focus_visible(&focus, window, cx);
                let hover = Hover::colors(window, cx, item_key(&id, "hover", &item.id));
                let chevron = div().flex_none().child(
                    Icon::new(if section {
                        IconName::ChevronRight
                    } else {
                        IconName::ChevronDown
                    })
                    .size(px(metrics.chevron_size))
                    .color(hover.mix(colors.chevron, colors.chevron_hover))
                    .rotate(gpui::radians(turn)),
                );
                let (leading, trailing) = if section {
                    (Some(chevron.mt_0p5()), None)
                } else {
                    (None, Some(chevron.ml_2()))
                };
                div()
                    .flex()
                    .flex_col()
                    .when(index > 0 && !section, |item| {
                        item.border_t_1().border_color(colors.border)
                    })
                    .child(
                        div()
                            .id(item_key(&id, "trigger", &item.id))
                            .track_focus(&focus)
                            .relative()
                            .flex()
                            .map(|trigger| {
                                if section {
                                    trigger.items_start().gap_2()
                                } else {
                                    trigger.w_full().items_center().justify_between()
                                }
                            })
                            .m(px(metrics.trigger_margin))
                            .p(px(metrics.trigger_padding))
                            .rounded(metrics.trigger_radius)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.title)
                            .hover(|style| style.bg(colors.trigger_hover_background))
                            .cursor_pointer()
                            .on_hover(hover.listener())
                            .on_click(toggle_open)
                            .children(leading)
                            .child(div().min_w_0().child(div().tw_text_sm().child(item.title)).children(
                                item.subtitle.map(|subtitle| {
                                    div()
                                        .mt_0p5()
                                        .tw_text_xs()
                                        .font_weight(metrics.subtitle_weight)
                                        .text_color(colors.subtitle)
                                        .child(subtitle)
                                }),
                            ))
                            .children(trailing)
                            // `focus-ring`
                            .children(focus_rings(
                                focus_visible,
                                metrics.trigger_radius,
                                0.,
                                &[Ring::focus_ring(&theme)
                                    .sized(metrics.focus_ring_width, metrics.focus_ring_offset)
                                    .color(colors.focus_ring)],
                            )),
                    )
                    .children(content)
                    .into_any_element()
            })
            .collect();

        let mut root = div().id(id).w_full().flex().flex_col().when(!section, |root| {
            root.rounded(theme.rounded_xl())
                .border_1()
                .border_color(colors.border)
                .bg(colors.background)
                .overflow_hidden()
        });
        root.style().refine(&self.style);
        root.children(sections)
    }
}

#[cfg(test)]
mod tests {
    use super::{Theme, UnfoldAccordion, UnfoldAccordionVariant};

    #[test]
    fn the_callers_open_items_win_over_the_accordions_own() {
        let own = vec!["a".into()];
        assert_eq!(UnfoldAccordion::new("u").open_ids(&own), own);
        assert_eq!(UnfoldAccordion::new("u").open(["b"]).open_ids(&own), ["b"]);
        assert!(
            UnfoldAccordion::new("u")
                .open(Vec::<&str>::new())
                .open_ids(&own)
                .is_empty()
        );
    }

    #[test]
    fn sizes_and_colors_start_from_the_variant_and_take_the_callers() {
        let theme = Theme::dark();
        let (card, colors) = UnfoldAccordion::new("u").resolved(&theme);
        assert_eq!((card.trigger_padding, card.content_padding_x), (16., 16.));
        assert_eq!(colors.subtitle, theme.text_muted);
        let (section, _) = UnfoldAccordion::new("u")
            .variant(UnfoldAccordionVariant::Section)
            .metrics(|metrics| metrics.chevron_size = 14.)
            .resolved(&theme);
        assert_eq!((section.trigger_padding, section.trigger_margin), (6., -6.));
        assert_eq!(section.chevron_size, 14.);
    }

    #[test]
    fn a_subtitle_and_the_focus_ring_are_easyuis_until_changed() {
        let theme = crate::theme::Theme::dark();
        let drawn = |accordion: super::UnfoldAccordion| {
            let (metrics, _) = accordion.resolved(&theme);
            (
                metrics.subtitle_weight,
                metrics.focus_ring_width,
                metrics.focus_ring_offset,
            )
        };
        let plain = super::UnfoldAccordion::new("a");
        assert_eq!(drawn(plain), (gpui::FontWeight::MEDIUM, 1., 1.));
        let changed = super::UnfoldAccordion::new("a").metrics(|metrics| {
            metrics.subtitle_weight = gpui::FontWeight::NORMAL;
            metrics.focus_ring_width = 2.;
            metrics.focus_ring_offset = 0.;
        });
        assert_eq!(drawn(changed), (gpui::FontWeight::NORMAL, 2., 0.));
    }

    #[gpui::test]
    fn what_an_open_section_draws_past_its_box_is_cut_unless_told(cx: &mut gpui::TestAppContext) {
        use std::{cell::Cell, rc::Rc};

        use gpui::{
            Bounds, InteractiveElement, IntoElement, Modifiers, MouseButton, ParentElement, Pixels, Styled, canvas,
            div, point, px,
        };

        for clip in [true, false] {
            let at: Rc<Cell<Bounds<Pixels>>> = Rc::default();
            let pressed = Rc::new(Cell::new(false));
            let (_, mut cx) = cx.add_window_view({
                let (at, pressed) = (at.clone(), pressed.clone());
                move |_, _| crate::focus::Holder {
                    draw: Rc::new(move || {
                        let (at, pressed) = (at.clone(), pressed.clone());
                        let past = div()
                            .absolute()
                            .top(px(80.))
                            .left_0()
                            .w(px(50.))
                            .h(px(20.))
                            .on_mouse_down(MouseButton::Left, move |_, _, _| pressed.set(true));
                        let content = div()
                            .relative()
                            .h(px(20.))
                            .child(
                                canvas(move |bounds, _, _| at.set(bounds), |_, _, _, _| {})
                                    .absolute()
                                    .inset_0(),
                            )
                            .child(past);
                        super::UnfoldAccordion::new("u")
                            .variant(super::UnfoldAccordionVariant::Section)
                            .items([super::UnfoldAccordionItem::new("a", "A", content)])
                            .open(["a"])
                            .clip_open_content(clip)
                            .into_any_element()
                    }),
                    keys: Default::default(),
                }
            });
            let cx = &mut cx;
            // The content's height is measured in the first frame.
            for _ in 0..3 {
                cx.update(|window, _| window.refresh());
                cx.run_until_parked_with_frame();
            }
            let origin = at.get().origin;
            cx.simulate_mouse_down(
                point(origin.x + px(10.), origin.y + px(90.)),
                MouseButton::Left,
                Modifiers::default(),
            );
            assert_eq!(pressed.get(), !clip);
        }
    }

    #[gpui::test]
    fn an_unclipped_section_stays_clipped_until_its_height_is_measured(cx: &mut gpui::TestAppContext) {
        use std::{cell::RefCell, rc::Rc};

        use gpui::{IntoElement, ParentElement, Styled, canvas, div, px};

        // How high the box cutting the content is, at each frame the content is painted in.
        let cuts: Rc<RefCell<Vec<f32>>> = Rc::default();
        let (_, mut cx) = cx.add_window_view({
            let cuts = cuts.clone();
            move |_, _| crate::focus::Holder {
                draw: Rc::new(move || {
                    let cuts = cuts.clone();
                    let content = div().relative().h(px(20.)).child(
                        canvas(
                            |_, _, _| {},
                            move |_, _, window, _| {
                                cuts.borrow_mut()
                                    .push(f32::from(window.content_mask().bounds.size.height));
                            },
                        )
                        .absolute()
                        .inset_0(),
                    );
                    super::UnfoldAccordion::new("u")
                        .variant(super::UnfoldAccordionVariant::Section)
                        .items([super::UnfoldAccordionItem::new("a", "A", content)])
                        .open(["a"])
                        .animated(false)
                        .clip_open_content(false)
                        .into_any_element()
                }),
                keys: Default::default(),
            }
        });
        let cx = &mut cx;
        for _ in 0..3 {
            cx.update(|window, _| window.refresh());
            cx.run_until_parked_with_frame();
        }
        let cuts = cuts.borrow();
        assert_eq!(cuts.first(), Some(&0.));
        // Once it is measured, nothing near the content cuts it.
        assert!(cuts.last().is_some_and(|&height| height > 100.), "{cuts:?}");
    }
}
