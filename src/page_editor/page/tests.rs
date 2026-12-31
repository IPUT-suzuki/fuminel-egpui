use super::super::content::LineColor;
use super::*;

/// A page of these rows, written as Markdown, with the cursor at `cursor`: a row and an offset in it.
fn page(text: &str, cursor: (usize, usize)) -> Page {
    let mut page = Page::new();
    page.set_blocks(markdown::read(text));
    page.select(Pos::text(cursor.0, cursor.1), false);
    page
}

fn text(page: &Page) -> String {
    markdown::write(page.blocks())
}

fn at(page: &Page) -> (usize, usize) {
    assert!(page.selection.is_empty(), "{:?}", page.selection);
    (page.head().block, page.head().offset)
}

fn select(page: &mut Page, from: (usize, usize), to: (usize, usize)) {
    page.select(Pos::text(from.0, from.1), false);
    page.select(Pos::text(to.0, to.1), true);
}

fn cell(block: usize, row: usize, column: usize, offset: usize) -> Pos {
    Pos {
        block,
        field: Field::Cell(row, column),
        offset,
    }
}

/// Types each character as a key does.
fn keys(page: &mut Page, text: &str) {
    for c in text.chars() {
        let written = page.write(None, &c.to_string());
        page.apply_mark(written);
    }
}

#[test]
fn enter_splits_a_row_with_its_looks_and_goes_on_with_a_list() {
    let mut p = page("a**bcd**e", (0, 3));
    p.enter();
    assert_eq!((text(&p).as_str(), at(&p)), ("a**bc**\n**d**e", (1, 0)));

    let mut p = page("- [x] ab", (0, 1));
    p.enter();
    assert_eq!(text(&p), "- [x] a\n- [ ] b");
    // On an empty item, out of the list.
    let mut p = page("- a\n  - ", (1, 0));
    p.enter();
    assert_eq!((text(&p).as_str(), at(&p)), ("- a\n", (1, 0)));
    // At the start of a heading, a row above it: the heading stays one.
    let mut p = page("# ab", (0, 0));
    p.enter();
    assert_eq!((text(&p).as_str(), at(&p)), ("\n# ab", (1, 0)));
    let mut p = page("# ab", (0, 2));
    p.enter();
    keys(&mut p, "c");
    assert_eq!(text(&p), "# ab\nc");
}

#[test]
fn backspace_at_the_start_makes_a_text_then_joins() {
    let mut p = page("a**b**\n  - ~~c~~d", (1, 0));
    p.delete(false, Reach::Character);
    assert_eq!((text(&p).as_str(), at(&p)), ("a**b**\n~~c~~d", (1, 0)));
    p.delete(false, Reach::Character);
    assert_eq!((text(&p).as_str(), at(&p)), ("a**b**~~c~~d", (0, 2)));
    p.undo();
    p.undo();
    assert_eq!((text(&p).as_str(), at(&p)), ("a**b**\n  - ~~c~~d", (1, 0)));
    // A divider before it goes, and a table only gets the cursor.
    let mut p = page("---\na", (1, 0));
    p.delete(false, Reach::Character);
    assert_eq!((text(&p).as_str(), at(&p)), ("a", (0, 0)));
    let mut p = page("| a | b |\n| --- | --- |\nc", (1, 0));
    p.delete(false, Reach::Character);
    assert_eq!(p.head(), cell(0, 0, 1, 1));
    // Delete at the end joins from there.
    let mut p = page("a\n- b", (0, 1));
    p.delete(true, Reach::Character);
    assert_eq!((text(&p).as_str(), at(&p)), ("ab", (0, 1)));
}

#[test]
fn what_is_selected_across_rows_is_deleted_and_typed_over_in_one_step() {
    let rows = "# ab\n---\n| x |\n| --- |\n- cd";
    let mut p = page(rows, (0, 0));
    select(&mut p, (0, 1), (3, 1));
    keys(&mut p, "z");
    assert_eq!((text(&p).as_str(), at(&p)), ("# azd", (0, 2)));
    p.undo();
    assert_eq!(text(&p), rows);
    assert_eq!(p.selection().ordered(), (Pos::text(0, 1), Pos::text(3, 1)));
    // With nothing left of the first row, the last one stays what it was.
    select(&mut p, (3, 1), (0, 0));
    p.delete(false, Reach::Character);
    assert_eq!((text(&p).as_str(), at(&p)), ("- d", (0, 0)));
    p.undo();
    p.select_all();
    p.delete(false, Reach::Character);
    assert_eq!(p.blocks(), [Block::default()]);
}

