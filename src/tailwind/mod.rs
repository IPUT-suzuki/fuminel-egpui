//! Tailwind CSS 4's theme (`tailwindcss/theme.css`, 4.3.5), for the values EasyUI's components use by name: the
//! palette (`rose-500`, `emerald-400`…), the text sizes with their line heights, `tabular-nums`, the shadows, and the
//! breakpoints.

mod palette;

pub use palette::*;

use gpui::{BoxShadow, FontFeatureTag, FontFeatures, Hsla, Pixels, Styled, hsla, px, relative, rems};

use crate::theme::shadow;

/// `sm:`: 40rem.
pub const BREAKPOINT_SM: Pixels = px(640.);
/// `md:`: 48rem.
pub const BREAKPOINT_MD: Pixels = px(768.);
/// `lg:`: 64rem.
pub const BREAKPOINT_LG: Pixels = px(1024.);
/// `xl:`: 80rem.
pub const BREAKPOINT_XL: Pixels = px(1280.);
/// `2xl:`: 96rem.
pub const BREAKPOINT_2XL: Pixels = px(1536.);

/// The font features of `tabular-nums`: `tnum`, the font's figures of one width, so that numbers keep their width
/// as they change. Geist and JetBrains Mono have them. For a [`gpui::Font`] or a [`gpui::TextRun`] drawn by hand;
/// an element takes [`TailwindText::tw_tabular_nums`].
pub fn tabular_nums() -> FontFeatures {
    FontFeatures::new([(FontFeatureTag::expect_valid(*b"tnum"), 1)])
}

/// Tailwind's `text-*` classes, which set the font size and the line height together. GPUI's `text_xs()` and the
/// others set only the size and keep the line height they inherit (GPUI's own default is about 1.618 times the
/// size), so text set with them stands taller than in the browser.
///
/// A `leading-*` class after the size is a `line_height` after the call, as in CSS.
pub trait TailwindText: Styled + Sized {
    /// A font size and a line height, both in pixels at a rem of 16px (the size scales with the window's rem, as
    /// Tailwind's does with the page's).
    fn tw_text(self, size: f32, line_height: f32) -> Self {
        self.text_size(rems(size / 16.))
            .line_height(relative(line_height / size))
    }

    /// `text-xs`: 12px, 16px.
    fn tw_text_xs(self) -> Self {
        self.tw_text(12., 16.)
    }

    /// `text-sm`: 14px, 20px.
    fn tw_text_sm(self) -> Self {
        self.tw_text(14., 20.)
    }

    /// `text-base`: 16px, 24px.
    fn tw_text_base(self) -> Self {
        self.tw_text(16., 24.)
    }

    /// `text-lg`: 18px, 28px.
    fn tw_text_lg(self) -> Self {
        self.tw_text(18., 28.)
    }

    /// `text-xl`: 20px, 28px.
    fn tw_text_xl(self) -> Self {
        self.tw_text(20., 28.)
    }

    /// `text-2xl`: 24px, 32px.
    fn tw_text_2xl(self) -> Self {
        self.tw_text(24., 32.)
    }

    /// `text-3xl`: 30px, 36px.
    fn tw_text_3xl(self) -> Self {
        self.tw_text(30., 36.)
    }

    /// `text-4xl`: 36px, 40px.
    fn tw_text_4xl(self) -> Self {
        self.tw_text(36., 40.)
    }

    /// `text-5xl`: 48px, a line height of 1.
    fn tw_text_5xl(self) -> Self {
        self.tw_text(48., 48.)
    }

    /// `text-6xl`: 60px, a line height of 1.
    fn tw_text_6xl(self) -> Self {
        self.tw_text(60., 60.)
    }

    /// `text-7xl`: 72px, a line height of 1.
    fn tw_text_7xl(self) -> Self {
        self.tw_text(72., 72.)
    }

    /// `text-8xl`: 96px, a line height of 1.
    fn tw_text_8xl(self) -> Self {
        self.tw_text(96., 96.)
    }

    /// `text-9xl`: 128px, a line height of 1.
    fn tw_text_9xl(self) -> Self {
        self.tw_text(128., 128.)
    }

    /// `tabular-nums`: the font's figures of one width ([`tabular_nums`]). GPUI keeps one list of font features in
    /// a text style, so this list takes the place of the one the element would inherit.
    fn tw_tabular_nums(mut self) -> Self {
        self.text_style().font_features = Some(tabular_nums());
        self
    }
}

impl<T: Styled> TailwindText for T {}

