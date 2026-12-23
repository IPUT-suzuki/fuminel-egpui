//! The files the components draw with: Lucide's icons and EasyUI's fonts, in the crate.

use std::borrow::Cow;

use gpui::{App, AssetSource, Result, SharedString};

use crate::icon_names;

/// The prefix of every path [`Assets`] serves, so that they do not collide with an app's own.
pub const PREFIX: &str = "egpui/";

/// Serves `egpui/icons/<name>.svg` (and `egpui/icons/<name>@<stroke width>.svg`) for GPUI's `svg()`.
///
/// Pass it to `Application::with_assets`, or call [`Assets::load_egpui`] from an app's own [`AssetSource`]:
///
/// ```no_run
/// # use std::borrow::Cow;
/// struct MyAssets;
///
/// impl gpui::AssetSource for MyAssets {
///     fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
///         if let Some(file) = egpui::Assets::load_egpui(path) {
///             return Ok(Some(file));
///         }
///         Ok(None) // the app's own files
///     }
///
///     fn list(&self, _path: &str) -> gpui::Result<Vec<gpui::SharedString>> {
///         Ok(Vec::new())
///     }
/// }
/// ```
#[derive(Clone, Copy, Debug, Default)]
pub struct Assets;

impl Assets {
    /// The file at `path` if it is one of EGPUI's, or `None`.
    pub fn load_egpui(path: &str) -> Option<Cow<'static, [u8]>> {
        let icon = path
            .strip_prefix(PREFIX)?
            .strip_prefix("icons/")?
            .strip_suffix(".svg")?;
        let (name, stroke) = match icon.split_once('@') {
            Some((name, stroke)) => (name, Some(stroke)),
            None => (icon, None),
        };
        let svg = icon_names::svg(name)?;
        match stroke {
            None => Some(Cow::Borrowed(svg)),
            // Lucide's files all draw with stroke-width="2"; lucide-react's `strokeWidth` replaces it.
            Some(stroke) => {
                let width: f32 = stroke.parse().ok()?;
                let text = std::str::from_utf8(svg).ok()?;
                Some(Cow::Owned(
                    text.replace("stroke-width=\"2\"", &format!("stroke-width=\"{width}\""))
                        .into_bytes(),
                ))
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[cfg_attr(not(feature = "web-fonts"), allow(dead_code))]
pub(crate) const JAPANESE_FAMILY: &str = "Noto Sans CJK JP";
#[cfg(all(target_arch = "wasm32", feature = "web-fonts"))]
const JAPANESE_FONT: &[u8] = include_bytes!("../assets/fonts/NotoSansCJKjp-Regular-Subset.otf");

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        // GPUI's SVG renderer asks for these two bundled fonts on systems without a font database.
        // Use the two slots for Geist and Japanese. SVG text uses a separate database from GPUI text.
        #[cfg(target_arch = "wasm32")]
        match path {
            "fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf" => return Ok(Some(Cow::Borrowed(FONTS[0]))),
            #[cfg(feature = "web-fonts")]
            "fonts/lilex/Lilex-Regular.ttf" => return Ok(Some(Cow::Borrowed(JAPANESE_FONT))),
            _ => {}
        }
        Ok(Self::load_egpui(path))
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

/// The weights EasyUI's `fonts.css` loads: Geist from 400 to 800, so that a heavier weight (`font-black`) is drawn in
/// 800, as Chrome draws it there, and JetBrains Mono from 400 to 600.
const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/Geist-Regular.ttf"),
    include_bytes!("../assets/fonts/Geist-Medium.ttf"),
    include_bytes!("../assets/fonts/Geist-SemiBold.ttf"),
    include_bytes!("../assets/fonts/Geist-Bold.ttf"),
    include_bytes!("../assets/fonts/Geist-ExtraBold.ttf"),
    #[cfg(feature = "mono-font")]
    include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"),
    #[cfg(feature = "mono-font")]
    include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf"),
    #[cfg(feature = "mono-font")]
    include_bytes!("../assets/fonts/JetBrainsMono-SemiBold.ttf"),
];

/// Adds EasyUI's fonts (Geist and JetBrains Mono, the weights EasyUI loads) to the app, for
/// [`Theme::font_sans`](crate::Theme::font_sans) and [`Theme::font_mono`](crate::Theme::font_mono). Call it once,
/// before opening a window.
pub fn init(cx: &mut App) {
    // Fonts in the binary always parse; an error here would be a broken build, not a state to recover from.
    cx.text_system()
        .add_fonts(FONTS.iter().map(|font| Cow::Borrowed(*font)).collect())
        .expect("EGPUI's fonts load");
    // GPUI uses DejaVu Sans as a fallback when a platform font such as Georgia is unavailable.
    #[cfg(target_arch = "wasm32")]
    cx.text_system()
        .add_fonts(vec![
            Cow::Borrowed(include_bytes!("../assets/fonts/DejaVuSans.ttf")),
            #[cfg(feature = "web-fonts")]
            Cow::Borrowed(JAPANESE_FONT),
        ])
        .expect("Web fallback font");
}