#[test]
fn characters_are_deleted_whole() {
    let family = "👨‍👩‍👧";
    let mut p = page(&format!("a{family}e\u{301}"), (0, 1 + family.len() + 3));
    p.delete(false, Reach::Character);
    assert_eq!(text(&p), format!("a{family}"));
    p.step(false, Reach::Character, false);
    assert_eq!(at(&p), (0, 1));
    p.delete(true, Reach::Character);
    assert_eq!(text(&p), "a");
}

#[test]
fn a_mark_typed_at_the_start_is_a_step_of_its_own() {
    for (typed, kind) in [
        ("# ", BlockKind::Heading(1)),
        ("＃＃＃　", BlockKind::Heading(3)),
        ("・　", BlockKind::Bullet),
        ("1. ", BlockKind::Numbered),
        ("[] ", BlockKind::Todo(false)),
        ("＞　", BlockKind::Quote),
    ] {
        let mut p = page("題", (0, 0));
        keys(&mut p, typed);
        assert_eq!(p.blocks(), [Block::new(kind, "題")], "{typed}");
        assert_eq!(at(&p), (0, 0));
        p.undo();
        assert_eq!(p.blocks(), [Block::text(format!("{typed}題"))]);
        assert_eq!(at(&p), (0, typed.len()));
    }
    let mut p = page("", (0, 0));
    keys(&mut p, "---a");
    assert_eq!(text(&p), "---\na");
}

#[test]
fn what_the_ime_composes_is_not_in_the_history_until_it_is_committed() {
    let mut p = page("甲乙", (0, 3));
    for composed in ["k", "か", "かん"] {
        p.compose(None, composed, None);
        assert_eq!(p.blocks()[0].line.text, format!("甲{composed}乙"));
        assert!(!p.can_undo());
    }
    p.undo();
    assert_eq!(text(&p), "甲かん乙");
    p.write(None, "漢");
    assert_eq!((text(&p).as_str(), at(&p)), ("甲漢乙", (0, 6)));
    p.undo();
    assert_eq!(text(&p), "甲乙");
    // Given up, it leaves nothing.
    p.compose(None, "か", None);
    p.compose(None, "", None);
    assert!(!p.is_composing() && !p.can_undo() && p.can_redo());

    // Over a selection: both are one step.
    select(&mut p, (0, 0), (0, 6));
    p.compose(None, "あ", None);
    p.write(None, "亜");
    assert_eq!(text(&p), "亜");
    p.undo();
    assert_eq!(text(&p), "甲乙");
}

// A press elsewhere while composing: the text composed stays where it is and is not written twice.
#[test]
fn a_composition_goes_on_where_it_is_when_the_cursor_is_put_elsewhere() {
    let mut p = page("あ\nいう", (0, 3));
    p.compose(None, "か", None);
    p.select(Pos::text(1, 3), false);
    assert_eq!((p.ime_field(), p.marked()), ((0, Field::Text), Some(3..6)));
    p.compose(None, "かん", None);
    assert_eq!(text(&p), "あかん\nいう");
    p.select(Pos::text(1, 3), false);
    p.write(None, "感");
    assert_eq!((text(&p).as_str(), at(&p)), ("あ感\nいう", (1, 3)));
    // In the same text, after it.
    p.compose(None, "きゃ", None);
    p.select(Pos::text(1, 12), false);
    p.write(None, "客");
    assert_eq!((text(&p).as_str(), at(&p)), ("あ感\nい客う", (1, 9)));
    p.undo();
    p.undo();
    assert_eq!(text(&p), "あ\nいう");
}

#[test]
fn a_mark_is_seen_when_the_ime_commits_it() {
    let mut p = page("", (0, 0));
    p.compose(None, "＃　みだし", None);
    let written = p.write(None, "＃　見出し");
    p.apply_mark(written);
    assert_eq!(p.blocks(), [Block::new(BlockKind::Heading(1), "見出し")]);
    assert_eq!(at(&p), (0, 9));
}

#[test]
fn the_ime_counts_in_the_text_the_cursor_is_in() {
    let mut p = page("x\n| 😀b | c |\n| --- | --- |", (0, 0));
    p.select(cell(1, 0, 0, 5), false);
    p.compose(None, "か😀", Some(1..3));
    assert_eq!(p.selection().ordered(), (cell(1, 0, 0, 8), cell(1, 0, 0, 12)));
    p.write(Some(2..6), "z");
    assert_eq!(text(&p), "x\n| 😀z | c |\n| --- | --- |");
    // Something selected across rows is deleted, whatever place the IME names.
    let mut p = page("ab\ncd", (0, 0));
    select(&mut p, (0, 1), (1, 1));
    p.write(Some(1..1), "");
    assert_eq!(text(&p), "ad");
}

