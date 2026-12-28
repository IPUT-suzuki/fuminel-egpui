use egpui::{ActiveTheme, Block, BlockKind, Icon, IconName, Line, LineColor, LineStyle, PageEditor, PageEditorEvent};
use gpui::{
    AnyView, App, AppContext as _, Context, Entity, SharedString, Subscription, Window, div, prelude::*, px, relative,
};

pub fn build(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let editor = cx.new(|cx| {
            let mut editor = PageEditor::new(window, cx)
                .text_size(px(15.))
                .line_height(relative(1.7))
                .max_width(px(640.))
                .padding(px(24.), px(80.))
                .hint_editing(true)
                .placeholder("Write, or press / for more")
                .image(|_, _, cx| {
                    let theme = cx.theme();
                    div()
                        .h(px(120.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(theme.rounded_md())
                        .bg(theme.surface_hover)
                        .child(Icon::new(IconName::Image).size(px(28.)).color(theme.text_muted))
                });
            editor.set_blocks(sample(), cx);
            editor
        });
        // An app lets the user choose the link and the image.
        let events = cx.subscribe(&editor, |page: &mut PageEditorPage, editor, event, cx| match event {
            PageEditorEvent::PickLink => editor.update(cx, |editor, cx| editor.set_link("chapter-1", cx)),
            PageEditorEvent::FillImage(id) => editor.update(cx, |editor, cx| editor.fill_image(*id, "map".into(), cx)),
            PageEditorEvent::OpenLink(target) => {
                page.opened = format!("Open {target}").into();
                cx.notify();
            }
            _ => {}
        });
        PageEditorPage {
            editor,
            opened: "Press a link, or write / in a row".into(),
            _events: events,
        }
    })
    .into()
}

struct PageEditorPage {
    editor: Entity<PageEditor>,
    opened: SharedString,
    _events: Subscription,
}

fn sample() -> Vec<Block> {
    let property = |name: &str, line: &str| Block::new(BlockKind::Property { name: name.into() }, line);
    let deeper = |block: Block| Block { depth: 1, ..block };
    let looks = Line::from("太字と bold 24、取り消し線、字の色、そして第一章へのリンク。")
        .styled(0..17, LineStyle::Bold)
        .styled(20..35, LineStyle::Strikethrough)
        .styled(38..47, LineStyle::Color(LineColor::Red))
        .styled(59..68, LineStyle::Link("chapter-1".into()));
    let table = [
        ["名前", "年齢", "役割"],
        ["灯", "17", "語り手"],
        ["志乃", "24", "灯台守"],
    ]
    .map(|row| row.map(Line::from).to_vec())
    .to_vec();
    vec![
        Block::new(BlockKind::Heading(1), "灯台の町"),
        property("季節", "晩秋"),
        Block {
            hint: "いつの話か".into(),
            ..property("年代", "")
        },
        Block::text(
            "岬の先に古い灯台があり、町の人はその明かりで時刻を知る。霧の夜には鐘も鳴らすので、遠くの船は音を頼りに港へ入ってくる。",
        ),
        Block::new(BlockKind::Text, looks),
        Block::new(BlockKind::Heading(2), "決めること"),
        Block::new(BlockKind::Todo(true), "町の名前"),
        Block::new(BlockKind::Todo(false), "灯台が消えた年"),
        Block::new(BlockKind::Heading(3), "場所"),
        Block::new(BlockKind::Bullet, "港"),
        deeper(Block::new(BlockKind::Bullet, "魚市場")),
        Block::new(BlockKind::Numbered, "坂を上る"),
        deeper(Block::new(BlockKind::Numbered, "石段は百二十段")),
        Block::new(BlockKind::Numbered, "岬に出る"),
        Block::new(BlockKind::Quote, "明かりは、見る人がいるあいだだけ明かりだ。"),
        Block::new(BlockKind::Divider, ""),
        Block::new(BlockKind::Table { rows: table }, ""),
        Block {
            hint: "説明を書く".into(),
            ..Block::new(BlockKind::Image { key: "map".into() }, "")
        },
    ]
}

impl Render for PageEditorPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .w_full()
                    .h(px(560.))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.bg)
                    .child(self.editor.clone()),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(theme.text_muted)
                    .child(self.opened.clone()),
            )
    }
}
