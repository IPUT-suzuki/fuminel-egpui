use std::cell::RefCell;

use gpui::{
    AppContext as _, Entity, EntityInputHandler, Modifiers, MouseButton, ParentElement, Render, Styled, TestAppContext,
    VisualTestContext, div, point, relative,
};

use super::*;
use page::Pos;

struct Host(Entity<PageEditor>);

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .text_size(px(16.))
            .line_height(relative(1.5))
            .child(self.0.clone())
    }
}

type Events = Rc<RefCell<Vec<PageEditorEvent>>>;

/// An editor of a page written as Markdown, with the focus, and what it tells.
fn open(text: &str, cx: &mut TestAppContext) -> (Entity<PageEditor>, Events, VisualTestContext) {
    open_with(text, |editor| editor, cx)
}

fn open_with(
    text: &str,
    build: impl FnOnce(PageEditor) -> PageEditor,
    cx: &mut TestAppContext,
) -> (Entity<PageEditor>, Events, VisualTestContext) {
    let blocks = markdown::read(text);
    cx.update(|cx| cx.set_global(crate::theme::Theme::light()));
    let (host, mut cx) = cx.add_window_view(|window, cx| {
        Host(cx.new(|cx| {
            let editor = PageEditor::new(window, cx)
                .hint_editing(true)
                .image(|_, _, _| div().h(px(50.)));
            let mut editor = build(editor);
            editor.set_blocks(blocks, cx);
            editor
        }))
    });
    let editor = host.read_with(&cx, |host, _| host.0.clone());
    let events = Events::default();
    cx.update(|window, cx| {
        let events = events.clone();
        cx.subscribe(&editor, move |_, event: &PageEditorEvent, _| {
            events.borrow_mut().push(event.clone());
        })
        .detach();
        window.activate_window();
        editor.update(cx, |editor, cx| editor.focus(window, cx));
    });
    cx.run_until_parked();
    (editor, events, cx)
}

fn text(editor: &Entity<PageEditor>, cx: &VisualTestContext) -> String {
    editor.read_with(cx, |editor, _| markdown::write(editor.blocks()))
}

/// Draws the page as it is now.
fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn put(editor: &Entity<PageEditor>, pos: Pos, cx: &mut VisualTestContext) {
    editor.update(cx, |editor, cx| editor.act(cx, |page| page.select(pos, false)));
    draw(cx);
}

fn cell(block: usize, row: usize, column: usize) -> Pos {
    Pos {
        block,
        field: Field::Cell(row, column),
        offset: 0,
    }
}

/// Where a place was painted: the middle of its line.
fn point_of(editor: &Entity<PageEditor>, pos: Pos, cx: &mut VisualTestContext) -> Point<Pixels> {
    draw(cx);
    editor.read_with(cx, |editor, _| {
        let (at, height) = editor.below(pos).unwrap();
        at + point(px(0.), -height / 2.)
    })
}

fn grip_of(editor: &Entity<PageEditor>, block: usize, cx: &mut VisualTestContext) -> Point<Pixels> {
    draw(cx);
    let row = editor.read_with(cx, |editor, _| {
        editor.rows_in_view().find(|(row, _)| *row == block).unwrap().1
    });
    let left = editor.read_with(cx, |editor, _| editor.frame.as_ref().unwrap().left);
    point(left - px(18.), row.center().y)
}

fn drag(from: Point<Pixels>, to: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
}

#[gpui::test]
fn the_slash_lists_what_can_be_put_in(cx: &mut TestAppContext) {
    let (editor, events, mut cx) = open("a", cx);
    let cx = &mut cx;
    cx.simulate_keystrokes("end enter");
    cx.simulate_input("/h2");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("題");
    assert_eq!(text(&editor, cx), "a\n## 題");
    // Moved along, and closed: then Enter is only Enter.
    cx.simulate_keystrokes("enter");
    cx.simulate_input("／");
    cx.simulate_keystrokes("down down enter");
    cx.simulate_input("b /");
    cx.simulate_keystrokes("escape enter");
    assert_eq!(text(&editor, cx), "a\n## 題\n- b /\n- ");
    // After a digit, a slash is only a slash.
    cx.simulate_input("1/");
    cx.simulate_keystrokes("enter");
    assert_eq!(text(&editor, cx), "a\n## 題\n- b /\n- 1/\n- ");
    // Choosing Image reserves a place. The file picker only opens on pressing it.
    events.borrow_mut().clear();
    cx.simulate_input("/image");
    cx.simulate_keystrokes("enter");
    assert!(
        !events
            .borrow()
            .iter()
            .any(|e| matches!(e, PageEditorEvent::FillImage(_)))
    );
    assert_eq!(text(&editor, cx), "a\n## 題\n- b /\n- 1/\n![]()");
}

