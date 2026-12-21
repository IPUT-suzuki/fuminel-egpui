//! EasyUI's Model Picker (<https://easyui.site/components/model-picker>): a trigger that opens the list of AI models,
//! as a popover that flips up or down on a desktop window and as a bottom sheet on a narrow one. The list can be
//! searched (on its own when there are more than six models), groups the models by provider, shows their tags, speed
//! and intelligence, locks models with a reason, and moves a highlight between the rows as the keys or the pointer
//! move.
//!
//! It is a view, as it keeps the focus and its search field is a [`TextInput`]:
//!
//! ```no_run
//! use egpui::model_picker::{AIModel, ModelPicker};
//! use gpui::{Context, Entity, Window, prelude::*};
//!
//! struct Composer {
//!     picker: Entity<ModelPicker>,
//! }
//!
//! impl Composer {
//!     fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
//!         let picker = cx.new(|cx| {
//!             ModelPicker::new(window, cx)
//!                 .models([
//!                     AIModel::new("fast", "Fast").speed(5).intelligence(2),
//!                     AIModel::new("smart", "Smart").speed(3).intelligence(5),
//!                 ])
//!                 .on_change(|id, _, _, _| println!("{id}"))
//!         });
//!         Self { picker }
//!     }
//! }
//! # impl Render for Composer {
//! #     fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { self.picker.clone() }
//! # }
//! ```
//!
//! # EasyUI との違い
//!
//! - [`ModelPicker::on_change`] runs after the picker's own update, so it may call [`ModelPicker::set_value`].
//! - `transform: scale` is left out: the popover only fades and moves (`scale` 0.97 and 0.98), and the trigger does
//!   not shrink while pressed (`active:scale-[0.985]`).
//! - `filter: blur(4px)` of the trigger's name as it changes, and the sheet's `backdrop-blur-[2px]`, are left out.
//! - The mark's gradient mixes the provider's color with white in sRGB, where EasyUI's `color-mix` mixes in oklch;
//!   its `inset` shadow is a 1px line along the top.
//! - The sheet is dragged by the mouse on its handle (a browser's `pointerdown` takes touch too).
//! - The page does not stop scrolling while the sheet is open: GPUI has no page to lock.
//! - `letter-spacing` (`tracking-*`) is a [`TrackedText`](crate::text::TrackedText): GPUI's text has none.
//! - A button that a key moved the focus to shows `focusRing`'s ring and, around it, the page's `:focus-visible`
//!   outline, which EasyUI's `outline-none` does not take away; so do the search field whenever it has the focus, and
//!   the list (without a search field) when a key opened it.
//! - GPUI clicks a focused button when Enter comes up, where a browser clicks on its press: Enter opens the list from
//!   the trigger on its release.
//! - The `role`, `aria-*` and `id` attributes, the `announce` region for screen readers and `className` are left out;
//!   the reduced-motion settings are not read.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use web_time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, ElementId, Entity, FocusHandle, FontWeight, Hsla, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, Pixels, Point, Render, ScrollHandle, SharedString,
    Styled, Subscription, Task, Window, div, linear_color_stop, linear_gradient, prelude::*, px, relative, rgb,
};

use crate::focus::{self, accepts_click, focus_visible, is_focus_visible, outline};
use crate::icon::{Icon, IconName};
use crate::layout;
use crate::motion::{self, Easing, Spring, Tween};
use crate::overlay::{SpringValue, overlay, trap_tab};
use crate::path_icon::PathIcon;
use crate::scrollbar::{self, Scrollbar};
use crate::tailwind::{
    BREAKPOINT_SM, NEUTRAL_100, NEUTRAL_200, NEUTRAL_300, NEUTRAL_400, NEUTRAL_500, NEUTRAL_600, NEUTRAL_700,
    NEUTRAL_900,
};
use crate::text::TrackedText;
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{ActiveTheme, shadow};
use crate::truncate::TruncatedText;
use {crate::pointer, crate::tailwind::TailwindShadow};

/// `EASE_OUT`: `[0.23, 1, 0.32, 1]`.
const EASE_OUT: Easing = Easing::CubicBezier(0.23, 1., 0.32, 1.);

/// The providers' mark colors, picked by a hash of the provider's name.
const MARKS: [u32; 6] = [0x6d7cff, 0x34d1bf, 0xffb44c, 0xff6b8b, 0xa78bfa, 0x5ac8fa];

/// The component's own icons (`P`), drawn with round caps and joins.
const CHECK: &[&str] = &["M5 12.5l4.5 4.5L19 7.5"];
const SEARCH: &[&str] = &["M16 16l4 4M10.5 17a6.5 6.5 0 1 1 0-13 6.5 6.5 0 0 1 0 13Z"];
const LOCK: &[&str] = &["M7 11V8a5 5 0 0 1 10 0v3M6 11h12v9H6Z"];

