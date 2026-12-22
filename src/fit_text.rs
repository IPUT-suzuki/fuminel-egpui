//! The size of text that makes it fit a box: the largest of a few sizes. It is not one of EasyUI's parts; it was made
//! for the notes of Fuminel's writing screen.

use gpui::{Pixels, SharedString, Size, Window};

/// The first of `sizes` (a font size and its line height each, from the largest) at which `text`, in the font of the
/// text style in use, wraps into `area`. If it fits at none, the last one.
///
/// It gives the numbers rather than an element, so that a [`crate::TextInput`] can take them too.
pub fn fit_text(
    text: &SharedString,
    area: Size<Pixels>,
    sizes: &[(Pixels, Pixels)],
    window: &Window,
) -> Option<(Pixels, Pixels)> {
    let run = window.text_style().to_run(text.len());
    let fits = |font_size: Pixels, line_height: Pixels| {
        let rows: usize = window
            .text_system()
            .shape_text(
                text.clone(),
                font_size,
                std::slice::from_ref(&run),
                Some(area.width),
                None,
            )
            .unwrap_or_default()
            .iter()
            .map(|line| line.wrap_boundaries().len() + 1)
            .sum();
        line_height * rows as f32 <= area.height
    };
    sizes
        .iter()
        .find(|(font_size, line_height)| fits(*font_size, *line_height))
        .or(sizes.last())
        .copied()
}
