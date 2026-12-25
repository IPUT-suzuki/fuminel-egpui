//! The chips of the files attached to a composer: the row unfolds by its height as the first file comes and folds as
//! the last goes; each chip fades in (and, if asked, grows from a smaller size), fades out as it is removed, and the
//! chips after it glide to where they are laid out anew.
//!
//! [`PromptChips`] is given the chips as they are now ([`PromptChip`]); it remembers those that have just gone, to
//! draw them leaving. The chips of the first frame are drawn as they are, without fading in.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, FocusHandle, FontWeight, Hsla, ImageSource, IntoElement, ObjectFit, ParentElement,
    RenderOnce, SharedString, Styled, StyledImage, Window, div, img, prelude::*, px, relative,
};

use crate::focus::outline;
use crate::icon::{Icon, IconName};
use crate::layout::auto_height;
use crate::layout_motion::layout_motion;
use crate::motion::{self, Easing, Spring, Tween};
use crate::pressable::{child_id, scaled};
use crate::tailwind::{NEUTRAL_200, NEUTRAL_500, NEUTRAL_800};
use crate::theme::ActiveTheme;
use crate::truncate::TruncatedText;

use super::tool_button::PromptToolButton;
use super::{hex, tone};

type IconBuilder = Rc<dyn Fn(Hsla) -> AnyElement>;

/// A file attached, as a chip draws it.
#[derive(Clone)]
pub struct PromptChip {
    id: usize,
    name: SharedString,
    size: SharedString,
    thumbnail: Option<ImageSource>,
    icon: Option<IconBuilder>,
}

impl PromptChip {
    /// The chip `id` tells apart from the others, for the file `name`, with its `size` as it is written ("12 KB").
    pub fn new(id: usize, name: impl Into<SharedString>, size: impl Into<SharedString>) -> Self {
        Self {
            id,
            name: name.into(),
            size: size.into(),
            thumbnail: None,
            icon: None,
        }
    }

    /// A picture of the file, in the place of the icon, cut to cover it.
    pub fn thumbnail(mut self, image: impl Into<ImageSource>) -> Self {
        self.thumbnail = Some(image.into());
        self
    }

    /// The icon that shows what the file is, built from the color it is drawn in; the chip draws its own where there is
    /// none.
    pub fn icon(mut self, build: impl Fn(Hsla) -> AnyElement + 'static) -> Self {
        self.icon = Some(Rc::new(build));
        self
    }

    /// Its id.
    pub fn id(&self) -> usize {
        self.id
    }
}

/// The colors of [`PromptChips`].
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct PromptChipsColors {
    /// A chip's ground.
    pub background: Hsla,
    /// The ring round a chip (`ring-1`), outside it; none draws no ring.
    pub ring: Option<Hsla>,
    /// A border round a chip, inside it; none draws no border.
    pub border: Option<Hsla>,
    /// The ground of the picture's or icon's box.
    pub thumbnail_background: Hsla,
    /// The icon in that box.
    pub icon: Hsla,
    /// The file's name.
    pub name: Hsla,
    /// The file's size.
    pub size: Hsla,
}