// Monochrome brand marks from Lobe Icons: https://github.com/lobehub/lobe-icons
// Copyright (c) 2023 LobeHub — MIT License.
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.
const CLAUDE_MARK: &[&str] = &[
    "M4.709 15.955l4.72-2.647.08-.23-.08-.128H9.2l-.79-.048-2.698-.073-2.339-.097-2.266-.122-.571-.121L0 11.784l.055-.352.48-.321.686.06 1.52.103 2.278.158 1.652.097 2.449.255h.389l.055-.157-.134-.098-.103-.097-2.358-1.596-2.552-1.688-1.336-.972-.724-.491-.364-.462-.158-1.008.656-.722.881.06.225.061.893.686 1.908 1.476 2.491 1.833.365.304.145-.103.019-.073-.164-.274-1.355-2.446-1.446-2.49-.644-1.032-.17-.619a2.97 2.97 0 01-.104-.729L6.283.134 6.696 0l.996.134.42.364.62 1.414 1.002 2.229 1.555 3.03.456.898.243.832.091.255h.158V9.01l.128-1.706.237-2.095.23-2.695.08-.76.376-.91.747-.492.584.28.48.685-.067.444-.286 1.851-.559 2.903-.364 1.942h.212l.243-.242.985-1.306 1.652-2.064.73-.82.85-.904.547-.431h1.033l.76 1.129-.34 1.166-1.064 1.347-.881 1.142-1.264 1.7-.79 1.36.073.11.188-.02 2.856-.606 1.543-.28 1.841-.315.833.388.091.395-.328.807-1.969.486-2.309.462-3.439.813-.042.03.049.061 1.549.146.662.036h1.622l3.02.225.79.522.474.638-.079.485-1.215.62-1.64-.389-3.829-.91-1.312-.329h-.182v.11l1.093 1.068 2.006 1.81 2.509 2.33.127.578-.322.455-.34-.049-2.205-1.657-.851-.747-1.926-1.62h-.128v.17l.444.649 2.345 3.521.122 1.08-.17.353-.608.213-.668-.122-1.374-1.925-1.415-2.167-1.143-1.943-.14.08-.674 7.254-.316.37-.729.28-.607-.461-.322-.747.322-1.476.389-1.924.315-1.53.286-1.9.17-.632-.012-.042-.14.018-1.434 1.967-2.18 2.945-1.726 1.845-.414.164-.717-.37.067-.662.401-.589 2.388-3.036 1.44-1.882.93-1.086-.006-.158h-.055L4.132 18.56l-1.13.146-.487-.456.061-.746.231-.243 1.908-1.312-.006.006z",
];
const GEMINI_MARK: &[&str] = &[
    "M20.616 10.835a14.147 14.147 0 01-4.45-3.001 14.111 14.111 0 01-3.678-6.452.503.503 0 00-.975 0 14.134 14.134 0 01-3.679 6.452 14.155 14.155 0 01-4.45 3.001c-.65.28-1.318.505-2.002.678a.502.502 0 000 .975c.684.172 1.35.397 2.002.677a14.147 14.147 0 014.45 3.001 14.112 14.112 0 013.679 6.453.502.502 0 00.975 0c.172-.685.397-1.351.677-2.003a14.145 14.145 0 013.001-4.45 14.113 14.113 0 016.453-3.678.503.503 0 000-.975 13.245 13.245 0 01-2.003-.678z",
];
const OPENAI_MARK: &[&str] = &[
    "M9.205 8.658v-2.26c0-.19.072-.333.238-.428l4.543-2.616c.619-.357 1.356-.523 2.117-.523 2.854 0 4.662 2.212 4.662 4.566 0 .167 0 .357-.024.547l-4.71-2.759a.797.797 0 00-.856 0l-5.97 3.473zm10.609 8.8V12.06c0-.333-.143-.57-.429-.737l-5.97-3.473 1.95-1.118a.433.433 0 01.476 0l4.543 2.617c1.309.76 2.189 2.378 2.189 3.948 0 1.808-1.07 3.473-2.76 4.163zM7.802 12.703l-1.95-1.142c-.167-.095-.239-.238-.239-.428V5.899c0-2.545 1.95-4.472 4.591-4.472 1 0 1.927.333 2.712.928L8.23 5.067c-.285.166-.428.404-.428.737v6.898zM12 15.128l-2.795-1.57v-3.33L12 8.658l2.795 1.57v3.33L12 15.128zm1.796 7.23c-1 0-1.927-.332-2.712-.927l4.686-2.712c.285-.166.428-.404.428-.737v-6.898l1.974 1.142c.167.095.238.238.238.428v5.233c0 2.545-1.974 4.472-4.614 4.472zm-5.637-5.303l-4.544-2.617c-1.308-.761-2.188-2.378-2.188-3.948A4.482 4.482 0 014.21 6.327v5.423c0 .333.143.571.428.738l5.947 3.449-1.95 1.118a.432.432 0 01-.476 0zm-.262 3.9c-2.688 0-4.662-2.021-4.662-4.519 0-.19.024-.38.047-.57l4.686 2.71c.286.167.571.167.856 0l5.97-3.448v2.26c0 .19-.07.333-.237.428l-4.543 2.616c-.619.357-1.356.523-2.117.523zm5.899 2.83a5.947 5.947 0 005.827-4.756C22.287 18.339 24 15.84 24 13.296c0-1.665-.713-3.282-1.998-4.448.119-.5.19-.999.19-1.498 0-3.401-2.759-5.947-5.946-5.947-.642 0-1.26.095-1.88.31A5.962 5.962 0 0010.205 0a5.947 5.947 0 00-5.827 4.757C1.713 5.447 0 7.945 0 10.49c0 1.666.713 3.283 1.998 4.448-.119.5-.19 1-.19 1.499 0 3.401 2.759 5.946 5.946 5.946.642 0 1.26-.095 1.88-.309a5.96 5.96 0 004.162 1.713z",
];

type ElementBuilder = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement + 'static>;
type ChangeHandler = Rc<dyn Fn(&SharedString, &AIModel, &mut Window, &mut App) + 'static>;

/// `markColor`: a color of [`MARKS`], by a hash of `name`'s UTF-16 units.
fn mark_color(name: &str) -> u32 {
    let hash = name
        .encode_utf16()
        .fold(0u32, |hash, unit| hash.wrapping_mul(31).wrapping_add(u32::from(unit)));
    MARKS[hash as usize % MARKS.len()]
}

/// One of the brand marks the demo's models show (`ModelBrandGlyph`).
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelBrand {
    /// Claude's mark.
    Claude,
    /// Gemini's mark.
    Gemini,
    /// OpenAI's mark.
    OpenAI,
}

impl ModelBrand {
    fn paths(self) -> &'static [&'static str] {
        match self {
            Self::Claude => CLAUDE_MARK,
            Self::Gemini => GEMINI_MARK,
            Self::OpenAI => OPENAI_MARK,
        }
    }
}

#[derive(Clone)]
enum ModelIcon {
    Brand(ModelBrand),
    Element(ElementBuilder),
}

/// A model to pick (EasyUI's `AIModel`).
#[derive(Clone)]
pub struct AIModel {
    id: SharedString,
    name: SharedString,
    provider: Option<SharedString>,
    description: Option<SharedString>,
    tags: Vec<SharedString>,
    context: Option<SharedString>,
    speed: Option<u8>,
    intelligence: Option<u8>,
    disabled: bool,
    disabled_reason: Option<SharedString>,
    icon: Option<ModelIcon>,
}

impl AIModel {
    /// The model `name`, told apart by `id`.
    pub fn new(id: impl Into<SharedString>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            provider: None,
            description: None,
            tags: Vec::new(),
            context: None,
            speed: None,
            intelligence: None,
            disabled: false,
            disabled_reason: None,
            icon: None,
        }
    }

    /// The provider, which the list groups by and the mark is colored by.
    pub fn provider(mut self, provider: impl Into<SharedString>) -> Self {
        self.provider = Some(provider.into());
        self
    }

    /// A line under the name.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Small pills after the name: the first two show.
    pub fn tags(mut self, tags: impl IntoIterator<Item = impl Into<SharedString>>) -> Self {
        self.tags = tags.into_iter().map(Into::into).collect();
        self
    }

    /// The context size, as `200K context`.
    pub fn context(mut self, context: impl Into<SharedString>) -> Self {
        self.context = Some(context.into());
        self
    }

    /// The speed, 1 to 5, as blocks.
    pub fn speed(mut self, speed: u8) -> Self {
        self.speed = Some(speed.clamp(1, 5));
        self
    }

    /// The intelligence, 1 to 5, as blocks.
    pub fn intelligence(mut self, intelligence: u8) -> Self {
        self.intelligence = Some(intelligence.clamp(1, 5));
        self
    }

    /// Whether it is locked: shown, but not picked.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// What a locked model's badge reads (`Locked`).
    pub fn disabled_reason(mut self, reason: impl Into<SharedString>) -> Self {
        self.disabled_reason = Some(reason.into());
        self
    }

    /// A brand mark in place of the colored mark.
    pub fn brand(mut self, brand: ModelBrand) -> Self {
        self.icon = Some(ModelIcon::Brand(brand));
        self
    }

    /// An element in place of the colored mark, built each frame.
    pub fn icon(mut self, build: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.icon = Some(ModelIcon::Element(Rc::new(build)));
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

    /// Whether the search finds it: `query` (in lower case) in its name, provider, description, id or tags.
    fn matches(&self, query: &str) -> bool {
        [
            Some(&self.name),
            self.provider.as_ref(),
            self.description.as_ref(),
            Some(&self.id),
        ]
        .into_iter()
        .flatten()
        .chain(&self.tags)
        .any(|text| text.to_lowercase().contains(query))
    }
}

/// The demo's models (`DEMO_MODELS`).
pub fn demo_models() -> Vec<AIModel> {
    let model = |id: &'static str, name: &'static str, description: &'static str, speed, intelligence, brand| {
        AIModel::new(id, name)
            .description(description)
            .speed(speed)
            .intelligence(intelligence)
            .brand(brand)
    };
    vec![
        model(
            "claude",
            "Claude",
            "High intelligence · balanced speed",
            3,
            5,
            ModelBrand::Claude,
        ),
        model(
            "claude-haiku",
            "Claude Haiku",
            "Lower intelligence · faster",
            5,
            2,
            ModelBrand::Claude,
        ),
        model(
            "gemini-pro",
            "Gemini Pro",
            "High intelligence · balanced speed",
            4,
            5,
            ModelBrand::Gemini,
        ),
        model(
            "gemini-flash",
            "Gemini Flash",
            "Lower intelligence · faster",
            5,
            3,
            ModelBrand::Gemini,
        ),
        model(
            "gpt",
            "GPT",
            "High intelligence · balanced speed",
            3,
            5,
            ModelBrand::OpenAI,
        ),
        model(
            "gpt-mini",
            "GPT Mini",
            "Lower intelligence · faster",
            5,
            2,
            ModelBrand::OpenAI,
        ),
    ]
}

