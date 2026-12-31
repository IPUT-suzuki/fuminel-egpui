//! Split at the actual boundary between two laid-out blocks, including wrapped paragraphs.
use super::*;
use crate::IconButton;

struct Cuts {
    note: u64,
    left: Pixels,
    top: Pixels,
    width: Pixels,
    points: Vec<(usize, Pixels)>,
}

impl Whiteboard {
    /// Whether the selected note is showing its cut lines.
    pub fn slicing(&self) -> bool {
        self.slicing.is_some()
    }

    /// Toggle cutting mode for one selected, non-editing document.
    pub fn toggle_slice(&mut self, cx: &mut Context<Self>) {
        if self.editing.is_some() || self.selected.len() != 1 {
            return;
        }
        let Some(&id) = self.selected.first().filter(|id| self.documents.contains_key(id)) else {
            return;
        };
        self.slicing = (self.slicing != Some(id)).then_some(id);
        self.active_cut = 0;
        cx.emit(BoardEvent::Tool);
        cx.notify();
    }

    fn cuts(&self, cx: &App) -> Option<Cuts> {
        let note = self.slicing?;
        if self.view.zoom < 0.22 {
            return None;
        }
        let card = self.card(note)?;
        let page = self.documents.get(&note)?.read(cx);
        let center = self.area.center() - self.area.origin + self.view.screen(card.center);
        let width = px((card.extent[0] * self.view.zoom) as f32);
        let height = px((card.extent[1] * self.view.zoom) as f32);
        Some(Cuts {
            note,
            left: center.x - width * 0.5,
            top: center.y - height * 0.5 + px(2.),
            width,
            points: page.split_points(),
        })
    }

    pub(super) fn hover_cut(&mut self, y: Pixels, cx: &mut Context<Self>) {
        let Some(cuts) = self.cuts(cx) else { return };
        let local = y - self.area.top() - cuts.top + px(4.) * self.view.zoom as f32;
        let closest = cuts.points.iter().enumerate().min_by(|(_, a), (_, b)| {
            (a.1 - local)
                .abs()
                .partial_cmp(&(b.1 - local).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        if let Some((index, _)) = closest
            && self.active_cut != index
        {
            self.active_cut = index;
            cx.notify();
        }
    }

    fn split(&mut self, id: u64, next: usize, y: Pixels, cx: &mut Context<Self>) {
        if self.slicing.take() == Some(id) {
            cx.emit(BoardEvent::Slice(id, next, f32::from(y) as f64 / self.view.zoom));
            cx.notify();
        }
    }

    pub(super) fn cut_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(cuts) = self.cuts(cx) else { return vec![] };
        let id = cuts.note;
        let mut layers = vec![];
        let accent = cx.theme().accent;
        let inset = px(20.) * self.view.zoom as f32;
        let active = self.active_cut.min(cuts.points.len().saturating_sub(1));
        for (index, &(next, y)) in cuts.points.iter().enumerate() {
            let color = accent.opacity(if index == active { 1. } else { 0.36 });
            layers.push(
                div()
                    .absolute()
                    .left(cuts.left + inset)
                    .top(cuts.top + y - px(7.))
                    .w(cuts.width - inset * 2.)
                    .h(px(14.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .occlude()
                    .on_mouse_move(cx.listener(Self::moved))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |b, _, w, cx| {
                            cx.stop_propagation();
                            w.focus(&b.focus, cx);
                            b.split(id, next, y, cx);
                        }),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(if index == active { px(2.) } else { px(1.) })
                            .bg(color),
                    )
                    .into_any_element(),
            );
        }
        if let Some(&(next, y)) = cuts.points.get(active) {
            layers.push(
                div()
                    .absolute()
                    .left((cuts.left - px(35.)).max(px(0.)))
                    .top(cuts.top + y - px(14.))
                    .occlude()
                    .rounded_full()
                    .bg(cx.theme().surface)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        IconButton::new("slice-here", Icon::new(IconName::Scissors), "ここで分割")
                            .color(accent)
                            .on_click(cx.listener(move |b, _, w, cx| {
                                w.focus(&b.focus, cx);
                                b.split(id, next, y, cx);
                            })),
                    )
                    .into_any_element(),
            );
        }
        layers
    }
}