#[gpui::test]
fn filling_a_template_skips_the_caption_and_keeps_the_labels(cx: &mut TestAppContext) {
    let (editor, _, mut cx) = open_with("", |e| e.hint_editing(false), cx);
    let field = |kind| Block {
        hint: "Write here".into(),
        ..Block::new(kind, "")
    };
    editor.update(&mut cx, |e, cx| {
        e.set_blocks(
            vec![
                Block::new(BlockKind::Image { key: String::new() }, ""),
                field(BlockKind::Property { name: "Name".into() }),
                field(BlockKind::Property { name: "Age".into() }),
                Block::new(BlockKind::Heading(2), "History"),
                field(BlockKind::Text),
            ],
            cx,
        );
        e.start_at_first_hint(cx);
    });
    cx.simulate_input("花");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("17");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("港町");
    cx.simulate_keystrokes("shift-tab");
    editor.read_with(&cx, |e, _| {
        assert_eq!(e.page.head(), Pos::text(2, 2));
        assert_eq!(e.blocks()[1].line.text, "花");
        assert_eq!(e.blocks()[2].line.text, "17");
        assert_eq!(e.blocks()[3].line.text, "History");
        assert_eq!(e.blocks()[4].line.text, "港町");
    });
}

#[test]
fn only_one_heading_is_offered_before_choosing_a_size() {
    let words = PageWords::default();
    for in_column in [true, false] {
        let short = words::choices(&words, in_column, false);
        assert_eq!(
            short.iter().map(|c| &c.label).collect::<Vec<_>>(),
            [&words.heading, &words.image, &words.bullet, &words.show_more]
        );
        let all = words::choices(&words, in_column, true);
        assert!(!all.iter().any(|c| matches!(
            c.action,
            Some(words::Insert::Block(BlockKind::Text | BlockKind::Heading(2..)))
        )));
    }
}

#[gpui::test]
fn plus_and_slash_offer_the_same_blocks_in_the_same_order(cx: &mut TestAppContext) {
    let (editor, _, mut cx) = open("", cx);
    let cx = &mut cx;
    let pick = |index: usize, cx: &mut VisualTestContext| {
        for _ in 0..index {
            cx.simulate_keystrokes("down");
        }
        cx.simulate_keystrokes("enter");
        draw(cx);
    };
    for index in 0..10 {
        editor.update(cx, |e, cx| e.set_blocks(vec![Block::default()], cx));
        put(&editor, Pos::text(0, 0), cx);
        let plus = point_of(&editor, Pos::text(0, 0), cx) - point(px(34.), px(0.));
        cx.simulate_click(plus, Modifiers::default());
        draw(cx);
        // The popup starts with no highlighted item.
        if index >= 3 {
            pick(4, cx);
            assert!(editor.read_with(cx, |e, _| matches!(e.menu, Some((_, Menu::Add { expanded: true, .. })))));
        }
        pick(index + 1, cx);
        let expected = editor.read_with(cx, |e, _| e.blocks().to_vec());
        editor.update(cx, |e, cx| e.set_blocks(vec![Block::default()], cx));
        put(&editor, Pos::text(0, 0), cx);
        cx.simulate_input("／");
        if index >= 3 {
            pick(3, cx);
            assert_eq!(text(&editor, cx), "／");
            pick(index - 3, cx);
        } else {
            pick(index, cx);
        }
        editor.read_with(cx, |e, _| assert_eq!(e.blocks(), &expected, "item {index}"));
    }
}

#[gpui::test]
fn slash_followed_by_an_unrelated_word_stays_as_text(cx: &mut TestAppContext) {
    let (editor, _, mut cx) = open("", cx);
    for line in ["/メモ", "／立ち絵", "/セリフ", "／年表"] {
        cx.simulate_input(line);
        cx.simulate_keystrokes("enter");
    }
    assert_eq!(text(&editor, &cx), "/メモ\n／立ち絵\n/セリフ\n／年表\n");
}

#[gpui::test]
fn slash_keeps_free_text_and_can_continue_below_columns(cx: &mut TestAppContext) {
    let (editor, _, mut cx) = open("メモ", cx);
    let cx = &mut cx;
    cx.simulate_keystrokes("end");
    cx.simulate_input("/右");
    cx.simulate_keystrokes("enter");
    editor.read_with(cx, |e, _| {
        assert_eq!(e.blocks()[0].line.text, "メモ");
        assert!(e.blocks()[1].column.unwrap().right);
    });
    cx.simulate_input("/画像");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("横顔");
    cx.simulate_input("／した");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("続き");
    editor.read_with(cx, |e, _| {
        assert_eq!(e.blocks()[1].kind, BlockKind::Image { key: String::new() });
        assert_eq!(e.blocks()[1].line.text, "横顔");
        assert!(e.blocks()[2].column.is_none());
        assert_eq!(e.blocks()[2].line.text, "続き");
    });
}