/// The trigger's look (`variant`).
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModelPickerVariant {
    /// A compact chip, for a chat composer (`pill`).
    #[default]
    Pill,
    /// Full width under a label, as a select (`field`).
    Field,
}

/// Models of one provider, under its name when any model has a provider.
struct Group {
    name: Option<SharedString>,
    items: Vec<AIModel>,
}

/// The models `query` finds, grouped by provider in the order the providers first come.
fn groups(models: &[AIModel], query: &str) -> Vec<Group> {
    let query = query.trim().to_lowercase();
    let mut order: Vec<SharedString> = Vec::new();
    let mut map: HashMap<SharedString, Vec<AIModel>> = HashMap::new();
    for model in models.iter().filter(|model| query.is_empty() || model.matches(&query)) {
        let provider = model.provider.clone().unwrap_or_default();
        if !map.contains_key(&provider) {
            order.push(provider.clone());
        }
        map.entry(provider).or_default().push(model.clone());
    }
    let named = order.iter().any(|provider| !provider.is_empty());
    order
        .into_iter()
        .map(|provider| Group {
            name: named.then(|| {
                if provider.is_empty() {
                    "Other".into()
                } else {
                    provider.clone()
                }
            }),
            items: map.remove(&provider).unwrap_or_default(),
        })
        .collect()
}

/// A drag of the sheet by its handle.
struct Drag {
    start: f32,
    /// The pointer's last moves, for its speed when let go.
    moves: Vec<(Instant, f32)>,
}

impl Drag {
    fn offset(&self) -> f32 {
        self.moves.last().map_or(0., |(_, y)| y - self.start)
    }

    /// The pointer's speed down (px a second) over its last 100ms, as framer-motion's `info.velocity`.
    fn velocity(&self) -> f32 {
        let Some(&(last_at, last_y)) = self.moves.last() else {
            return 0.;
        };
        let since = self
            .moves
            .iter()
            .find(|(at, _)| last_at.duration_since(*at) <= Duration::from_millis(100))
            .copied();
        match since {
            Some((at, y)) if last_at > at => (last_y - y) / last_at.duration_since(at).as_secs_f32(),
            _ => 0.,
        }
    }
}

/// The model picker. See the [module](self).
pub struct ModelPicker {
    /// The entity's id, which the keys of its values start with.
    entity: usize,
    models: Vec<AIModel>,
    value: Option<SharedString>,
    inner: Option<SharedString>,
    inner_set: bool,
    on_change: Option<ChangeHandler>,
    variant: ModelPickerVariant,
    label: SharedString,
    placeholder: SharedString,
    searchable: Option<bool>,
    footer: Option<ElementBuilder>,
    disabled: bool,

    open: bool,
    search: Entity<TextInput>,
    active: Option<SharedString>,
    trigger: FocusHandle,
    list: FocusHandle,
    clear: FocusHandle,
    close_button: FocusHandle,
    scope: FocusHandle,
    trigger_hovered: bool,
    clear_hovered: bool,
    typed: String,
    typed_reset: Option<Task<()>>,
    trigger_bounds: Bounds<Pixels>,
    rows: HashMap<SharedString, Bounds<Pixels>>,
    content_origin: Point<Pixels>,
    scroll: ScrollHandle,
    scroll_to_active: bool,
    sheet_height: Option<Pixels>,
    drag: Option<Drag>,
    drag_back: SpringValue,
    /// The selected model's id that the trigger shows, the name it showed before, and how many times it changed.
    shown: Option<SharedString>,
    previous_name: Option<(SharedString, bool)>,
    changes: usize,
    _subscriptions: Vec<Subscription>,
}