/// Tailwind's `shadow-*` classes, blurred as CSS blurs them. GPUI's own `shadow_xs()` and the others have the same
/// numbers but take the blur as the Gaussian's standard deviation, which CSS takes as half the blur, so their shadows
/// spread twice as far and fade sooner than in the browser.
///
/// [`ShadowSize`] gives the same shadows as values.
pub trait TailwindShadow: Styled + Sized {
    /// `shadow-2xs`: `0 1px rgb(0 0 0 / 0.05)`.
    fn tw_shadow_2xs(self) -> Self {
        self.shadow(ShadowSize::TwoXs.shadows())
    }

    /// `shadow-xs`: `0 1px 2px 0 rgb(0 0 0 / 0.05)`.
    fn tw_shadow_xs(self) -> Self {
        self.shadow(ShadowSize::Xs.shadows())
    }

    /// `shadow-sm`: `0 1px 3px 0 rgb(0 0 0 / 0.1), 0 1px 2px -1px rgb(0 0 0 / 0.1)`.
    fn tw_shadow_sm(self) -> Self {
        self.shadow(ShadowSize::Sm.shadows())
    }

    /// `shadow-md`: `0 4px 6px -1px rgb(0 0 0 / 0.1), 0 2px 4px -2px rgb(0 0 0 / 0.1)`.
    fn tw_shadow_md(self) -> Self {
        self.shadow(ShadowSize::Md.shadows())
    }

    /// `shadow-lg`: `0 10px 15px -3px rgb(0 0 0 / 0.1), 0 4px 6px -4px rgb(0 0 0 / 0.1)`.
    fn tw_shadow_lg(self) -> Self {
        self.shadow(ShadowSize::Lg.shadows())
    }

    /// `shadow-xl`: `0 20px 25px -5px rgb(0 0 0 / 0.1), 0 8px 10px -6px rgb(0 0 0 / 0.1)`.
    fn tw_shadow_xl(self) -> Self {
        self.shadow(ShadowSize::Xl.shadows())
    }

    /// `shadow-2xl`: `0 25px 50px -12px rgb(0 0 0 / 0.25)`.
    fn tw_shadow_2xl(self) -> Self {
        self.shadow(ShadowSize::TwoXl.shadows())
    }
}

impl<T: Styled> TailwindShadow for T {}

/// The sizes of Tailwind's `shadow-*` classes as values: for a shadow chosen while the program runs, one in another
/// color (`shadow-black/40`), or one laid with other shadows (a ring drawn as a spread shadow). The shadows are the
/// ones the [`TailwindShadow`] method of the size sets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ShadowSize {
    /// `shadow-none`: no shadow.
    #[default]
    None,
    /// `shadow-2xs`.
    TwoXs,
    /// `shadow-xs`.
    Xs,
    /// `shadow-sm`.
    Sm,
    /// `shadow-md`.
    Md,
    /// `shadow-lg`.
    Lg,
    /// `shadow-xl`.
    Xl,
    /// `shadow-2xl`.
    TwoXl,
}

impl ShadowSize {
    /// The shadows of the size, in Tailwind's black of each.
    pub fn shadows(self) -> Vec<BoxShadow> {
        self.layers()
            .iter()
            .map(|&(y, blur, spread, alpha)| shadow(0., y, blur, spread, black(alpha)))
            .collect()
    }

    /// The shadows of the size in `color` (`shadow-<color>`), which takes the place of each one's black.
    pub fn colored(self, color: Hsla) -> Vec<BoxShadow> {
        self.layers()
            .iter()
            .map(|&(y, blur, spread, _)| shadow(0., y, blur, spread, color))
            .collect()
    }

    /// Each shadow's y offset, blur, spread and black's alpha.
    fn layers(self) -> &'static [(f32, f32, f32, f32)] {
        match self {
            Self::None => &[],
            Self::TwoXs => &[(1., 0., 0., 0.05)],
            Self::Xs => &[(1., 2., 0., 0.05)],
            Self::Sm => &[(1., 3., 0., 0.1), (1., 2., -1., 0.1)],
            Self::Md => &[(4., 6., -1., 0.1), (2., 4., -2., 0.1)],
            Self::Lg => &[(10., 15., -3., 0.1), (4., 6., -4., 0.1)],
            Self::Xl => &[(20., 25., -5., 0.1), (8., 10., -6., 0.1)],
            Self::TwoXl => &[(25., 50., -12., 0.25)],
        }
    }
}

fn black(alpha: f32) -> Hsla {
    hsla(0., 0., 0., alpha)
}