/// The sizes and motions of [`PromptChips`].
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct PromptChipsMetrics {
    /// The height of a chip.
    pub height: f32,
    /// The chip's corners; none is the theme's `rounded_xl`.
    pub radius: Option<f32>,
    /// The room over and under what the chip holds, before it and after it.
    pub padding_y: f32,
    /// The room before what the chip holds.
    pub padding_left: f32,
    /// The room after what the chip holds.
    pub padding_right: f32,
    /// The room between what the chip holds.
    pub gap: f32,
    /// The picture's or icon's box: its size, and its corners (the theme's `rounded_lg` if none).
    pub thumbnail_size: f32,
    /// The corners of that box.
    pub thumbnail_radius: Option<f32>,
    /// The size of the icon in it.
    pub icon_size: f32,
    /// The widest the name is drawn.
    pub name_max_width: f32,
    /// The name's size and weight.
    pub name_size: f32,
    /// The name's weight.
    pub name_weight: FontWeight,
    /// The file size's text size.
    pub size_size: f32,
    /// The room between the chips, across and down.
    pub row_gap: f32,
    /// The room at the row's sides.
    pub row_padding_x: f32,
    /// The room under the row.
    pub row_padding_bottom: f32,
    /// The size a chip's face comes in from, as a share of its own: none fades it in at its size (what it holds does
    /// not change size either way).
    pub enter_scale: Option<f32>,
    /// The spring the chips glide to their new places by; none moves them at once.
    pub slide: Option<Spring>,
    /// The spring the row unfolds by.
    pub row_spring: Spring,
    /// The spring a chip fades in by.
    pub chip_spring: Spring,
    /// How a chip fades out.
    pub leave: Tween,
}

type Edit<T> = Box<dyn Fn(&mut T)>;
type RemoveHandler = Rc<dyn Fn(usize, &mut Window, &mut App) + 'static>;
type FocusFor = Rc<dyn Fn(usize) -> Option<FocusHandle>>;
type RemoveButton = Rc<dyn Fn(usize, PromptToolButton) -> PromptToolButton>;

/// What [`PromptChips`] remembers of the frame before: the chips shown, and those that are leaving.
#[derive(Default)]
struct Memory {
    shown: Vec<PromptChip>,
    leaving: Vec<PromptChip>,
    generation: u64,
    drawn: bool,
}

/// The row of chips. See the [module](self).
#[derive(IntoElement)]
pub struct PromptChips {
    id: ElementId,
    chips: Vec<PromptChip>,
    on_remove: Option<RemoveHandler>,
    focusable: bool,
    focus: Option<FocusFor>,
    remove_button: Option<RemoveButton>,
    remove_icon: Option<Rc<dyn Fn(Hsla, f32) -> AnyElement>>,
    colors: Option<Edit<PromptChipsColors>>,
    metrics: Option<Edit<PromptChipsMetrics>>,
    selectors: Option<Edit<PromptChipsSelectors>>,
}

/// The names a window test finds the parts of a [`PromptChips`] row by (GPUI's `debug_selector`). None has a name by
/// default.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct PromptChipsSelectors {
    /// The chips, named `<chip>-<id>` (the chip with the id 3 is `<chip>-3`).
    pub chip: Option<SharedString>,
}

impl PromptChips {
    /// The row `id` tells apart from the others, with the chips as they are now.
    pub fn new(id: impl Into<ElementId>, chips: impl IntoIterator<Item = PromptChip>) -> Self {
        Self {
            id: id.into(),
            chips: chips.into_iter().collect(),
            on_remove: None,
            focusable: true,
            focus: None,
            remove_button: None,
            remove_icon: None,
            colors: None,
            metrics: None,
            selectors: None,
        }
    }

    /// Names the chips for a window test.
    pub fn selectors(mut self, edit: impl Fn(&mut PromptChipsSelectors) + 'static) -> Self {
        self.selectors = Some(Box::new(edit));
        self
    }

    /// Runs `handler` with the id of the chip whose remove button is clicked.
    pub fn on_remove(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_remove = Some(Rc::new(handler));
        self
    }

    /// Whether the Tab key reaches the remove buttons (`true`).
    pub fn focusable(mut self, focusable: bool) -> Self {
        self.focusable = focusable;
        self
    }

    /// The focus handle of the remove button of the chip with the id it is given, kept by the caller.
    pub fn focus_handles(mut self, handles: impl Fn(usize) -> Option<FocusHandle> + 'static) -> Self {
        self.focus = Some(Rc::new(handles));
        self
    }

    /// Changes the remove button of the chip with the id given (its colors, sizes, selectors and the keys it takes).
    pub fn remove_button(mut self, edit: impl Fn(usize, PromptToolButton) -> PromptToolButton + 'static) -> Self {
        self.remove_button = Some(Rc::new(edit));
        self
    }