#[test]
fn typing_is_taken_back_by_phrases_and_deleting_at_once() {
    let mut p = page("", (0, 0));
    keys(&mut p, "ab, cd");
    p.undo();
    assert_eq!(text(&p), "ab, ");
    p.undo();
    assert_eq!(text(&p), "ab,");
    p.redo();
    p.redo();
    assert_eq!((text(&p).as_str(), at(&p)), ("ab, cd", (0, 6)));
    p.delete(false, Reach::Character);
    p.delete(false, Reach::Character);
    p.undo();
    assert_eq!(text(&p), "ab, cd");
    // The cursor went elsewhere in between: two steps.
    keys(&mut p, "e");
    p.select(Pos::text(0, 0), false);
    keys(&mut p, "f");
    p.undo();
    assert_eq!(text(&p), "ab, cde");
}

#[test]
fn a_change_from_elsewhere_stays_when_the_users_is_taken_back() {
    let mut p = page("a\nb\nc", (1, 1));
    keys(&mut p, "x");
    // A row put in above, and the last one changed.
    p.set_blocks(markdown::read("new\na\nbx\nC"));
    assert_eq!(at(&p), (2, 2));
    p.undo();
    assert_eq!((text(&p).as_str(), at(&p)), ("new\na\nb\nC", (2, 1)));
    p.set_blocks(markdown::read("a\nb\nC"));
    p.redo();
    assert_eq!((text(&p).as_str(), at(&p)), ("a\nbx\nC", (1, 2)));
    // The same row changed too: the step is let go rather than undone over it.
    p.set_blocks(markdown::read("a\nybx\nC"));
    assert_eq!(at(&p), (1, 3));
    assert!(!p.can_undo());
    // The page as it is changes nothing.
    keys(&mut p, "z");
    p.set_blocks(p.blocks().to_vec());
    assert!(p.can_undo());
}

#[test]
fn a_selection_and_a_composition_keep_to_their_text() {
    let mut p = page("ab\ncd\nef", (0, 0));
    select(&mut p, (2, 1), (1, 1));
    p.set_blocks(markdown::read("x\nab\nycd\nef"));
    let kept = p.selection();
    assert_eq!((kept.anchor, kept.head), (Pos::text(3, 1), Pos::text(2, 2)));

    let mut p = page("ab\ncd", (1, 1));
    p.compose(None, "か", None);
    let mut rows = markdown::read("x\nab\ncかd!");
    p.set_blocks(rows.clone());
    assert_eq!((p.ime_field(), p.marked()), ((2, Field::Text), Some(1..4)));
    p.write(None, "花");
    assert_eq!(text(&p), "x\nab\nc花d!");
    p.undo();
    assert_eq!(text(&p), "x\nab\ncd!");
    // The text composed is not in what came: the composition ends, and is not written twice.
    p.compose(None, "か", None);
    rows[2] = Block::text("cd");
    p.set_blocks(rows);
    assert!(!p.is_composing());
    assert_eq!(text(&p), "x\nab\ncd");
}

#[test]
fn undo_goes_back_through_any_mix_of_edits() {
    let mut p = page("a\n- b\n| c | d |\n| --- | --- |\n> e", (0, 1));
    let mut seen = vec![text(&p)];
    let edits: [fn(&mut Page); 11] = [
        |p| p.enter(),
        |p| p.move_rows(1..2, 4),
        |p| p.edit_table(1, TableEdit::ColumnLeft),
        |p| p.edit_table(2, TableEdit::RowAbove),
        |p| p.duplicate(1..3),
        |p| p.set_kind(0..3, &BlockKind::Heading(2)),
        |p| p.insert_row(Block::new(BlockKind::Divider, "")),
        |p| p.paste(markdown::read("x\n- y\nz")),
        |p| p.delete_rows(0..2),
        |p| {
            p.select_all();
            p.toggle_style(&LineStyle::Bold);
        },
        |p| {
            p.select_all();
            p.delete(false, Reach::Character);
        },
    ];
    for edit in edits {
        edit(&mut p);
        if *seen.last().unwrap() != text(&p) {
            seen.push(text(&p));
        }
    }
    assert!(seen.len() > 9);
    let steps = seen.len() - 1;
    for before in seen[..steps].iter().rev() {
        p.undo();
        assert_eq!(text(&p), *before);
    }
    for after in &seen[1..] {
        p.redo();
        assert_eq!(text(&p), *after);
    }
}

