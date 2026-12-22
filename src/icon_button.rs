//! A button that shows only an icon: its label is a tooltip. It is not one of EasyUI's components; it was drawn for
//! Fuminel's writing screen.
//!
//! The area that takes the press is larger than the ground that lights up, so that a finger can hit it.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, ClickEvent, ElementId, Hsla, IntoElement, Pixels, RenderOnce, SharedString, Size, Window, div, prelude::*, px,
    size,
};

use crate::directional_tooltip::{DirectionalTooltip, TooltipSide};
use crate::focus::{accepts_click, focus_visible, is_focus_visible, keyed_focus};
use crate::icon::Icon;
use crate::overlay::child_id;
use crate::theme::ActiveTheme;

const RADIUS: Pixels = px(8.);
/// In a narrower window (a phone) the tooltip would cover the elements around the button, and a press shows it.
const TOOLTIP_WIDTH: Pixels = px(640.);

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The size of an [`IconButton`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum IconButtonSize {
    /// An 18px ground and a 12px icon, in an area of 24×30px: inside a tab.
    Sm,
    /// A 24px ground and a 14px icon, in an area of 28×32px: in a row of a list or a header.
    #[default]
    Md,
    /// A 28px ground and a 16px icon, in an area of 38×36px: in a rail or a toolbar.
    Lg,
}

impl IconButtonSize {
    /// The area that takes the press, the side of the ground, and the side of the icon.
    fn metrics(self) -> (Size<Pixels>, Pixels, Pixels) {
        match self {
            Self::Sm => (size(px(24.), px(30.)), px(18.), px(12.)),
            Self::Md => (size(px(28.), px(32.)), px(24.), px(14.)),
            Self::Lg => (size(px(38.), px(36.)), px(28.), px(16.)),
        }
    }
}

/// A button that shows only an icon.
#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    icon: Icon,
    label: SharedString,
    size: IconButtonSize,
    selected: bool,
    color: Option<Hsla>,
    tooltip_side: TooltipSide,
    on_click: Option<ClickHandler>,
}

impl IconButton {
    /// A button of `icon`, whose tooltip is `label`.
    pub fn new(id: impl Into<ElementId>, icon: Icon, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon,
            label: label.into(),
            size: IconButtonSize::default(),
            selected: false,
            color: None,
            tooltip_side: TooltipSide::Bottom,
            on_click: None,
        }
    }

    /// The size (`Md` by default).
    pub fn size(mut self, size: IconButtonSize) -> Self {
        self.size = size;
        self
    }

    /// Whether what the button opens is open: it keeps the ground of a hover.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// The icon's color, and the ground's at a tenth of it, for a button on a ground that is not the theme's.
    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = Some(color.into());
        self
    }

    /// The side the tooltip shows on (`Bottom` by default).
    pub fn tooltip_side(mut self, side: TooltipSide) -> Self {
        self.tooltip_side = side;
        self
    }

    /// Called when the button is clicked.
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for IconButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let focus = keyed_focus(window, cx, child_id(&self.id, "focus"), true);
        let focused = is_focus_visible(&focus, window, cx);
        let (area, face, icon) = self.size.metrics();
        let ground = self.color.map_or(theme.surface_hover, |color| color.opacity(0.1));
        let color = self.color.unwrap_or(if self.selected {
            theme.text_primary
        } else {
            theme.text_secondary
        });
        let group = SharedString::from(format!("{}/hover", self.id));
        let tooltip = DirectionalTooltip::new(child_id(&self.id, "tooltip"))
            .side(self.tooltip_side)
            .show_arrow(false)
            .delay_duration(Duration::from_millis(400))
            .content(self.label);
        let button = div()
            .id(self.id)
            .group(group.clone())
            .track_focus(&focus)
            .w(area.width)
            .h(area.height)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .when_some(self.on_click, |button, on_click| {
                button.on_click(move |event, window, cx| {
                    if accepts_click(&focus, event, cx) {
                        on_click(event, window, cx);
                    }
                })
            })
            .child(
                div()
                    .relative()
                    .size(face)
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(RADIUS)
                    .when(self.selected, |button| button.bg(ground))
                    .group_hover(group, |button| button.bg(ground))
                    .child(self.icon.size(icon).color(color))
                    .when(focused, |button| {
                        button.child(focus_visible(RADIUS, theme.indicator_active))
                    }),
            );
        if window.viewport_size().width < TOOLTIP_WIDTH {
            button.into_any_element()
        } else {
            tooltip.child(button).into_any_element()
        }
    }
}