impl ModelPicker {
    /// A picker of no models, as a pill, searching on its own when there are more than six.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| {
            TextInput::new(window, cx)
                .placeholder("Search models")
                .tab_navigation(false)
        });
        let subscriptions = vec![cx.subscribe_in(&search, window, |this, _, event, _, cx| match event {
            TextInputEvent::Change => this.on_query(cx),
            TextInputEvent::Focus | TextInputEvent::Blur => cx.notify(),
            _ => {}
        })];
        Self {
            entity: cx.entity_id().as_u64() as usize,
            models: Vec::new(),
            value: None,
            inner: None,
            inner_set: false,
            on_change: None,
            variant: ModelPickerVariant::Pill,
            label: "Model".into(),
            placeholder: "Choose a model".into(),
            searchable: None,
            footer: None,
            disabled: false,
            open: false,
            search,
            active: None,
            trigger: cx.focus_handle().tab_stop(true),
            list: cx.focus_handle(),
            clear: cx.focus_handle().tab_stop(true),
            close_button: cx.focus_handle().tab_stop(true),
            scope: cx.focus_handle(),
            trigger_hovered: false,
            clear_hovered: false,
            typed: String::new(),
            typed_reset: None,
            trigger_bounds: Bounds::default(),
            rows: HashMap::new(),
            content_origin: Point::default(),
            scroll: ScrollHandle::new(),
            scroll_to_active: false,
            sheet_height: None,
            drag: None,
            drag_back: SpringValue::new(0.),
            shown: None,
            previous_name: None,
            changes: 0,
            _subscriptions: subscriptions,
        }
    }

    /// The models.
    pub fn models(mut self, models: impl IntoIterator<Item = AIModel>) -> Self {
        self.models = models.into_iter().collect();
        self
    }

    /// The selected model's id, kept by the parent (`value`): a pick no longer selects by itself, and only runs
    /// [`ModelPicker::on_change`].
    pub fn value(mut self, id: impl Into<SharedString>) -> Self {
        self.value = Some(id.into());
        self
    }

    /// Selects the model `id`, kept by the parent from now on (`value`).
    pub fn set_value(&mut self, id: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.value = Some(id.into());
        cx.notify();
    }

    /// The model selected at first (the first that is not locked otherwise).
    pub fn default_value(mut self, id: impl Into<SharedString>) -> Self {
        self.inner = Some(id.into());
        self.inner_set = true;
        self
    }

    /// Runs `handler` with the picked model's id and the model, after the picker's own update.
    pub fn on_change(mut self, handler: impl Fn(&SharedString, &AIModel, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    /// The trigger's look.
    pub fn variant(mut self, variant: ModelPickerVariant) -> Self {
        self.variant = variant;
        self
    }

    /// The label over a field, and the sheet's title (`Model`).
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }

    /// What the trigger reads when no model is selected (`Choose a model`).
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Whether the list has a search field (by default, when there are more than six models).
    pub fn searchable(mut self, searchable: bool) -> Self {
        self.searchable = Some(searchable);
        self
    }

    /// What shows under the list, as a "Compare models" link.
    pub fn footer(mut self, build: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.footer = Some(Rc::new(build));
        self
    }

    /// Whether the trigger is off.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The selected model's id.
    pub fn selected_id(&self) -> Option<SharedString> {
        self.value.clone().or_else(|| {
            if self.inner_set {
                self.inner.clone()
            } else {
                self.models
                    .iter()
                    .find(|model| !model.disabled)
                    .map(|model| model.id.clone())
            }
        })
    }

    /// Whether the list is open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    fn selected(&self) -> Option<&AIModel> {
        let id = self.selected_id()?;
        self.models.iter().find(|model| model.id == id)
    }

    fn show_search(&self) -> bool {
        self.searchable.unwrap_or(self.models.len() > 6)
    }

    fn flat(&self, cx: &App) -> Vec<AIModel> {
        groups(&self.models, self.search.read(cx).value())
            .into_iter()
            .flat_map(|group| group.items)
            .collect()
    }

    fn set_active(&mut self, id: Option<SharedString>, cx: &mut Context<Self>) {
        if self.active != id {
            self.active = id;
            self.scroll_to_active = true;
            cx.notify();
        }
    }

    /// When the search changes, the highlight goes to the first match unless its row is still there.
    fn on_query(&mut self, cx: &mut Context<Self>) {
        if self.open {
            let flat = self.flat(cx);
            let kept = flat
                .iter()
                .any(|model| Some(&model.id) == self.active.as_ref() && !model.disabled);
            if !kept {
                let first = flat.iter().find(|model| !model.disabled).map(|model| model.id.clone());
                self.set_active(first, cx);
            }
        }
        cx.notify();
    }

    /// Opens the list; `by_key` when a key opened it, which makes the list match `:focus-visible`.
    fn open_picker(&mut self, by_key: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        self.search.update(cx, |search, cx| search.clear(cx));
        let active = match self.selected() {
            Some(model) if !model.disabled => Some(model.id.clone()),
            _ => self
                .models
                .iter()
                .find(|model| !model.disabled)
                .map(|model| model.id.clone()),
        };
        self.active = active;
        self.scroll_to_active = true;
        self.rows.clear();
        self.scroll.set_offset(Point::default());
        self.drag = None;
        self.drag_back.set(0.);
        self.open = true;
        // After the frame that draws the list, as EasyUI focuses it in a `requestAnimationFrame`.
        let search = self.search.clone();
        let list = self.list.clone();
        let searchable = self.show_search();
        window.on_next_frame(move |window, cx| {
            if searchable {
                search.update(cx, |input, cx| input.focus(window, cx));
            } else if by_key {
                focus::focus_from_key(&list, window, cx);
            } else {
                list.focus(window, cx);
            }
        });
        cx.notify();
    }

    /// Closes the list, and with `refocus` focuses the trigger, as matching `:focus-visible` when `by_key`.
    fn close(&mut self, refocus: bool, by_key: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        self.open = false;
        if refocus {
            let trigger = self.trigger.clone();
            window.on_next_frame(move |window, cx| {
                if by_key {
                    focus::focus_from_key(&trigger, window, cx);
                } else {
                    trigger.focus(window, cx);
                }
            });
        }
        cx.notify();
    }

    fn pick(&mut self, model: AIModel, by_key: bool, window: &mut Window, cx: &mut Context<Self>) {
        if model.disabled {
            return;
        }
        if self.value.is_none() {
            self.inner = Some(model.id.clone());
            self.inner_set = true;
        }
        self.close(true, by_key, window, cx);
        if let Some(handler) = self.on_change.clone() {
            window.defer(cx, move |window, cx| handler(&model.id, &model, window, cx));
        }
    }

    /// The next model that is not locked, round from the last to the first (`move`).
    fn step(&mut self, by: Step, cx: &mut Context<Self>) {
        let enabled: Vec<SharedString> = self
            .flat(cx)
            .into_iter()
            .filter(|model| !model.disabled)
            .map(|model| model.id)
            .collect();
        if enabled.is_empty() {
            return;
        }
        let at = self
            .active
            .as_ref()
            .and_then(|active| enabled.iter().position(|id| id == active));
        let count = enabled.len() as isize;
        let next = match by {
            Step::First => 0,
            Step::Last => count - 1,
            Step::By(by) => (at.map_or(-1, |at| at as isize) + by + count).rem_euclid(count),
        };
        self.set_active(Some(enabled[next as usize].clone()), cx);
    }

    /// The list's keys (`onKeyDown`), from the search field or the list.
    fn on_panel_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.read(cx).is_composing() {
            return;
        }
        let keystroke = &event.keystroke;
        if focus::modified_move(keystroke) {
            return;
        }
        let in_search = self.show_search() && self.search.read(cx).is_focused(window);
        match keystroke.key.as_str() {
            "down" => self.step(Step::By(1), cx),
            "up" => self.step(Step::By(-1), cx),
            // In the search field, Home and End move the caret.
            "home" if !in_search => self.step(Step::First, cx),
            "end" if !in_search => self.step(Step::Last, cx),
            "enter" => {
                if let Some(model) = self
                    .flat(cx)
                    .into_iter()
                    .find(|model| Some(&model.id) == self.active.as_ref())
                {
                    self.pick(model, true, window, cx);
                }
            }
            "escape" => self.close(true, true, window, cx),
            "tab" => trap_tab(&self.scope, keystroke.modifiers.shift, window, cx),
            _ => {
                let typed = keystroke.key_char.as_deref().filter(|typed| typed.chars().count() == 1);
                if let Some(typed) = typed
                    .filter(|_| !self.show_search() && !keystroke.modifiers.platform && !keystroke.modifiers.control)
                {
                    self.typeahead(typed, window, cx);
                }
                // The keys the list leaves to Chrome (Page Up, Page Down, Space) scroll it while it has the focus.
                if self.list.is_focused(window) && focus::scroll_by_key(&self.scroll, event, true, true) {
                    cx.notify();
                }
                return;
            }
        }
        cx.stop_propagation();
    }

    /// Typing on the list goes to the first model whose name starts with what was typed in the last 600ms.
    fn typeahead(&mut self, typed: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.typed.push_str(&typed.to_lowercase());
        self.typed_reset = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(600)).await;
            this.update(cx, |this, _| this.typed.clear()).ok();
        }));
        let hit = self
            .flat(cx)
            .into_iter()
            .find(|model| !model.disabled && model.name.to_lowercase().starts_with(&self.typed));
        if let Some(model) = hit {
            self.set_active(Some(model.id), cx);
        }
    }

    /// The trigger's keys (`onTriggerKey`): the arrows open the list. Enter and Space click it when they come up.
    fn on_trigger_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if !keystroke.modifiers.modified() && matches!(keystroke.key.as_str(), "down" | "up") {
            self.open_picker(true, window, cx);
            cx.stop_propagation();
        }
    }

    /// The trigger's click; [`accepts_click`] keeps the Enter that picks a model, which comes up on the trigger, from
    /// opening the list again.
    fn on_trigger_click(&mut self, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !accepts_click(&self.trigger, event, cx) {
            return;
        }
        if self.open {
            self.close(false, false, window, cx);
        } else {
            self.open_picker(event.is_keyboard(), window, cx);
        }
    }

    fn key(&self, name: impl Into<SharedString>) -> ElementId {
        ElementId::NamedChild(Arc::new(ElementId::from(("model-picker", self.entity))), name.into())
    }
}

#[derive(Clone, Copy)]
enum Step {
    By(isize),
    First,
    Last,
}

/// `light` in the light palette, `dark` in the dark one.
fn tone(dark: bool, light: impl Into<Hsla>, dark_color: impl Into<Hsla>) -> Hsla {
    if dark { dark_color.into() } else { light.into() }
}

fn hex(color: u32) -> Hsla {
    rgb(color).into()
}