#[test]
fn a_look_goes_on_everything_selected_and_off_again() {
    let mut p = page("abc\n| d |\n| --- |\ne", (0, 0));
    select(&mut p, (0, 1), (2, 1));
    p.toggle_style(&LineStyle::Bold);
    assert_eq!(text(&p), "a**bc**\n| **d** |\n| --- |\n**e**");
    assert!(p.is_styled(&LineStyle::Bold));
    p.toggle_style(&LineStyle::Bold);
    assert_eq!(text(&p), "abc\n| d |\n| --- |\ne");
    p.set_link("to");
    assert!(p.is_linked() && text(&p).starts_with("a[bc](to)"));
    p.clear_link();
    p.toggle_style(&LineStyle::Color(LineColor::Red));
    p.toggle_style(&LineStyle::Color(LineColor::Blue));
    assert!(p.is_styled(&LineStyle::Color(LineColor::Blue)));
    p.clear_color();
    assert!(p.blocks().iter().all(|block| block.line.marks.is_empty()));
}

#[test]
fn a_text_becomes_a_hint_and_comes_back() {
    let mut p = page("a**b**\n---", (0, 1));
    p.set_kind(0..1, &BlockKind::Heading(1));
    let before = p.blocks().to_vec();
    assert!(p.can_hide_text(&(0..2)) && !p.can_show_hint(&(0..2)));
    p.hide_text(0..2);
    assert_eq!(
        (p.text_of(0, Field::Text), p.blocks()[0].hint.as_str(), at(&p)),
        ("", "ab", (0, 0))
    );
    assert!(!p.can_hide_text(&(0..2)) && p.can_show_hint(&(0..2)));
    p.show_hint(0..2);
    assert_eq!((p.text_of(0, Field::Text), p.blocks()[0].hint.as_str()), ("ab", ""));
    p.undo();
    p.undo();
    assert_eq!(p.blocks(), before);
    let image = BlockKind::Image { key: "k".into() };
    for kind in [image, BlockKind::Property { name: "n".into() }] {
        p.set_blocks(vec![Block::new(kind.clone(), "c")]);
        p.hide_text(0..1);
        assert_eq!((&p.blocks()[0].kind, p.blocks()[0].hint.as_str()), (&kind, "c"));
    }
}

#[test]
fn a_paste_comes_as_rows_at_the_cursor() {
    let mut p = page("abcd", (0, 2));
    p.paste(markdown::read("x\n- y"));
    assert_eq!((text(&p).as_str(), at(&p)), ("abx\n- ycd", (1, 1)));
    let mut p = page("", (0, 0));
    p.paste(markdown::read("# x\n---"));
    assert_eq!(text(&p), "# x\n---");
    // One line goes in the text.
    let mut p = page("- ab", (0, 1));
    p.paste(markdown::read("**x**"));
    assert_eq!((text(&p).as_str(), at(&p)), ("- a**x**b", (0, 2)));
    // A cell holds no rows.
    let mut p = page("| a |\n| --- |", (0, 0));
    p.select(cell(0, 0, 0, 1), false);
    p.paste(markdown::read("- x\ny"));
    assert_eq!(text(&p), "| ax y |\n| --- |");
}

#[test]
fn copying_gives_what_is_selected() {
    let mut p = page("# abc\n- [x] d\n- ef", (0, 0));
    select(&mut p, (0, 1), (2, 1));
    assert_eq!(markdown::write(&p.selected_blocks()), "bc\n- [x] d\n- e");
    select(&mut p, (2, 2), (2, 1));
    assert_eq!(markdown::write(&p.selected_blocks()), "f");
}

#[test]
fn rows_move_together_with_what_is_selected() {
    let mut p = page("a\nb\nc\nd\ne", (0, 0));
    select(&mut p, (1, 0), (2, 1));
    let rows = p.rows_with(2);
    assert_eq!(rows, 1..3);
    p.move_rows(rows, 5);
    assert_eq!(text(&p), "a\nd\ne\nb\nc");
    assert_eq!(p.selection().ordered(), (Pos::text(3, 0), Pos::text(4, 1)));
    p.move_rows(3..5, 0);
    assert_eq!(text(&p), "b\nc\na\nd\ne");
    assert_eq!(p.selection().ordered(), (Pos::text(0, 0), Pos::text(1, 1)));
    p.move_rows(0..2, 2);
    assert_eq!(text(&p), "b\nc\na\nd\ne");
}