// The keys of the list are the IME's while it composes what narrows it.
#[gpui::test]
fn the_list_narrows_while_the_ime_composes(cx: &mut TestAppContext) {
    let (editor, _, mut cx) = open("", cx);
    let cx = &mut cx;
    let compose = |text: &str, cx: &mut VisualTestContext| {
        editor.update_in(cx, |editor, window, cx| {
            editor.replace_and_mark_text_in_range(None, text, None, window, cx);
        });
        cx.run_until_parked();
    };
    compose("／", cx);
    assert!(editor.read_with(cx, |editor, _| editor.slash.is_some()));
    compose("／ひょう", cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(text(&editor, cx), "／ひょう");
    editor.update_in(cx, |editor, window, cx| {
        editor.replace_text_in_range(None, "／表", window, cx);
        editor.unmark_text(window, cx);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    editor.read_with(cx, |editor, _| {
        assert!(matches!(&editor.blocks()[0].kind, BlockKind::Table { rows } if rows.len() == 3));
        assert_eq!(editor.page.head(), cell(0, 0, 0));
    });
}

#[gpui::test]
fn the_ime_is_told_where_it_writes_in_every_kind_of_row(cx: &mut TestAppContext) {
    let (editor, _, mut cx) = open(
        "a\n# a\n- a\n1. a\n- [ ] a\n> a\n| a | b |\n| --- | --- |\n| c | d |",
        cx,
    );
    let cx = &mut cx;
    editor.update(cx, |editor, cx| {
        let mut blocks = editor.blocks().to_vec();
        blocks.push(Block::new(BlockKind::Property { name: "n".into() }, "v"));
        blocks.push(Block::new(BlockKind::Image { key: "k".into() }, "c"));
        editor.set_blocks(blocks, cx);
    });
    cx.run_until_parked();
    let count = editor.read_with(cx, |editor, _| editor.blocks().len());
    for block in 0..count {
        for field in editor.read_with(cx, |editor, _| editor.blocks()[block].fields()) {
            put(
                &editor,
                Pos {
                    block,
                    field,
                    offset: 0,
                },
                cx,
            );
            let bounds = |range: Range<usize>, cx: &mut VisualTestContext| {
                editor
                    .update_in(cx, |editor, window, cx| {
                        editor.bounds_for_range(range, Bounds::default(), window, cx)
                    })
                    .unwrap()
            };
            let start = bounds(0..0, cx);
            let place = point_of(
                &editor,
                Pos {
                    block,
                    field,
                    offset: 0,
                },
                cx,
            );
            assert!((start.center().y - place.y).abs() < px(1.) && start.left() == place.x);
            // It follows what is composed at once, before the next paint, and after it.
            editor.update_in(cx, |editor, window, cx| {
                editor.replace_and_mark_text_in_range(None, "かな", None, window, cx);
                let end = editor.bounds_for_range(2..2, Bounds::default(), window, cx).unwrap();
                assert!(
                    end.left() > start.left() && end.top() == start.top(),
                    "{block} {field:?}"
                );
                assert_eq!(editor.marked_text_range(window, cx), Some(0..2));
            });
            cx.run_until_parked();
            assert!(bounds(2..2, cx).left() > start.left());
            editor.update_in(cx, |editor, window, cx| {
                editor.replace_text_in_range(None, "仮名", window, cx);
                editor.unmark_text(window, cx);
            });
            cx.run_until_parked();
            assert!(editor.read_with(cx, |editor, _| editor.page.text_of(block, field).starts_with("仮名")));
        }
    }
}

#[gpui::test]
fn a_press_beside_and_below_the_rows_writes_in_them(cx: &mut TestAppContext) {
    let (editor, events, mut cx) = open("abc\n- de", cx);
    let cx = &mut cx;
    cx.update(|window, cx| window.blur(cx));
    let right = point(px(5000.), point_of(&editor, Pos::text(0, 0), cx).y);
    let right = point(cx.update(|window, _| window.viewport_size().width) - px(2.), right.y);
    for (at, pos) in [
        (right, Pos::text(0, 3)),
        (point(px(2.), right.y), Pos::text(0, 0)),
        (point(px(300.), px(500.)), Pos::text(1, 2)),
    ] {
        // The handle takes a press on itself.
        let at = if at.x == px(2.) { point_of(&editor, pos, cx) } else { at };
        cx.simulate_click(at, Modifiers::default());
        assert_eq!(editor.read_with(cx, |editor, _| editor.page.head()), pos);
    }
    assert!(cx.update(|window, cx| editor.read(cx).is_focused(window)));
    cx.run_until_parked();
    assert!(events.borrow().contains(&PageEditorEvent::Focus));
}

#[gpui::test]
fn the_mouse_and_the_arrows_select_across_rows(cx: &mut TestAppContext) {
    let (editor, _, mut cx) = open("abc\ndef\nghi", cx);
    let cx = &mut cx;
    let (from, to) = (
        point_of(&editor, Pos::text(0, 1), cx),
        point_of(&editor, Pos::text(2, 2), cx),
    );
    drag(from, to, cx);
    let copied =
        |cx: &VisualTestContext| editor.read_with(cx, |editor, _| markdown::write(&editor.page.selected_blocks()));
    assert_eq!(copied(cx), "bc\ndef\ngh");
    cx.simulate_keystrokes("shift-up");
    assert_eq!(copied(cx), "bc\nde");
    cx.simulate_keystrokes("down");
    assert_eq!(editor.read_with(cx, |editor, _| editor.page.head()), Pos::text(2, 2));
    // Copied and pasted, with a color that its text has not.
    let blue = LineStyle::Color(LineColor::Blue);
    let all = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };
    cx.simulate_keystrokes(&format!("{all}-a"));
    editor.update(cx, |editor, cx| editor.change(cx, |page| page.toggle_style(&blue)));
    cx.simulate_keystrokes(&format!("{all}-c end enter {all}-v"));
    editor.read_with(cx, |editor, _| {
        let blocks = editor.blocks();
        assert_eq!(blocks.len(), 6);
        assert_eq!(blocks[3..], blocks[..3]);
        assert!(blocks[5].line.has(&(0..3), &blue));
    });
}

#[gpui::test]
fn the_handle_moves_rows_and_opens_their_menu(cx: &mut TestAppContext) {
    let (editor, events, mut cx) = open("a\nb\nc\nd", cx);
    let cx = &mut cx;
    drag(
        grip_of(&editor, 0, cx),
        grip_of(&editor, 2, cx) + point(px(0.), px(8.)),
        cx,
    );
    assert_eq!(text(&editor, cx), "b\nc\na\nd");
    // The menu of the row: "Turn into" is first, then the hint, "Duplicate" and "Delete".
    let grip = grip_of(&editor, 0, cx);
    events.borrow_mut().clear();
    cx.simulate_click(grip, Modifiers::default());
    draw(cx);
    cx.simulate_keystrokes("down down enter");
    cx.run_until_parked();
    editor.read_with(cx, |editor, _| {
        assert_eq!(
            (editor.blocks()[0].hint.as_str(), editor.blocks()[0].line.text.as_str()),
            ("b", "")
        );
        assert!(editor.can_undo());
    });
    assert_eq!(*events.borrow(), [PageEditorEvent::Change]);
    cx.simulate_click(grip, Modifiers::default());
    draw(cx);
    cx.simulate_keystrokes("down down enter");
    cx.run_until_parked();
    assert_eq!(text(&editor, cx), "b\nc\na\nd");
    assert!(cx.update(|window, cx| editor.read(cx).focus.is_focused(window)));
}

#[gpui::test]
fn a_press_on_a_link_opens_it_and_a_drag_does_not(cx: &mut TestAppContext) {
    let (editor, events, mut cx) = open("ab[cd](to)ef", cx);
    let cx = &mut cx;
    let inside = point_of(&editor, Pos::text(0, 3), cx) - point(px(2.), px(0.));
    cx.simulate_click(inside, Modifiers::default());
    assert_eq!(events.borrow().last(), Some(&PageEditorEvent::OpenLink("to".into())));
    events.borrow_mut().clear();
    drag(inside, point_of(&editor, Pos::text(0, 6), cx), cx);
    let before = point_of(&editor, Pos::text(0, 1), cx);
    cx.simulate_click(before, Modifiers::default());
    assert_eq!(*events.borrow(), []);
}

#[gpui::test]
fn a_page_that_can_only_be_read_is_not_changed(cx: &mut TestAppContext) {
    let (editor, events, mut cx) = open("- [ ] a\nb", cx);
    let cx = &mut cx;
    editor.update(cx, |editor, cx| editor.set_read_only(true, cx));
    cx.run_until_parked();
    events.borrow_mut().clear();
    cx.simulate_input("x/");
    cx.simulate_keystrokes("enter backspace delete tab ctrl-b shift-down");
    let grip = grip_of(&editor, 0, cx);
    cx.simulate_click(grip, Modifiers::default());
    editor.update(cx, |editor, cx| {
        editor.undo(cx);
        editor.insert_image("k", cx);
        editor.set_link("to", cx);
    });
    assert_eq!(text(&editor, cx), "- [ ] a\nb");
    assert!(!events.borrow().contains(&PageEditorEvent::Change));
}

// Only the rows in view are laid out, and the cursor is kept in view.
#[gpui::test]
fn a_long_page_lays_out_only_what_is_in_view(cx: &mut TestAppContext) {
    let (editor, _, mut cx) = open(&vec!["あいうえお"; 2000].join("\n"), cx);
    let cx = &mut cx;
    let painted = |cx: &mut VisualTestContext| {
        draw(cx);
        editor.read_with(cx, |editor, _| editor.painted.len())
    };
    assert!((5..100).contains(&painted(cx)));
    put(&editor, Pos::text(1500, 0), cx);
    cx.simulate_input("x");
    draw(cx);
    assert!(editor.read_with(cx, |editor, _| editor.below(Pos::text(1500, 1)).is_some()));
    assert!(painted(cx) < 100);
    // Past the edge of the view, ↓ keeps the place in the line.
    put(&editor, Pos::text(1500, 7), cx);
    for _ in 0..60 {
        cx.simulate_keystrokes("down");
    }
    assert_eq!(editor.read_with(cx, |editor, _| editor.page.head()).block, 1560);
    assert!(editor.read_with(cx, |editor, _| editor.page.head().offset > 0));
}

// The room above the first row and below the last is where it looks to be, and scrolls with them.
#[gpui::test]
fn the_mouse_finds_the_rows_under_the_room_above_them(cx: &mut TestAppContext) {
    let rows: Vec<_> = (0..100).map(|row| row.to_string()).collect();
    let padded = |editor: PageEditor| editor.padding(px(40.), px(120.));
    let (editor, _, mut cx) = open_with(&rows.join("\n"), padded, cx);
    let cx = &mut cx;
    let head = |cx: &VisualTestContext| editor.read_with(cx, |editor, _| editor.page.head().block);
    let top = |cx: &VisualTestContext| editor.read_with(cx, |editor, _| editor.list.viewport_bounds().top());
    for row in [0, 1, 5] {
        let at = point_of(&editor, Pos::text(row, 0), cx);
        assert!(at.y > top(cx) + px(40.));
        cx.simulate_click(at, Modifiers::default());
        assert_eq!(head(cx), row);
    }
    let above = point(point_of(&editor, Pos::text(0, 0), cx).x, top(cx) + px(5.));
    cx.simulate_click(above, Modifiers::default());
    assert_eq!(head(cx), 0);
    drag(
        point_of(&editor, Pos::text(1, 0), cx),
        point_of(&editor, Pos::text(3, 1), cx),
        cx,
    );
    let selected = editor.read_with(cx, |editor, _| editor.page.selected_blocks().len());
    assert_eq!(selected, 3);
    // Row 2 before the first, whose upper half is under the room above it.
    let first = grip_of(&editor, 0, cx) - point(px(0.), px(6.));
    cx.simulate_click(above, Modifiers::default());
    drag(grip_of(&editor, 2, cx), first, cx);
    assert!(text(&editor, cx).starts_with("2\n0\n1\n3"));
    // Scrolled, there is no room left above the rows.
    draw(cx);
    editor.update(cx, |editor, cx| {
        editor.list.scroll_by(px(400.));
        cx.notify();
    });
    draw(cx);
    let (row, bounds) = editor.read_with(cx, |editor, _| editor.rows_in_view().next().unwrap());
    assert!(row > 5 && bounds.top() <= top(cx));
    let at = point_of(&editor, Pos::text(row + 1, 0), cx);
    cx.simulate_click(at, Modifiers::default());
    assert_eq!(head(cx), row + 1);
    // At the end, the room is below the last row, and a press in it is at the end of that.
    editor.update(cx, |editor, cx| {
        editor.list.scroll_by(px(100000.));
        cx.notify();
    });
    draw(cx);
    let last = editor.read_with(cx, |editor, _| editor.rows_in_view().last().unwrap());
    let bottom = editor.read_with(cx, |editor, _| editor.list.viewport_bounds().bottom());
    assert_eq!((last.0, bottom - last.1.bottom()), (99, px(120.)));
    cx.simulate_click(point(at.x, bottom - px(5.)), Modifiers::default());
    assert_eq!(editor.read_with(cx, |editor, _| editor.page.head()), Pos::text(99, 2));
}

// Bold is painted, not laid out: the places in the text stay.
#[gpui::test]
fn bold_text_is_as_wide_as_other_text(cx: &mut TestAppContext) {
    let (editor, _, mut cx) = open("abcdef", cx);
    let cx = &mut cx;
    let place = point_of(&editor, Pos::text(0, 6), cx);
    assert!(!editor.read_with(cx, |editor, _| editor.has_selection()));
    let all = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };
    cx.simulate_keystrokes(&format!("{all}-a"));
    assert!(editor.read_with(cx, |editor, _| editor.has_selection()));
    cx.simulate_keystrokes(&format!("{all}-b"));
    assert_eq!(text(&editor, cx), "**abcdef**");
    assert_eq!(point_of(&editor, Pos::text(0, 6), cx), place);
}

#[gpui::test]
fn only_an_empty_page_shows_its_placeholder(cx: &mut TestAppContext) {
    let (editor, _, mut cx) = open_with("", |editor| editor.placeholder("書く"), cx);
    let cx = &mut cx;
    let shown = |cx: &mut VisualTestContext| {
        editor.update_in(cx, |editor, _, cx| {
            let look = editor.look(0, Field::Text, cx).unwrap();
            editor.runs(0, Field::Text, &look, cx).0
        })
    };
    assert_eq!(shown(cx), "書く");
    assert_eq!(
        editor.read_with(cx, |editor, _| editor.blocks().to_vec()),
        [Block::text("")]
    );
    cx.simulate_input("a");
    assert_eq!(shown(cx), "a");
    cx.simulate_keystrokes("backspace enter");
    assert_eq!(shown(cx), "");
    editor.update(cx, |editor, cx| {
        let hint = "案内".into();
        editor.set_blocks(
            vec![Block {
                hint,
                ..Block::text("")
            }],
            cx,
        );
    });
    assert_eq!(shown(cx), "案内");
}

#[gpui::test]
fn parts_share_a_row_and_keep_their_own_input_and_undo(cx: &mut TestAppContext) {
    let (editor, _, mut cx) = open("", cx);
    let cx = &mut cx;
    for name in ["年齢", "仕事"] {
        let part = Block {
            span: 2,
            ..Block::new(BlockKind::Property { name: name.into() }, "")
        };
        editor.update(cx, |editor, cx| editor.insert_part(part, cx));
        draw(cx);
    }
    let a = point_of(&editor, Pos::text(0, 0), cx);
    let b = point_of(&editor, Pos::text(1, 0), cx);
    assert_eq!(a.y, b.y);
    assert!(b.x > a.x);
    cx.simulate_click(b, Modifiers::default());
    cx.simulate_input("灯台守");
    editor.read_with(cx, |editor, _| {
        assert_eq!(editor.blocks().len(), 2);
        assert_eq!(editor.blocks()[1].line.text, "灯台守");
    });
    editor.update(cx, |editor, cx| editor.set_part_width(4, cx));
    assert!(point_of(&editor, Pos::text(1, 0), cx).y > a.y);
    editor.update(cx, |editor, cx| editor.undo(cx));
    assert_eq!(point_of(&editor, Pos::text(1, 0), cx), b);
    editor.update(cx, |editor, cx| editor.set_max_width(Some(px(220.)), cx));
    assert!(point_of(&editor, Pos::text(1, 0), cx).y > a.y);
}

#[gpui::test]
fn property_values_in_both_rows_remain_clickable_after_resizing(cx: &mut TestAppContext) {
    let (editor, _, mut cx) = open("", cx);
    let cx = &mut cx;
    let mut blocks = vec![Block {
        span: 1,
        ..Block::new(BlockKind::Image { key: String::new() }, "")
    }];
    blocks.extend(["a", "b", "c", "d", "e"].map(|name| Block {
        span: 1,
        ..Block::new(BlockKind::Property { name: name.into() }, "")
    }));
    editor.update(cx, |e, cx| e.set_blocks(blocks.clone(), cx));
    let first = point_of(&editor, Pos::text(1, 0), cx);
    let lower = point_of(&editor, Pos::text(4, 0), cx);
    assert_eq!(first.x, lower.x);
    assert!(lower.y > first.y);
    let step = point_of(&editor, Pos::text(2, 0), cx).x - first.x;
    let edge = first + point(step - super::element::VALUE_PAD - super::grid::GAP / 2., px(0.));
    drag(edge, edge + point(step, px(0.)), cx);
    editor.read_with(cx, |editor, _| assert_eq!(editor.blocks()[1].span, 2));
    let after = point_of(&editor, Pos::text(3, 0), cx);
    assert_eq!(after.x, first.x);
    cx.simulate_click(after - point(px(8.), px(16.)), Modifiers::default());
    cx.simulate_input("海");
    editor.read_with(cx, |editor, _| assert_eq!(editor.blocks()[3].line.text, "海"));
    editor.update(cx, |e, cx| {
        e.undo(cx);
        e.undo(cx);
    });
    editor.read_with(cx, |e, _| assert_eq!(e.blocks(), blocks));
}

#[gpui::test]
fn dragging_a_part_sideways_keeps_the_other_part_and_undo(cx: &mut TestAppContext) {
    let (editor, _, mut cx) = open("", cx);
    let cx = &mut cx;
    let parts = ["朝", "夜"].map(|text| Block {
        span: 2,
        ..Block::text(text)
    });
    editor.update(cx, |editor, cx| editor.set_blocks(parts.to_vec(), cx));
    let first = point_of(&editor, Pos::text(0, 0), cx);
    let second = point_of(&editor, Pos::text(1, 0), cx);
    drag(second - point(px(14.), px(0.)), first, cx);
    assert_eq!(text(&editor, cx), "夜\n朝");
    editor.update(cx, |editor, cx| editor.undo(cx));
    editor.read_with(cx, |editor, _| assert_eq!(editor.blocks(), &parts));
}

#[gpui::test]
fn an_empty_image_is_filled_in_place_even_after_moving_the_cursor(cx: &mut TestAppContext) {
    let (editor, events, mut cx) = open_with(
        "",
        |editor| {
            editor.image(|key, _, _| {
                assert!(!key.is_empty());
                div().h(px(50.))
            })
        },
        cx,
    );
    let cx = &mut cx;
    let parts = ["表", "裏"].map(|caption| Block {
        span: 2,
        ..Block::new(BlockKind::Image { key: String::new() }, caption)
    });
    editor.update(cx, |editor, cx| editor.set_blocks(parts.to_vec(), cx));
    let slot = point_of(&editor, Pos::text(1, 0), cx) + point(px(40.), -px(50.));
    assert!(
        !events
            .borrow()
            .iter()
            .any(|ev| matches!(ev, PageEditorEvent::FillImage(_)))
    );
    cx.simulate_click(slot, Modifiers::default());
    let request = || {
        events
            .borrow()
            .iter()
            .rev()
            .find_map(|ev| match ev {
                PageEditorEvent::FillImage(id) => Some(*id),
                _ => None,
            })
            .unwrap()
    };
    let first = request();
    put(&editor, Pos::text(0, 0), cx);
    editor.update(cx, |editor, cx| editor.fill_image(first, "photo".into(), cx));
    let mut filled = parts.clone();
    filled[1].kind = BlockKind::Image { key: "photo".into() };
    editor.read_with(cx, |editor, _| assert_eq!(editor.blocks(), &filled));
    editor.update(cx, |editor, cx| editor.undo(cx));
    editor.read_with(cx, |editor, _| assert_eq!(editor.blocks(), &parts));
    draw(cx);
    cx.simulate_click(slot, Modifiers::default());
    let second = request();
    assert_ne!(first, second);
    editor.update(cx, |editor, cx| {
        editor.set_blocks(vec![parts[0].clone()], cx);
        editor.set_blocks(parts.to_vec(), cx);
        editor.fill_image(second, "late".into(), cx);
        assert_eq!(editor.blocks(), &parts);
        editor.set_read_only(true, cx);
    });
    draw(cx);
    cx.simulate_click(slot, Modifiers::default());
    assert_eq!(request(), second);
}

#[gpui::test]
fn a_column_holds_multiple_lines_and_resizes_as_one_edit(cx: &mut TestAppContext) {
    let (editor, _, mut cx) = open("絵\n年齢\nメモ", cx);
    let cx = &mut cx;
    editor.update(cx, |editor, cx| editor.set_max_width(Some(px(720.)), cx));
    let first = point_of(&editor, Pos::text(0, 0), cx);
    let width = editor.read_with(cx, |e, _| e.frame.as_ref().unwrap().width);
    drag(grip_of(&editor, 1, cx), first + point(width - px(10.), px(0.)), cx);
    let right = point_of(&editor, Pos::text(1, 0), cx);
    assert_eq!(first.y, right.y);
    assert!(right.x > first.x);
    put(&editor, Pos::text(1, "年齢".len()), cx);
    cx.simulate_keystrokes("enter");
    cx.simulate_input("仕事");
    let third = point_of(&editor, Pos::text(2, 0), cx);
    assert_eq!(third.x, right.x);
    assert!(third.y > right.y);
    cx.simulate_click(right, Modifiers::default());
    cx.simulate_keystrokes("down");
    editor.read_with(cx, |e, _| assert_eq!(e.page.head().block, 2));
    let seam = right - point((grid::SEAM + element::GUTTER) / 2., px(0.));
    drag(seam, seam - point(px(48.), px(0.)), cx);
    let resized = point_of(&editor, Pos::text(1, 0), cx);
    assert!(resized.x < right.x);
    assert_eq!(resized.x, point_of(&editor, Pos::text(2, 0), cx).x);
    editor.update(cx, |e, cx| e.undo(cx));
    assert_eq!(right, point_of(&editor, Pos::text(1, 0), cx));
    editor.update(cx, |e, cx| e.set_max_width(Some(px(280.)), cx));
    let narrow = point_of(&editor, Pos::text(1, 0), cx);
    assert!(narrow.y > first.y);
    editor.update(cx, |e, cx| e.set_max_width(Some(px(720.)), cx));
    assert_eq!(right, point_of(&editor, Pos::text(1, 0), cx));
    assert_eq!(text(&editor, cx), "絵\n年齢\n仕事\nメモ");
}

#[gpui::test]
fn a_block_dropped_to_the_left_can_move_out_again(cx: &mut TestAppContext) {
    use super::grid::Landing;
    let (editor, _, mut cx) = open("一\n二\n三", cx);
    editor.update(&mut cx, |e, cx| {
        e.change(cx, |p| p.drop_rows(2..3, Landing::Beside { block: 0, right: false }));
        assert!(!e.blocks()[0].column.unwrap().right);
        assert!(e.blocks()[1].column.unwrap().right);
        e.change(cx, |p| p.drop_rows(2..3, Landing::After(1)));
        assert_eq!(e.blocks()[2].column, e.blocks()[1].column);
        e.change(cx, |p| p.drop_rows(0..1, Landing::Outside { block: 2, after: true }));
        assert!(e.blocks()[2].column.is_none());
        e.undo(cx);
        e.change(cx, |p| p.layout_columns(1, None));
        assert!(e.blocks().iter().all(|b| b.column.is_none()));
        e.undo(cx);
        assert!(e.blocks().iter().all(|b| b.column.is_some()));
    });
    assert_eq!(text(&editor, &cx), "三\n一\n二");
}

#[gpui::test]
fn grouped_slash_uses_the_keyboard_without_stealing_normal_text(cx: &mut TestAppContext) {
    let (editor, _, mut cx) = open_with(
        "",
        |editor| {
            editor
                .image_sizes(&[
                    ImageSize {
                        suffix: "",
                        percent: 75,
                    },
                    ImageSize {
                        suffix: "#p50",
                        percent: 50,
                    },
                ])
                .live_markdown(MarkdownLabels {
                    list: "List".into(),
                    style: "Style".into(),
                    bold: "Bold".into(),
                    strike: "Strike".into(),
                    link: "Link".into(),
                    back: "Back".into(),
                })
        },
        cx,
    );
    cx.simulate_input("/");
    cx.simulate_keystrokes("right down enter");
    cx.simulate_input("海");
    cx.simulate_keystrokes("home delete");
    assert_eq!(text(&editor, &cx), "# 海");
    assert_eq!(
        editor.read_with(&cx, |editor, _| editor.blocks()[0].clone()),
        Block::new(BlockKind::Heading(1), "海")
    );
    cx.simulate_input("#");
    cx.simulate_keystrokes("end enter");
    cx.simulate_input("／");
    cx.simulate_keystrokes("enter left down enter down down enter");
    cx.simulate_input("港");
    cx.simulate_keystrokes("enter enter");
    cx.simulate_input("1/2 https://a.b/c");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("/");
    cx.simulate_keystrokes("right escape escape");
    cx.simulate_input("abc");
    assert_eq!(text(&editor, &cx), "## 海\n- [ ] 港\n1/2 https://a.b/c\n/abc");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("/");
    cx.simulate_keystrokes("down down down down right down enter");
    editor.update(&mut cx, |editor, cx| {
        let block = editor.page.head().block;
        assert!(editor.page.is_empty_image(block));
        assert_eq!(editor.blocks()[block].kind, BlockKind::Image { key: "#p50".into() });
        editor.change(cx, |page| page.fill_image(block, "photo".into()));
        assert!(!editor.page.is_empty_image(block));
        assert_eq!(
            editor.blocks()[block].kind,
            BlockKind::Image {
                key: "photo#p50".into()
            }
        );
        editor.undo(cx);
        assert!(editor.page.is_empty_image(block));
        assert_eq!(editor.blocks()[block].kind, BlockKind::Image { key: "#p50".into() });
    });
}

#[gpui::test]
fn plain_image_command_leaves_a_fillable_slot(cx: &mut TestAppContext) {
    let (editor, events, mut cx) = open_with(
        "",
        |editor| {
            editor
                .image_sizes(&[ImageSize {
                    suffix: "#p50",
                    percent: 50,
                }])
                .simple_image_slot()
                .live_markdown(MarkdownLabels {
                    list: "List".into(),
                    style: "Style".into(),
                    bold: "Bold".into(),
                    strike: "Strike".into(),
                    link: "Link".into(),
                    back: "Back".into(),
                })
        },
        cx,
    );
    cx.simulate_input("/Image");
    cx.simulate_keystrokes("enter");
    assert!(editor.read_with(&cx, |e, _| e.page.is_empty_image(0)));
    assert!(
        !events
            .borrow()
            .iter()
            .any(|e| matches!(e, PageEditorEvent::FillImage(_)))
    );
    cx.simulate_input("caption");
    editor.update(&mut cx, |editor, cx| {
        let request = editor.reserve_image(0, None);
        editor.fill_image(request, "photo".into(), cx);
        assert_eq!(
            editor.blocks(),
            &[Block::new(BlockKind::Image { key: "photo".into() }, "caption")]
        );
        editor.undo(cx);
        assert!(editor.page.is_empty_image(0));
    });
}

#[gpui::test]
fn replacing_an_image_keeps_its_width_and_ignores_late_picks(cx: &mut TestAppContext) {
    let (editor, _, mut cx) = open_with(
        "",
        |editor| editor.image_resizing(|_| Some(35), |key, n| format!("{key}#p{}", n.unwrap())),
        cx,
    );
    editor.update(&mut cx, |editor, cx| {
        let photo = |key: &str| Block::new(BlockKind::Image { key: key.into() }, "caption");
        let old = "harbor#p35#crop";
        editor.set_blocks(vec![photo(old)], cx);
        let first = editor.reserve_image(0, Some(old.into()));
        let second = editor.reserve_image(0, Some(old.into()));
        editor.fill_image(first, "late".into(), cx);
        assert_eq!(editor.blocks(), &[photo(old)]);
        editor.fill_image(second, "sky".into(), cx);
        assert_eq!(editor.blocks(), &[photo("sky#p35")]);
        editor.undo(cx);
        assert_eq!(editor.blocks(), &[photo(old)]);
        let pending = editor.reserve_image(0, Some(old.into()));
        editor.set_blocks(vec![photo("different")], cx);
        editor.fill_image(pending, "late".into(), cx);
        assert_eq!(editor.blocks(), &[photo("different")]);
    });
}

#[gpui::test]
fn a_section_from_another_view_uses_one_undo_step(cx: &mut TestAppContext) {
    let (editor, _, mut cx) = open("First", cx);
    editor.update(&mut cx, |editor, cx| {
        editor.append_blocks(
            vec![Block::new(BlockKind::Heading(2), "Second"), Block::text("Body")],
            cx,
        );
        assert_eq!(editor.blocks().len(), 3);
        editor.reveal_block(1, cx);
        assert_eq!(editor.page.head().block, 1);
        editor.undo(cx);
        assert_eq!(editor.blocks(), &[Block::text("First")]);
    });
}

#[test]
fn a_move_and_its_inverse_keep_row_order() {
    let mut page = Page::new();
    page.set_blocks(["A", "B", "C", "D"].map(Block::text).to_vec());
    page.move_rows(1..2, 4);
    assert_eq!(page.blocks()[3].line.text, "B");
    page.undo();
    assert_eq!(page.blocks()[1].line.text, "B");
    page.redo();
    page.drop_rows(3..4, grid::Landing::Before(1));
    assert_eq!(page.blocks()[1].line.text, "B");
}

#[test]
fn title_and_add_button_preserve_following_blocks_and_empty_lines() {
    let mut page = Page::new();
    page.set_blocks(vec![Block::text("abc")]);
    page.enter_body(Some("弟"));
    assert_eq!(page.head(), page::Pos::text(0, 0));
    page.insert_after(0, Block::default());
    page.insert_after(1, Block::default());
    assert_eq!(page.head(), page::Pos::text(2, 0));
    page.enter_body(None);
    assert_eq!(page.head(), page::Pos::text(0, 0));
    assert_eq!(page.blocks(), &["弟", "", "", "abc"].map(Block::text));
}
