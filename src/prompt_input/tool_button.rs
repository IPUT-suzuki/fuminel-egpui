//! The buttons of a composer's toolbar (EasyUI's `softBtn`): a gray ground and text that turn lighter under the
//! pointer, over 150ms. The attach button, the model picker's button and the remove button of a chip are this.
//!
//! [`PromptToolButton`] keeps nothing of the app's: the caller says whether it is disabled or lit (its list is open),
//! and what a click does. It can be left to its own focus handle, or the caller's ([`PromptToolButton::focus_handle`]),
//! or taken out of the Tab order ([`PromptToolButton::focusable`]); the keys that reach it go to
//! [`PromptToolButton::on_key_down`].

use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, FontWeight, HoverListenerMode, Hsla, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Pixels, RenderOnce, SharedString, StatefulInteractiveElement, Styled,
    Window, div, prelude::*, px,
};

use crate::focus::{self, accepts_click, is_focus_visible};
use crate::motion::{self, Tween};
use crate::pointer::Pointer;
use crate::pressable::{child_id, scaled};
use crate::tailwind::{NEUTRAL_100, NEUTRAL_400, NEUTRAL_500, NEUTRAL_900};
use crate::theme::ActiveTheme;

use super::{focus_rings, hex, tone};

/// The colors of a [`PromptToolButton`].
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct PromptToolButtonColors {
    /// The ground under the pointer, and while the button is lit.
    pub ground: Hsla,
    /// The text and icons at rest.
    pub ink: Hsla,
    /// The text and icons under the pointer, and while the button is lit.
    pub ink_active: Hsla,
    /// The ring of a focus a key moved to (`focusRing`: `ring-2`).
    pub ring: Hsla,
    /// The page's `:focus-visible` outline around that ring, which EasyUI's `outline-none` does not take away; `None`
    /// draws no outline.
    pub outline: Option<Hsla>,
}

/// The sizes of a [`PromptToolButton`].
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct PromptToolButtonMetrics {
    /// The height.
    pub height: Pixels,
    /// The width; none leaves it to what the button holds.
    pub width: Option<Pixels>,
    /// The corners; none is the theme's `rounded_xl`.
    pub radius: Option<Pixels>,
    /// The room before and after what the button holds.
    pub padding_left: Pixels,
    /// The room after it.
    pub padding_right: Pixels,
    /// The room between what the button holds.
    pub gap: Pixels,
    /// The text's size; none leaves it to what holds the button.
    pub text_size: Option<Pixels>,
    /// The text's weight; none leaves it to what holds the button.
    pub font_weight: Option<FontWeight>,
    /// The opacity of a button that is disabled.
    pub disabled_opacity: f32,
    /// How far the ground and the text change as the pointer comes and goes.
    pub transition: Tween,
    /// What the ground is drawn at while the button is pressed (`active:scale-[0.94]`), as a share of its size: its
    /// face shrinks about its center, and what it holds keeps its size (an icon is given [`PromptToolState::scale`]
    /// to shrink with it). None does not shrink.
    pub press_scale: Option<f32>,
}

/// What a [`PromptToolButton::content`] builds the button's content from.
#[derive(Clone, Copy, Debug)]
pub struct PromptToolState {
    /// The color of the text and icons now, between the rest and the active color.
    pub ink: Hsla,
    /// How far the button is pressed in: the share of its size its face is drawn at (1 when it does not shrink).
    pub scale: f32,
}

/// The names a window test finds a [`PromptToolButton`] by (GPUI's `debug_selector`). None has a name by default.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct PromptToolButtonSelectors {
    /// The button itself.
    pub button: Option<SharedString>,
}

type Edit<T> = Box<dyn Fn(&mut T)>;
type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
type KeyHandler = Rc<dyn Fn(&KeyDownEvent, &mut Window, &mut App) + 'static>;
type Content = Box<dyn FnOnce(&PromptToolState) -> Vec<AnyElement>>;

/// A button of the toolbar. See the [module](self).
#[derive(IntoElement)]
pub struct PromptToolButton {
    id: ElementId,
    children: Vec<AnyElement>,
    content: Option<Content>,
    disabled: bool,
    lit: bool,
    focusable: bool,
    focus: Option<FocusHandle>,
    on_click: Option<ClickHandler>,
    on_key_down: Option<KeyHandler>,
    colors: Option<Edit<PromptToolButtonColors>>,
    metrics: Option<Edit<PromptToolButtonMetrics>>,
    selectors: Option<Edit<PromptToolButtonSelectors>>,
}

