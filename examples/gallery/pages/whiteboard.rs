use egpui::{BoardCard, BoardEvent, CardStyle, Whiteboard};
use gpui::{AnyView, App, Context, Entity, Subscription, Window, div, prelude::*, px};

pub fn build(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let cards = vec![
            BoardCard {
                id: 1,
                center: [-158., -64.],
                extent: egpui::whiteboard::CARD,
                style: CardStyle::Page,
                color: 0,
                title: "The harbour".into(),
                text: "Fog rolls in every morning.".into(),
                image: None,
            },
            BoardCard {
                id: 2,
                center: [158., 64.],
                extent: egpui::whiteboard::CARD,
                style: CardStyle::Sticky,
                color: 1,
                title: "The last boat".into(),
                text: "Who was on board?".into(),
                image: None,
            },
        ];
        let board = cx.new(|cx| {
            let mut view = Whiteboard::new(cx);
            view.set_items(cards.clone(), vec![(1, 2)], cx);
            view
        });
        let events = cx.subscribe(&board, |demo: &mut Demo, board, event, cx| {
            if let BoardEvent::Move(changes) = event {
                for (id, center) in changes {
                    if let Some(card) = demo.cards.iter_mut().find(|c| c.id == *id) {
                        card.center = *center;
                    }
                }
                board.update(cx, |board, cx| board.set_items(demo.cards.clone(), vec![(1, 2)], cx));
            }
        });
        Demo {
            board,
            cards,
            _events: events,
        }
    })
    .into()
}

struct Demo {
    board: Entity<Whiteboard>,
    cards: Vec<BoardCard>,
    _events: Subscription,
}
impl Render for Demo {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w_full().h(px(480.)).child(self.board.clone())
    }
}