/// `Mark`: the model's icon, or its provider's initial on a gradient of the provider's color.
fn mark(model: &AIModel, size: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    let dark = cx.theme().is_dark();
    let base = div()
        .relative()
        .flex_none()
        .size(px(size))
        .rounded(px(size * 0.32))
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(size * 0.42))
        .line_height(relative(1.5));
    match &model.icon {
        Some(icon) => {
            let color = tone(dark, rgb(NEUTRAL_900), rgb(NEUTRAL_100));
            let icon = match icon {
                ModelIcon::Brand(brand) => PathIcon::filled(brand.paths(), px(18.), color).into_any_element(),
                ModelIcon::Element(build) => build(window, cx),
            };
            base.text_color(color).child(icon).into_any_element()
        }
        None => {
            let name = model.provider.as_ref().unwrap_or(&model.name);
            let color = hex(mark_color(name));
            let initial: String = name.chars().take(1).collect::<String>().to_uppercase();
            base.bg(linear_gradient(
                145.,
                linear_color_stop(motion::mix(color, gpui::white(), 0.18), 0.),
                linear_color_stop(color, 1.),
            ))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(size * 0.32))
                    .border_t_1()
                    .border_color(gpui::white().opacity(0.3)),
            )
            .child(div().text_color(gpui::white()).child(initial))
            .into_any_element()
        }
    }
}

/// `RatingBlocks`: `value` of five small blocks filled.
fn rating(value: u8, dark: bool) -> impl IntoElement {
    div().flex().items_center().gap_0p5().children((1..=5).map(move |at| {
        let filled = at <= value;
        div().h_1p5().w_1().rounded(px(1.)).bg(if filled {
            tone(dark, rgb(NEUTRAL_700), rgb(NEUTRAL_200))
        } else {
            tone(dark, gpui::black().opacity(0.12), gpui::white().opacity(0.16))
        })
    }))
}