impl PromptToolButton {
    /// A button `id` tells apart from the others.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            children: Vec::new(),
            content: None,
            disabled: false,
            lit: false,
            focusable: true,
            focus: None,
            on_click: None,
            on_key_down: None,
            colors: None,
            metrics: None,
            selectors: None,
        }
    }

    /// What the button holds, built from the color its text and icons have now ([`PromptToolState`]): an icon takes
    /// the color from here, as it does not take its text's. Drawn before the elements added with `child`.
    pub fn content(mut self, build: impl FnOnce(&PromptToolState) -> Vec<AnyElement> + 'static) -> Self {
        self.content = Some(Box::new(build));
        self
    }

    /// Whether the button is disabled: faint, out of the Tab order, and it takes no click.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Whether the button is lit, as it is while what it opens is open: in its colors under the pointer.
    pub fn lit(mut self, lit: bool) -> Self {
        self.lit = lit;
        self
    }

    /// Whether the Tab key reaches the button (`true`). With `false` it has no focus handle, and takes no focus ring.
    pub fn focusable(mut self, focusable: bool) -> Self {
        self.focusable = focusable;
        self
    }

    /// The focus handle of the button, kept by the caller (its own otherwise). The caller moves the focus with it, and
    /// asks it whether the button has the focus.
    pub fn focus_handle(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }

    /// Runs `handler` on a click. A click that a key made (Enter or Space) comes to it only while the button has the
    /// focus and a key moved it there ([`focus::accepts_click`]), so that the Enter that picked a row of a list, which
    /// comes up on the button, does not click it again. The caller may call [`focus::note_mouse_down`] where a press
    /// moves the focus.
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` for the keys that go down while the button has the focus: the arrows that open its list.
    pub fn on_key_down(mut self, handler: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_key_down = Some(Rc::new(handler));
        self
    }

    /// Changes the theme's colors of the button.
    pub fn colors(mut self, edit: impl Fn(&mut PromptToolButtonColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// Changes the sizes of the button.
    pub fn metrics(mut self, edit: impl Fn(&mut PromptToolButtonMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }

    /// Names the parts of the button for a window test.
    pub fn selectors(mut self, edit: impl Fn(&mut PromptToolButtonSelectors) + 'static) -> Self {
        self.selectors = Some(Box::new(edit));
        self
    }
}

impl ParentElement for PromptToolButton {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for PromptToolButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let mut colors = PromptToolButtonColors {
            ground: tone(dark, gpui::black().opacity(0.05), gpui::white().opacity(0.07)),
            ink: hex(NEUTRAL_500),
            ink_active: tone(dark, hex(NEUTRAL_900), hex(NEUTRAL_100)),
            ring: tone(dark, hex(NEUTRAL_400).opacity(0.7), gpui::white().opacity(0.4)),
            outline: Some(theme.indicator_active),
        };
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        let mut metrics = PromptToolButtonMetrics {
            height: px(36.),
            width: None,
            radius: None,
            padding_left: px(0.),
            padding_right: px(0.),
            gap: px(0.),
            text_size: None,
            font_weight: None,
            disabled_opacity: 0.4,
            transition: Tween::TAILWIND,
            press_scale: None,
        };
        if let Some(edit) = &self.metrics {
            edit(&mut metrics);
        }
        let mut selectors = PromptToolButtonSelectors::default();
        if let Some(edit) = &self.selectors {
            edit(&mut selectors);
        }
        let radius = metrics.radius.unwrap_or(theme.rounded_xl());
        let enabled = !self.disabled;
        let pointer = Pointer::of(window, cx, &self.id);
        let along = motion::animate(
            window,
            cx,
            child_id(&self.id, "ink"),
            if enabled && (self.lit || pointer.hovered) {
                1.
            } else {
                0.
            },
            metrics.transition,
        );
        let scale = match metrics.press_scale {
            Some(scale) => motion::animate(
                window,
                cx,
                child_id(&self.id, "press"),
                if enabled && pointer.pressed { scale } else { 1. },
                metrics.transition,
            ),
            None => 1.,
        };
        let ink = motion::mix_css(colors.ink, colors.ink_active, along);
        let ground = colors.ground.opacity(along);
        let handle = (self.focusable && enabled).then(|| {
            self.focus
                .clone()
                .unwrap_or_else(|| focus::keyed_focus(window, cx, child_id(&self.id, "focus"), true))
        });
        let state = PromptToolState { ink, scale };
        let content = self.content.map(|build| build(&state)).unwrap_or_default();

        let mut button = div()
            .id(self.id.clone())
            .relative()
            .flex_none()
            .flex()
            .h(metrics.height)
            .items_center()
            .gap(metrics.gap)
            .pl(metrics.padding_left)
            .pr(metrics.padding_right)
            .text_color(ink)
            .when_some(metrics.width, |button, width| button.w(width).justify_center())
            .when_some(metrics.text_size, |button, size| button.text_size(size))
            .when_some(metrics.font_weight, |button, weight| button.font_weight(weight));
        button = if metrics.press_scale.is_some() {
            // The face (ground) is drawn at the pressed scale, behind what the button holds.
            button
                .rounded(radius)
                .child(scaled(scale).rounded(radius * scale).bg(ground))
        } else {
            button.rounded(radius).bg(ground)
        };
        let button = button.children(content).children(self.children).when_some(
            handle.clone().filter(|handle| is_focus_visible(handle, window, cx)),
            |button, _| {
                let rings = focus_rings(radius, colors.ring, colors.outline);
                button.children(rings)
            },
        );
        let button = if let Some(selector) = selectors.button.clone() {
            let selector = selector.to_string();
            button.debug_selector(move || selector.clone())
        } else {
            button
        };
        if !enabled {
            return button.opacity(metrics.disabled_opacity).into_any_element();
        }
        // A browser's `:hover` does not wait for the pointer to move after a key.
        let button = pointer
            .track(button.cursor_pointer())
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent);
        let click = self.on_click;
        let keys = self.on_key_down;
        let button = match handle {
            Some(handle) => {
                let click_handle = handle.clone();
                button.track_focus(&handle).on_click(move |event, window, cx| {
                    if let Some(click) = click.as_ref().filter(|_| accepts_click(&click_handle, event, cx)) {
                        click(event, window, cx);
                    }
                })
            }
            None => button.on_click(move |event, window, cx| {
                if let Some(click) = &click {
                    click(event, window, cx);
                }
            }),
        };
        button
            .when_some(keys, |button, keys| {
                button.on_key_down(move |event, window, cx| keys(event, window, cx))
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{Modifiers, point, px};

    use super::*;
    use crate::focus::Holder;

    // A browser's `:hover` stays while a key goes down with the pointer still over the element.
    #[gpui::test]
    fn the_hover_stays_after_a_key_goes_down(cx: &mut gpui::TestAppContext) {
        let inks: Rc<RefCell<Vec<Hsla>>> = Default::default();
        let (_, mut cx) = cx.add_window_view({
            let inks = inks.clone();
            move |_, _| Holder {
                draw: Rc::new(move || {
                    let inks = inks.clone();
                    PromptToolButton::new("tool")
                        .colors(|c| {
                            c.ink = gpui::black();
                            c.ink_active = gpui::white();
                        })
                        .metrics(|m| m.transition = Tween::new(0.01, crate::motion::Easing::EASE_IN_OUT))
                        .content(move |state| {
                            inks.borrow_mut().push(state.ink);
                            vec![gpui::div().size(px(20.)).into_any_element()]
                        })
                        .into_any_element()
                }),
                keys: Default::default(),
            }
        });
        let cx = &mut cx;
        let settle = |cx: &mut gpui::VisualTestContext| {
            for _ in 0..4 {
                cx.update(|window, _| window.refresh());
                cx.run_until_parked_with_frame();
                cx.background_executor()
                    .advance_clock(std::time::Duration::from_millis(30));
            }
        };
        cx.simulate_mouse_move(point(px(500.), px(500.)), None, Modifiers::default());
        settle(cx);
        let rest = *inks.borrow().last().unwrap();
        cx.simulate_mouse_move(point(px(10.), px(10.)), None, Modifiers::default());
        settle(cx);
        let hovered = *inks.borrow().last().unwrap();
        assert_ne!(hovered, rest, "the pointer is over the button");
        cx.simulate_keystrokes("a");
        settle(cx);
        assert_eq!(
            *inks.borrow().last().unwrap(),
            hovered,
            "a key does not take the hover away"
        );
    }
}