    /// The cross of the remove button, built from its color and the share of its size the button is drawn at while it is
    /// pressed (see [`crate::PromptToolState`]). The default is the `X` icon of 14px.
    pub fn remove_icon(mut self, build: impl Fn(Hsla, f32) -> AnyElement + 'static) -> Self {
        self.remove_icon = Some(Rc::new(build));
        self
    }

    /// Changes the theme's colors of the chips.
    pub fn colors(mut self, edit: impl Fn(&mut PromptChipsColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// Changes the sizes and motions of the chips.
    pub fn metrics(mut self, edit: impl Fn(&mut PromptChipsMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }
}

impl RenderOnce for PromptChips {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let mut colors = PromptChipsColors {
            background: tone(dark, gpui::black().opacity(0.04), gpui::white().opacity(0.05)),
            ring: Some(tone(dark, gpui::black().opacity(0.05), gpui::white().opacity(0.06))),
            border: None,
            thumbnail_background: tone(dark, gpui::white(), gpui::white().opacity(0.07)),
            icon: hex(NEUTRAL_500),
            name: tone(dark, hex(NEUTRAL_800), hex(NEUTRAL_200)),
            size: hex(NEUTRAL_500),
        };
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        let mut metrics = PromptChipsMetrics {
            height: 48.,
            radius: None,
            padding_y: 6.,
            padding_left: 6.,
            padding_right: 4.,
            gap: 10.,
            thumbnail_size: 36.,
            thumbnail_radius: None,
            icon_size: 18.,
            name_max_width: 168.,
            name_size: 12.5,
            name_weight: FontWeight::MEDIUM,
            size_size: 11.5,
            row_gap: 8.,
            row_padding_x: 4.,
            row_padding_bottom: 4.,
            enter_scale: None,
            slide: None,
            row_spring: Spring::from_duration(0.35, 0.),
            chip_spring: Spring::from_duration(0.3, 0.1),
            leave: Tween::new(0.14, Easing::EASE_IN_OUT),
        };
        if let Some(edit) = &self.metrics {
            edit(&mut metrics);
        }
        let mut selectors = PromptChipsSelectors::default();
        if let Some(edit) = &self.selectors {
            edit(&mut selectors);
        }

        let memory = window.use_keyed_state(child_id(&self.id, "memory"), cx, |_, _| Memory::default());
        let row = motion::presence(
            window,
            cx,
            child_id(&self.id, "row"),
            !self.chips.is_empty(),
            metrics.row_spring,
        );
        let Some(row) = row else {
            memory.update(cx, |memory, _| {
                memory.leaving.clear();
                memory.shown = Vec::new();
                memory.drawn = true;
            });
            return div().into_any_element();
        };

        // What was shown the frame before and is not now is leaving; what comes back stops leaving.
        let (entering_ids, leaving, generation) = memory.update(cx, |memory, _| {
            let first = !memory.drawn;
            let was_empty = memory.shown.is_empty();
            let now: Vec<usize> = self.chips.iter().map(PromptChip::id).collect();
            let before: Vec<usize> = memory.shown.iter().map(PromptChip::id).collect();
            for chip in &memory.shown {
                if !now.contains(&chip.id) && !memory.leaving.iter().any(|leaving| leaving.id == chip.id) {
                    memory.leaving.push(chip.clone());
                }
            }
            memory.leaving.retain(|leaving| !now.contains(&leaving.id));
            if now != before {
                memory.generation += 1;
            }
            let entering: Vec<usize> = if first || was_empty {
                Vec::new()
            } else {
                now.iter().copied().filter(|id| !before.contains(id)).collect()
            };
            memory.shown = self.chips.clone();
            memory.drawn = true;
            (entering, memory.leaving.clone(), memory.generation)
        });

        let mut shown: Vec<(PromptChip, bool)> = self.chips.iter().cloned().map(|chip| (chip, true)).collect();
        shown.extend(leaving.into_iter().map(|chip| (chip, false)));
        shown.sort_by_key(|(chip, _)| chip.id);
        let row_open = !self.chips.is_empty();
        let mut gone = Vec::new();
        let mut chips: Vec<AnyElement> = Vec::new();
        for (chip, present) in shown {
            let key = child_id(&self.id, "chip");
            let key = ElementId::NamedChild(std::sync::Arc::new(key), format!("{}", chip.id).into());
            let entering = entering_ids.contains(&chip.id);
            let shown_now = if present {
                motion::animate_from(window, cx, key, if entering { 0. } else { 1. }, 1., metrics.chip_spring)
            } else {
                motion::animate(window, cx, key, 0., metrics.leave)
            };
            // A chip that has left stays while the whole row folds, so the row keeps its height.
            if !present && shown_now <= 0. && row_open {
                gone.push(chip.id);
                continue;
            }
            let element = self.chip(&chip, shown_now, &colors, &metrics, &selectors, &theme, window, cx);
            chips.push(match metrics.slide {
                Some(spring) => layout_motion(
                    ElementId::NamedChild(
                        std::sync::Arc::new(child_id(&self.id, "slide")),
                        format!("{}", chip.id).into(),
                    ),
                    spring,
                    generation,
                    element,
                )
                .into_any_element(),
                None => element,
            });
        }
        if !gone.is_empty() {
            memory.update(cx, |memory, _| memory.leaving.retain(|chip| !gone.contains(&chip.id)));
        }
        let content = div()
            .flex()
            .flex_wrap()
            .gap(px(metrics.row_gap))
            .px(px(metrics.row_padding_x))
            .pb(px(metrics.row_padding_bottom))
            .children(chips);
        auto_height(window, cx, child_id(&self.id, "height"), row, content)
            .opacity(row.clamp(0., 1.))
            .into_any_element()
    }
}

impl PromptChips {
    #[allow(clippy::too_many_arguments)]
    fn chip(
        &self,
        chip: &PromptChip,
        shown: f32,
        colors: &PromptChipsColors,
        metrics: &PromptChipsMetrics,
        selectors: &PromptChipsSelectors,
        theme: &crate::theme::Theme,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let radius = px(metrics.radius.unwrap_or_else(|| f32::from(theme.rounded_xl())));
        let thumb_radius = px(metrics
            .thumbnail_radius
            .unwrap_or_else(|| f32::from(theme.rounded_lg())));
        let icon_color = colors.icon;
        let icon_size = metrics.icon_size;
        let thumbnail = div()
            .size(px(metrics.thumbnail_size))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .rounded(thumb_radius)
            .bg(colors.thumbnail_background)
            .map(|thumb| match (&chip.thumbnail, &chip.icon) {
                (Some(image), _) => thumb.child(img(image.clone()).size_full().object_fit(ObjectFit::Cover)),
                (None, Some(icon)) => thumb.child((**icon)(icon_color)),
                (None, None) => thumb.child(Icon::new(IconName::File).size(px(icon_size)).color(icon_color)),
            });
        let id = chip.id;
        let on_remove = self.on_remove.clone();
        let remove_icon = self.remove_icon.clone();
        let handle = self.focus.as_ref().and_then(|focus| focus(id));
        let mut remove = PromptToolButton::new(ElementId::NamedChild(
            std::sync::Arc::new(child_id(&self.id, "remove")),
            format!("{id}").into(),
        ))
        .focusable(self.focusable)
        .on_click(move |_, window, cx| {
            if let Some(handler) = &on_remove {
                handler(id, window, cx);
            }
        })
        .metrics(move |m| {
            m.height = px(32.);
            m.width = Some(px(32.));
            m.radius = Some(thumb_radius);
        })
        .content(move |state| match remove_icon {
            Some(build) => vec![build(state.ink, state.scale)],
            None => vec![
                Icon::new(IconName::X)
                    .size(px(14.))
                    .stroke_width(2.)
                    .color(state.ink)
                    .into_any_element(),
            ],
        });
        if let Some(handle) = &handle {
            remove = remove.focus_handle(handle);
        }
        if let Some(edit) = &self.remove_button {
            remove = edit(id, remove);
        }
        let scale = match metrics.enter_scale {
            Some(from) => from + (1. - from) * shown.clamp(0., 1.),
            None => 1.,
        };
        let name = div()
            .max_w(px(metrics.name_max_width))
            .truncate()
            .text_size(px(metrics.name_size))
            .font_weight(metrics.name_weight)
            .text_color(colors.name)
            .child(TruncatedText::new(chip.name.clone()));
        let mut face = div();
        if metrics.enter_scale.is_some() {
            face = scaled(scale).rounded(radius * scale).bg(colors.background);
            if let Some(border) = colors.border {
                face = face.border_1().border_color(border);
            }
        }
        let _ = (window, cx);
        // A CSS border takes room from the padding's inside, as a face drawn behind the chip does not: add it there.
        let border = if metrics.enter_scale.is_some() && colors.border.is_some() {
            1.
        } else {
            0.
        };
        let mut chip_box = div();
        if let Some(prefix) = selectors.chip.clone() {
            let name = format!("{prefix}-{id}");
            chip_box = chip_box.debug_selector(move || name.clone());
        }
        chip_box
            .relative()
            .flex()
            .h(px(metrics.height))
            .max_w_full()
            .items_center()
            .gap(px(metrics.gap))
            .rounded(radius)
            .py(px(metrics.padding_y + border))
            .pl(px(metrics.padding_left + border))
            .pr(px(metrics.padding_right + border))
            .opacity(shown.clamp(0., 1.))
            .map(|chip| {
                if metrics.enter_scale.is_some() {
                    chip.child(face)
                } else {
                    let chip = chip.bg(colors.background);
                    match colors.border {
                        Some(border) => chip.border_1().border_color(border),
                        None => chip,
                    }
                }
            })
            .child(thumbnail)
            .child(
                div().min_w_0().pr_1().line_height(relative(1.25)).child(name).child(
                    div()
                        .text_size(px(metrics.size_size))
                        .text_color(colors.size)
                        .child(chip.size.clone()),
                ),
            )
            .child(remove)
            .children(colors.ring.map(|ring| outline(radius, 1., 0., ring)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::focus::Holder;

    fn width_of(border: bool, scale: Option<f32>, cx: &mut gpui::TestAppContext) -> f32 {
        let (_, mut cx) = cx.add_window_view(move |_, _| Holder {
            draw: Rc::new(move || {
                PromptChips::new("chips", [PromptChip::new(1, "notes.txt", "1.5 KB")])
                    .colors(move |c| {
                        c.ring = None;
                        c.border = border.then(gpui::white);
                    })
                    .metrics(move |m| m.enter_scale = scale)
                    .selectors(|s| s.chip = Some("chip".into()))
                    .into_any_element()
            }),
            keys: Default::default(),
        });
        let cx = &mut cx;
        for _ in 0..6 {
            cx.update(|window, _| window.refresh());
            cx.run_until_parked_with_frame();
            cx.background_executor()
                .advance_clock(std::time::Duration::from_millis(100));
        }
        f32::from(cx.debug_bounds("chip-1").expect("the chip is drawn").size.width)
    }

    // A CSS border takes 1px from each side of the chip's padding; a border on the face behind it takes the same.
    #[gpui::test]
    fn a_border_on_the_face_widens_the_chip_as_a_css_border_does(cx: &mut gpui::TestAppContext) {
        let plain = width_of(false, Some(0.9), cx);
        let faced = width_of(true, Some(0.9), cx);
        let bordered = width_of(true, None, cx);
        assert_eq!(faced, plain + 2.);
        assert_eq!(bordered, faced);
    }
}