impl ModelPicker {
    /// The search field, its clear button and the list, shared by the popover and the sheet (`Panel`).
    fn panel(&mut self, wide: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let searchable = self.show_search();
        let query = self.search.read(cx).value().to_owned();

        let search = searchable.then(|| {
            self.search
                .update(cx, |search, _| search.set_placeholder_color(rgb(NEUTRAL_400)));
            let focused = self.search.read(cx).is_focused(window);
            let ring = motion::animate(
                window,
                cx,
                self.key("search-ring"),
                if focused { 1. } else { 0. },
                Tween::TAILWIND,
            );
            let field = self.search.clone();
            let clear = (!query.is_empty()).then(|| {
                let color = if self.clear_hovered {
                    tone(dark, rgb(NEUTRAL_700), rgb(NEUTRAL_200))
                } else {
                    hex(NEUTRAL_400)
                };
                let ring = is_focus_visible(&self.clear, window, cx);
                div()
                    .id(self.key("clear"))
                    .track_focus(&self.clear)
                    .absolute()
                    .right_1p5()
                    .size_8()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(theme.rounded_lg())
                    .cursor_pointer()
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        this.clear_hovered = *hovered;
                        cx.notify();
                    }))
                    // Enter on it picks the highlighted model, as the list's `onKeyDown` takes it first in EasyUI.
                    .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                        if !accepts_click(&this.clear, event, cx) {
                            return;
                        }
                        this.search.update(cx, |search, cx| search.clear(cx));
                        this.search.update(cx, |input, cx| input.focus(window, cx));
                        this.on_query(cx);
                    }))
                    .child(Icon::new(IconName::X).size(px(14.)).stroke_width(2.).color(color))
                    // `focusRing`'s ring, and the page's `:focus-visible` outline that its `outline-none` leaves.
                    .when(ring, |button| {
                        button
                            .child(outline(
                                theme.rounded_lg(),
                                2.,
                                0.,
                                tone(dark, hex(NEUTRAL_400).opacity(0.7), gpui::white().opacity(0.4)),
                            ))
                            .child(focus_visible(theme.rounded_lg(), theme.indicator_active))
                    })
            });
            let radius = theme.rounded_xl();
            div()
                .px_3()
                .pb_2()
                .map(|row| if wide { row.pt_3() } else { row.pt_1() })
                .child(
                    div()
                        .relative()
                        .flex()
                        .items_center()
                        .h(px(if wide { 40. } else { 44. }))
                        .w_full()
                        .rounded(radius)
                        .bg(tone(dark, gpui::black().opacity(0.04), gpui::white().opacity(0.06)))
                        .pl_9()
                        .pr_9()
                        .text_size(px(if wide { 14. } else { 16. }))
                        .text_color(tone(dark, rgb(NEUTRAL_900), rgb(NEUTRAL_100)))
                        .cursor_text()
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            field.update(cx, |input, cx| input.focus(window, cx))
                        })
                        .child(
                            div()
                                .absolute()
                                .left_3()
                                .top_0()
                                .bottom_0()
                                .flex()
                                .items_center()
                                .child(PathIcon::stroked(SEARCH, 1.8, px(16.), hex(NEUTRAL_400))),
                        )
                        .child(div().w_full().child(self.search.clone()))
                        .children(clear)
                        // `focus:ring-2`, faded in with `transition-shadow`.
                        .when(ring > 0., |field| {
                            let color = tone(dark, hex(NEUTRAL_400).opacity(0.5), gpui::white().opacity(0.25));
                            field.child(outline(radius, 2., 0., color.opacity(ring)))
                        })
                        // The page's `:focus-visible` outline, which `outline-none` leaves on a text field.
                        .when(focused, |field| {
                            field.child(focus_visible(radius, theme.indicator_active))
                        }),
                )
        });

        let groups = groups(&self.models, &query);
        let total: usize = groups.iter().map(|group| group.items.len()).sum();
        let selected_id = self.selected_id();
        let this = cx.entity().downgrade();
        let measure_content = layout::on_bounds(move |bounds, _, cx| {
            this.update(cx, |this, _| this.content_origin = bounds.origin).ok();
        });

        let mut content = div().relative().child(measure_content);
        if total == 0 {
            content = content.child(
                div()
                    .px_4()
                    .py_10()
                    .flex()
                    .justify_center()
                    .text_size(px(13.5))
                    .text_color(hex(NEUTRAL_500))
                    .child(format!("No models match \u{201c}{query}\u{201d}.")),
            );
        } else {
            // The highlight under the active row (`layoutId="mp-highlight"`), gliding between rows.
            let active = self.active.clone().filter(|id| {
                groups
                    .iter()
                    .flat_map(|group| &group.items)
                    .any(|model| &model.id == id && !model.disabled)
            });
            if let Some(row) = active.and_then(|id| self.rows.get(&id).copied()) {
                let target = Bounds {
                    origin: row.origin - self.content_origin,
                    size: row.size,
                };
                let spring = Spring::from_duration(0.3, 0.08);
                let bounds = layout::animate_bounds(window, cx, &self.key("highlight"), target, spring);
                content = content.child(
                    div()
                        .absolute()
                        .top(bounds.top())
                        .left(bounds.left())
                        .w(bounds.size.width)
                        .h(bounds.size.height)
                        .rounded(theme.rounded_lg())
                        .bg(tone(dark, gpui::black().opacity(0.05), gpui::white().opacity(0.07))),
                );
            }
            for group in groups {
                let rows: Vec<AnyElement> = group
                    .items
                    .iter()
                    .map(|model| self.row(model, selected_id.as_ref() == Some(&model.id), window, cx))
                    .collect();
                content = content.child(
                    div()
                        .children(group.name.map(|name| {
                            div()
                                .px_3()
                                .pb_1()
                                .pt_3()
                                .text_size(px(11.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(hex(NEUTRAL_500))
                                .child(TrackedText::new(name, 0.01))
                        }))
                        .children(rows),
                );
            }
        }

        // Keep the active row in view (`scrollIntoView({ block: "nearest" })`), once it has been measured.
        if self.scroll_to_active {
            let row = self.active.as_ref().and_then(|id| self.rows.get(id)).copied();
            let view = self.scroll.bounds();
            match row {
                Some(row) if view.size.height > px(0.) => {
                    let mut offset = self.scroll.offset();
                    if row.top() < view.top() {
                        offset.y += view.top() - row.top();
                    } else if row.bottom() > view.bottom() {
                        offset.y -= row.bottom() - view.bottom();
                    }
                    self.scroll.set_offset(offset);
                    self.scroll_to_active = false;
                }
                _ if self.active.is_some() && total > 0 => window.request_animation_frame(),
                _ => self.scroll_to_active = false,
            }
        }

        // The page's `:focus-visible` outline, which `outline-none` leaves; the popover and the sheet cut it.
        let list_ring = is_focus_visible(&self.list, window, cx);
        let bar_id = self.key("scrollbar");
        let shown = Scrollbar::shown(&self.scroll, true);
        let list = div()
            .id(self.key("list"))
            .track_focus(&self.list.clone().tab_stop(!searchable))
            .relative()
            .min_h_0()
            .flex_shrink_1()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px_1p5()
            .pb_1p5()
            // Chrome takes the scrollbar's width from the list's content.
            .when(shown, |list| list.pr(px(6. + scrollbar::WIDTH)))
            .child(content);
        // In the popover, the popover's `overflow-hidden` cuts the bar by its corners where the list meets them.
        let corner = |at_edge: bool| if wide && at_edge { theme.rounded_2xl() } else { px(0.) };
        let bar = shown.then(|| {
            Scrollbar::new(bar_id.clone(), &self.scroll, true)
                .corner(corner(!searchable))
                .end_corner(corner(self.footer.is_none()))
        });
        let list = div()
            .relative()
            .min_h_0()
            .flex()
            .flex_col()
            .flex_shrink_1()
            .child(list)
            .children(bar)
            .child(scrollbar::watch_overflow(bar_id, &self.scroll, true, shown, window, cx))
            .when(list_ring, |list| {
                list.child(focus_visible(px(0.), theme.indicator_active))
            });

        let footer = self.footer.clone().map(|build| {
            div()
                .border_t_1()
                .border_color(tone(dark, gpui::black().opacity(0.06), gpui::white().opacity(0.08)))
                .px_3()
                .py_2p5()
                .text_size(px(12.5))
                .text_color(hex(NEUTRAL_500))
                .child(build(window, cx))
        });

        div()
            .flex()
            .flex_col()
            .min_h_0()
            .flex_shrink_1()
            .on_key_down(cx.listener(Self::on_panel_key))
            .children(search)
            .child(list)
            .children(footer)
            .into_any_element()
    }

    /// A model's row: its mark, name, tags and details, and a check or a lock.
    fn row(&mut self, model: &AIModel, selected: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let check = motion::animate(
            window,
            cx,
            self.key(format!("check-{}", model.id)),
            if selected { 1. } else { 0. },
            Tween::new(0.25, EASE_OUT),
        );
        let muted = hex(NEUTRAL_500);
        let name = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x_2()
            .gap_y_1()
            .child(
                div()
                    .text_size(px(14.))
                    .line_height(relative(1.25))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tone(dark, rgb(NEUTRAL_900), rgb(NEUTRAL_100)))
                    .child(TrackedText::new(model.name.clone(), -0.01)),
            )
            .children(model.tags.iter().take(2).map(|tag| {
                div()
                    .rounded_full()
                    .bg(tone(dark, gpui::black().opacity(0.06), gpui::white().opacity(0.09)))
                    .px_1p5()
                    .py(px(1.))
                    .text_size(px(10.5))
                    .font_weight(FontWeight::MEDIUM)
                    .line_height(px(16.))
                    .text_color(tone(dark, rgb(NEUTRAL_600), rgb(NEUTRAL_300)))
                    .child(tag.clone())
            }));
        let details = if model.context.is_some() || model.speed.is_some() || model.intelligence.is_some() {
            Some(
                div()
                    .mt_1()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x_3()
                    .gap_y_1()
                    .text_size(px(10.5))
                    .line_height(relative(1.25))
                    .text_color(muted)
                    .children(model.description.clone())
                    .children(model.context.clone())
                    .children(model.speed.map(|speed| {
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child("Speed")
                            .child(rating(speed, dark))
                    }))
                    .children(model.intelligence.map(|intelligence| {
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child("Intelligence")
                            .child(rating(intelligence, dark))
                    }))
                    .into_any_element(),
            )
        } else {
            model.description.clone().map(|description| {
                div()
                    .mt_1()
                    .text_size(px(10.5))
                    .line_height(relative(1.25))
                    .text_color(muted)
                    .child(description)
                    .into_any_element()
            })
        };
        let end = if model.disabled {
            let color = tone(dark, rgb(NEUTRAL_600), rgb(NEUTRAL_300));
            div()
                .flex()
                .items_center()
                .gap_1()
                .rounded_full()
                .bg(tone(dark, gpui::black().opacity(0.06), gpui::white().opacity(0.09)))
                .px_2()
                .py_0p5()
                .text_size(px(11.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .child(PathIcon::stroked(LOCK, 2., px(12.), color))
                .child(model.disabled_reason.clone().unwrap_or_else(|| "Locked".into()))
                .into_any_element()
        } else {
            let color = tone(dark, rgb(NEUTRAL_900), rgb(NEUTRAL_100));
            PathIcon::stroked(CHECK, 2.2, px(18.), color.opacity(check.clamp(0., 1.)))
                .length(check.clamp(0., 1.))
                .into_any_element()
        };

        let this = cx.entity().downgrade();
        let measure_id = model.id.clone();
        let measure = layout::on_bounds(move |bounds, _, cx| {
            this.update(cx, |this, _| {
                this.rows.insert(measure_id.clone(), bounds);
            })
            .ok();
        });

        let hover_id = model.id.clone();
        let disabled = model.disabled;
        let picked = model.clone();
        div()
            .id(self.key(format!("row-{}", model.id)))
            .relative()
            .flex()
            .min_h(px(52.))
            .items_start()
            .gap_2p5()
            .rounded(theme.rounded_lg())
            .px_2p5()
            .py_2()
            .map(|row| {
                if disabled {
                    row.opacity(0.55).cursor_not_allowed()
                } else {
                    row.cursor_pointer()
                }
            })
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered && !disabled {
                    this.set_active(Some(hover_id.clone()), cx);
                }
            }))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(move |this, _, window, cx| this.pick(picked.clone(), false, window, cx)))
            .child(measure)
            .child(div().mt_0p5().child(mark(model, 24., window, cx)))
            .child(div().min_w_0().flex_1().child(name).children(details))
            .child(div().mt_0p5().flex().h_5().flex_none().items_center().child(end))
            .into_any_element()
    }

    /// The popover on a desktop window: below the trigger, or above it when there is more room there.
    fn popover(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let enter = Tween::new(0.18, EASE_OUT);
        let exit = Tween::new(0.12, Easing::EASE_IN_OUT);
        let progress = motion::animate_from(
            window,
            cx,
            self.key("popover"),
            0.,
            if self.open { 1. } else { 0. },
            if self.open { enter } else { exit },
        );
        if !self.open && progress <= 0. {
            return None;
        }
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let viewport = window.viewport_size();
        let (vw, vh) = (f32::from(viewport.width), f32::from(viewport.height));
        let trigger = self.trigger_bounds;
        let width = 380f32.min(vw - 16.);
        let left = 8f32.max(f32::from(trigger.left()).min(vw - 8. - width));
        let below = vh - f32::from(trigger.bottom()) - 16.;
        let above = f32::from(trigger.top()) - 16.;
        let want: f32 = 440.;
        let up = below < want.min(300.) && above > below;
        let max_h = 220f32.max(want.min(if up { above } else { below }));
        // The exit only fades: `exit` names no `y`.
        let y = if self.open {
            (1. - progress) * if up { 6. } else { -6. }
        } else {
            0.
        };

        let panel = self.panel(true, window, cx);
        let trigger_bounds = self.trigger_bounds;
        let popover = div()
            .id(self.key("popover-box"))
            .track_focus(&self.scope)
            .absolute()
            .left(px(left))
            .map(|popover| {
                if up {
                    popover.bottom(px(vh - f32::from(trigger.top()) + 8. - y))
                } else {
                    popover.top(px(f32::from(trigger.bottom()) + 8. + y))
                }
            })
            .w(px(width))
            .max_h(px(max_h))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(theme.rounded_2xl())
            .bg(tone(dark, gpui::white(), hex(0x121213)))
            // The inline `boxShadow` takes the place of `shadow-xl` and of the `ring-1`.
            .shadow(vec![
                shadow(0., 16., 40., -18., gpui::black().opacity(0.32)),
                shadow(0., 2., 8., 0., gpui::black().opacity(0.07)),
            ])
            .opacity(progress.clamp(0., 1.))
            .line_height(relative(1.5))
            .occlude()
            .on_mouse_down_out(cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                if !trigger_bounds.contains(&event.position) {
                    this.close(false, false, window, cx);
                }
            }))
            .child(panel);
        Some(overlay(window, popover).into_any_element())
    }

    /// The bottom sheet on a narrow window, dragged down by its handle to close.
    fn sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let target = if self.open { 1. } else { 0. };
        let fade = motion::animate_from(
            window,
            cx,
            self.key("sheet-fade"),
            0.,
            target,
            Tween::new(0.2, EASE_OUT),
        );
        let slide = motion::animate_from(
            window,
            cx,
            self.key("sheet-slide"),
            0.,
            target,
            Spring::from_duration(0.45, 0.08),
        );
        if !self.open && fade <= 0. && slide.abs() < 0.001 {
            self.drag = None;
            self.drag_back.set(0.);
            return None;
        }
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let viewport = window.viewport_size();
        let height = self.sheet_height.map_or(f32::from(viewport.height), f32::from);
        // `dragElastic={{ bottom: 0.6 }}` with `dragConstraints` of 0: down at 0.6 of the pointer, never up.
        let drag = match &self.drag {
            Some(drag) => drag.offset().max(0.) * 0.6,
            None => {
                let (value, moving) = self.drag_back.value();
                if moving {
                    window.request_animation_frame();
                }
                value
            }
        };
        let y = (1. - slide) * height + slide.clamp(0., 1.) * drag;

        let this = cx.entity().downgrade();
        let measure = layout::on_bounds(move |bounds, _, cx| {
            this.update(cx, |this, _| this.sheet_height = Some(bounds.size.height))
                .ok();
        });

        let close_ring = is_focus_visible(&self.close_button, window, cx);
        let handle = div()
            .px_4()
            .pb_1()
            .pt_2p5()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    let y = f32::from(event.position.y);
                    this.drag = Some(Drag {
                        start: y,
                        moves: vec![(Instant::now(), y)],
                    });
                    cx.notify();
                }),
            )
            .child(
                div()
                    .flex()
                    .justify_center()
                    .mb_2()
                    .child(div().h_1().w_9().rounded_full().bg(tone(
                        dark,
                        gpui::black().opacity(0.15),
                        gpui::white().opacity(0.2),
                    ))),
            )
            .child(
                div()
                    .flex()
                    .h_10()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tone(dark, rgb(NEUTRAL_900), rgb(NEUTRAL_100)))
                            .child(TrackedText::new(self.label.clone(), -0.01)),
                    )
                    .child(
                        div()
                            .id(self.key("sheet-close"))
                            .track_focus(&self.close_button)
                            .relative()
                            .mr(px(-8.))
                            .size_11()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .cursor_pointer()
                            .active(|button| {
                                button.bg(tone(dark, gpui::black().opacity(0.05), gpui::white().opacity(0.08)))
                            })
                            // `onPointerDown` stops here: the close button does not start a drag.
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                                if accepts_click(&this.close_button, event, cx) {
                                    this.close(true, event.is_keyboard(), window, cx)
                                }
                            }))
                            .child(
                                Icon::new(IconName::X)
                                    .size(px(18.))
                                    .stroke_width(1.8)
                                    .color(hex(NEUTRAL_500)),
                            )
                            .when(close_ring, |button| {
                                button
                                    .child(outline(
                                        px(999.),
                                        2.,
                                        0.,
                                        tone(dark, hex(NEUTRAL_400).opacity(0.7), gpui::white().opacity(0.4)),
                                    ))
                                    .child(focus_visible(px(999.), theme.indicator_active))
                            }),
                    ),
            );

        let panel = self.panel(false, window, cx);
        let sheet = div()
            .id(self.key("sheet"))
            .track_focus(&self.scope)
            .relative()
            .w_full()
            .max_h(viewport.height * 0.84)
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded_t(px(26.))
            .bg(tone(dark, gpui::white(), hex(0x121213)))
            .tw_shadow_2xl()
            .pb_2()
            .occlude()
            .child(measure)
            .child(handle)
            .child(panel);

        let tracker = self.drag.is_some().then(|| {
            pointer::follow(
                cx.listener(|this, event: &gpui::MouseMoveEvent, _, cx| {
                    if let Some(drag) = &mut this.drag {
                        let now = Instant::now();
                        drag.moves.push((now, f32::from(event.position.y)));
                        drag.moves
                            .retain(|(at, _)| now.duration_since(*at) <= Duration::from_millis(200));
                        cx.notify();
                    }
                }),
                cx.listener(|this, _: &gpui::MouseUpEvent, window, cx| {
                    let Some(drag) = this.drag.take() else {
                        return;
                    };
                    let (offset, velocity) = (drag.offset(), drag.velocity());
                    this.drag_back.set(offset.max(0.) * 0.6);
                    if offset > 110. || velocity > 600. {
                        this.close(true, false, window, cx);
                    } else {
                        this.drag_back.spring_to(0., Spring::new(200., 40., 1.));
                    }
                    cx.notify();
                }),
            )
        });

        let layer = div()
            .size_full()
            .opacity(fade.clamp(0., 1.))
            .line_height(relative(1.5))
            .child(
                div()
                    .id(self.key("sheet-backdrop"))
                    .absolute()
                    .inset_0()
                    .bg(gpui::black().opacity(0.4))
                    .occlude()
                    .on_click(cx.listener(|this, _, window, cx| this.close(true, false, window, cx))),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(px(-y))
                    .flex()
                    .justify_center()
                    .child(sheet),
            )
            .children(tracker);
        Some(overlay(window, layer).into_any_element())
    }

    /// The trigger's name, the new one rising in as the old one leaves (`AnimatePresence mode="popLayout"`).
    fn trigger_name(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let dark = cx.theme().is_dark();
        let selected = self.selected().cloned();
        let id = selected.as_ref().map(|model| model.id.clone());
        let label = |model: &Option<AIModel>, placeholder: &SharedString| -> (SharedString, bool) {
            match model {
                Some(model) => (model.name.clone(), true),
                None => (placeholder.clone(), false),
            }
        };
        if self.changes == 0 && self.shown.is_none() {
            self.shown = id.clone();
            self.changes = 1;
        } else if self.shown != id {
            let before = self
                .shown
                .clone()
                .and_then(|shown| self.models.iter().find(|model| model.id == shown).cloned());
            self.previous_name = Some(label(&before, &self.placeholder));
            self.shown = id.clone();
            self.changes += 1;
        }
        // `initial={false}`: the first name shows without moving in.
        let progress = if self.previous_name.is_none() {
            1.
        } else {
            motion::animate_from(
                window,
                cx,
                self.key(format!("name-{}", self.changes)),
                0.,
                1.,
                Tween::new(0.22, EASE_OUT),
            )
        };
        if progress >= 1. {
            self.previous_name = None;
        }
        let color = |filled: bool| {
            if filled {
                tone(dark, rgb(NEUTRAL_900), rgb(NEUTRAL_100))
            } else {
                hex(NEUTRAL_500)
            }
        };
        let (name, filled) = label(&selected, &self.placeholder);
        div()
            .relative()
            .min_w_0()
            .overflow_hidden()
            .when(self.variant == ModelPickerVariant::Field, |name| name.flex_1())
            .child(
                div()
                    .relative()
                    .top(px((1. - progress) * 8.))
                    .opacity(progress.clamp(0., 1.))
                    .truncate()
                    .text_color(color(filled))
                    .child(TruncatedText::new(name)),
            )
            .children(self.previous_name.clone().map(|(name, filled)| {
                div()
                    .absolute()
                    .left_0()
                    .top(px(-8. * progress))
                    .opacity((1. - progress).clamp(0., 1.))
                    .whitespace_nowrap()
                    .text_color(color(filled))
                    .child(name)
            }))
            .into_any_element()
    }
}