#[test]
fn tab_goes_through_the_cells_and_indents_a_list() {
    let mut p = page("| a | b |\n| --- | --- |\n| c | d |\nx\n- y", (1, 0));
    p.select(cell(0, 0, 1, 1), false);
    assert!(p.tab(false));
    assert_eq!(p.head(), cell(0, 1, 0, 1));
    assert!(p.tab(true));
    assert_eq!(p.head(), cell(0, 0, 1, 1));
    p.edit_table(0, TableEdit::DeleteColumn);
    p.edit_table(0, TableEdit::DeleteRow);
    assert!(!p.can_edit_table(0, TableEdit::DeleteRow) && !p.can_edit_table(0, TableEdit::DeleteColumn));
    assert_eq!(p.head(), cell(0, 0, 0, 1));
    p.select(Pos::text(1, 0), false);
    assert!(!p.tab(false));
    p.select(Pos::text(2, 0), false);
    assert!(p.tab(false));
    assert_eq!(p.blocks()[2].depth, 1);
}

#[test]
fn live_marks_convert_only_complete_spans_and_keep_the_next_character_plain() {
    let mut p = page("", (0, 0));
    p.live = true;
    keys(&mut p, "## 海");
    assert_eq!(p.blocks()[0], Block::text("## 海"));
    p.enter();
    keys(&mut p, "港**南**から~~北~~へ、[[港町]]。");
    let line = &p.blocks()[1].line;
    assert_eq!(line.text, "港南から北へ、港町。");
    assert_eq!(
        line.marks,
        vec![
            (3..6, LineStyle::Bold),
            (12..15, LineStyle::Strikethrough),
            (21..27, LineStyle::Link("wiki:港町".into()))
        ]
    );
    assert_eq!(text(&p), "## 海\n港**南**から~~北~~へ、[[港町]]。");
    p.enter();
    let range = p.write(None, "- [ ] 船");
    p.apply_mark(range);
    assert_eq!(p.blocks()[2], Block::new(BlockKind::Todo(false), "船"));
}

#[test]
fn live_marks_wait_for_ime_commit_and_can_be_undone() {
    let mut p = page("", (0, 0));
    p.live = true;
    p.compose(None, "**朝**", None);
    assert!(p.blocks()[0].line.marks.is_empty());
    let range = p.commit().unwrap();
    p.apply_mark(range);
    assert_eq!(p.blocks()[0].line.text, "朝");
    p.undo();
    assert_eq!(p.blocks()[0].line.text, "**朝**");
    p.redo();
    assert_eq!(at(&p), (0, 3));
    p.start_style(LineStyle::Strikethrough);
    keys(&mut p, "夜");
    p.enter();
    assert_eq!(text(&p), "**朝**~~夜~~\n");
}

#[test]
fn live_heading_edits_keep_offsets_styles_and_undo_in_the_same_text() {
    let mut p = Page::new();
    p.live = true;
    let original = markdown::read("## **海**の町\n港");
    p.set_blocks(original.clone());
    assert_eq!(p.blocks()[0].line.text, "## 海の町");
    p.select(Pos::text(0, 3), false);
    p.set_kind(0..1, &BlockKind::Heading(1));
    assert_eq!(at(&p), (0, 2));
    assert_eq!(text(&p), "# **海**の町\n港");
    p.set_kind(0..1, &BlockKind::Text);
    assert_eq!(at(&p), (0, 0));
    assert_eq!(text(&p), "**海**の町\n港");
    p.undo();
    p.undo();
    assert_eq!(at(&p), (0, 3));
    let mut row = p.blocks()[0].clone();
    assert_eq!(markdown::restore_heading(&mut row), 3);
    assert_eq!(row, original[0]);
}

#[test]
fn image_layout_is_per_occurrence_and_undoable() {
    let image = Block::new(BlockKind::Image { key: "map".into() }, "港");
    let mut page = Page::new();
    page.set_blocks(vec![image.clone(), image.clone()]);
    page.replace_image(1, "map", "map#square".into());
    assert_eq!(page.blocks()[0], image);
    assert_eq!(page.blocks()[1].line.text, "港");
    page.replace_image(1, "map", "map#wide".into());
    assert_eq!(
        page.blocks()[1].kind,
        BlockKind::Image {
            key: "map#square".into()
        }
    );
    page.undo();
    assert_eq!(page.blocks()[1], image);
}