impl Render for ModelPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let wide = window.viewport_size().width >= BREAKPOINT_SM;
        let pill = self.variant == ModelPickerVariant::Pill;
        let disabled = self.disabled;

        // The ground of a pill, or the ring of a field: hover over open over neither, as Tailwind orders them.
        let (rest, hover, open) = if pill {
            if dark { (0.06, 0.1, 0.12) } else { (0.04, 0.07, 0.08) }
        } else if dark {
            (0.1, 0.25, 0.3)
        } else {
            (0.08, 0.2, 0.25)
        };
        let target = if self.trigger_hovered && !disabled {
            hover
        } else if self.open {
            open
        } else {
            rest
        };
        let alpha = motion::animate(window, cx, self.key("trigger-tone"), target, Tween::TAILWIND);
        let turn = motion::animate(
            window,
            cx,
            self.key("chevron"),
            if self.open { std::f32::consts::PI } else { 0. },
            Tween::tailwind(0.2),
        );
        let ink = if dark { gpui::white() } else { gpui::black() };
        let radius = if pill { px(999.) } else { theme.rounded_2xl() };
        let ring_shown = !disabled && is_focus_visible(&self.trigger, window, cx);

        let mark_size = if pill { 28. } else { 34. };
        let selected = self.selected().cloned();
        let leading = match &selected {
            Some(model) => mark(model, mark_size, window, cx),
            None => div()
                .size_7()
                .flex_none()
                .rounded(theme.rounded_lg())
                .bg(tone(dark, gpui::black().opacity(0.06), gpui::white().opacity(0.08)))
                .into_any_element(),
        };
        let name = self.trigger_name(window, cx);

        let this = cx.entity().downgrade();
        let measure = layout::on_bounds(move |bounds, _, cx| {
            this.update(cx, |this, _| this.trigger_bounds = bounds).ok();
        });

        let trigger = div()
            .id(self.key("trigger"))
            .when(!disabled, |trigger| trigger.track_focus(&self.trigger))
            .relative()
            .flex()
            .items_center()
            .text_color(tone(dark, rgb(NEUTRAL_900), rgb(NEUTRAL_100)))
            .font_weight(FontWeight::MEDIUM)
            .rounded(radius)
            .map(|trigger| {
                if pill {
                    trigger
                        .flex_none()
                        .h(px(if wide { 40. } else { 44. }))
                        .gap_2()
                        .pl_2()
                        .pr_3p5()
                        .text_size(px(13.5))
                        .bg(ink.opacity(alpha))
                } else {
                    trigger
                        .h(px(56.))
                        .w_full()
                        .gap_3()
                        .pl_3()
                        .pr_3p5()
                        .text_size(px(14.5))
                        .bg(tone(dark, gpui::white(), hex(0x0f0f10)))
                        .child(outline(radius, 1., 0., ink.opacity(alpha)))
                }
            })
            .when(disabled, |trigger| trigger.opacity(0.5))
            .when(!disabled, |trigger| {
                trigger
                    .cursor_pointer()
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        this.trigger_hovered = *hovered;
                        cx.notify();
                    }))
                    .on_click(cx.listener(Self::on_trigger_click))
                    .on_key_down(cx.listener(Self::on_trigger_key))
            })
            .child(measure)
            .child(leading)
            .child(name)
            .child(
                Icon::new(IconName::ChevronDown)
                    .size(px(16.))
                    .stroke_width(2.)
                    .color(hex(NEUTRAL_400))
                    .rotate(gpui::radians(turn)),
            )
            .when(ring_shown, |trigger| {
                trigger
                    .child(outline(
                        radius,
                        2.,
                        0.,
                        tone(dark, hex(NEUTRAL_400).opacity(0.7), gpui::white().opacity(0.4)),
                    ))
                    .child(focus_visible(radius, theme.indicator_active))
            });

        let layer = if wide {
            self.popover(window, cx)
        } else {
            self.sheet(window, cx)
        };

        div()
            .line_height(relative(1.5))
            .map(|root| if pill { root.flex_none() } else { root.w_full() })
            .when(!pill, |root| {
                root.child(
                    div()
                        .mb_1p5()
                        .px_1()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(hex(NEUTRAL_500))
                        .child(self.label.clone()),
                )
            })
            .child(trigger)
            .children(layer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The springs of `{ duration, bounce }` come out of a root search, which a slip changes without a sign.
    #[test]
    fn duration_springs_match_framer_motion() {
        let near = |spring: Spring, stiffness: f32, damping: f32| {
            (spring.stiffness - stiffness).abs() < 0.5 && (spring.damping - damping).abs() < 0.1
        };
        assert!(near(Spring::from_duration(0.34, 0.), 737.5, 54.3));
        assert!(near(Spring::from_duration(0.3, 0.08), 790.7, 51.7));
        assert!(near(Spring::from_duration(0.45, 0.08), 351.4, 34.5));
    }

    // The mark's color comes from JavaScript's 32-bit string hash.
    #[test]
    fn mark_colors_follow_the_javascript_hash() {
        // "Nova": ((78·31 + 111)·31 + 118)·31 + 97 = 2_434_124, and 2_434_124 % 6 = 2.
        assert_eq!(mark_color("Nova"), MARKS[2]);
        assert_eq!(mark_color(""), MARKS[0]);
    }

    // Grouping keeps the providers in the order they first come, and names them only when any model has one.
    #[test]
    fn models_group_by_provider_in_order() {
        let models = [
            AIModel::new("a", "A").provider("Nova"),
            AIModel::new("b", "B"),
            AIModel::new("c", "C").provider("Nova"),
        ];
        let found = groups(&models, "");
        let names: Vec<_> = found.iter().map(|group| group.name.clone()).collect();
        assert_eq!(names, [Some("Nova".into()), Some("Other".into())]);
        assert_eq!(found[0].items.len(), 2);
        let unnamed = groups(&[AIModel::new("a", "A"), AIModel::new("b", "B")], "");
        assert_eq!(unnamed.len(), 1);
        assert_eq!(unnamed[0].name, None);
        assert_eq!(groups(&models, "  c ")[0].items[0].id, "c");
    }
}
