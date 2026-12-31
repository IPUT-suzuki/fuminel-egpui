//! A page as Markdown: what copying gives, what pasting reads, and the marks typed at the start of a row.

use std::ops::Range;

use super::content::{Block, BlockKind, Line, LineStyle, numbers};
use super::page::MAX_DEPTH;

/// The rows as text. Colors have no Markdown and are left out.
pub(super) fn write(blocks: &[Block]) -> String {
    let numbers = numbers(blocks);
    let rows = blocks.iter().zip(numbers).map(|(block, number)| {
        let line = write_line(&block.line);
        let indent = "  ".repeat(if block.kind.is_list() { block.depth.into() } else { 0 });
        match &block.kind {
            BlockKind::Text => line,
            BlockKind::Heading(level) => format!("{} {line}", "#".repeat((*level).clamp(1, 6).into())),
            BlockKind::Bullet => format!("{indent}- {line}"),
            BlockKind::Numbered => format!("{indent}{number}. {line}"),
            BlockKind::Todo(done) => format!("{indent}- [{}] {line}", if *done { "x" } else { " " }),
            BlockKind::Quote => format!("> {line}"),
            BlockKind::Divider => "---".into(),
            BlockKind::Property { name } => format!("{name}: {line}"),
            BlockKind::Image { key } => format!("![{line}]({key})"),
            BlockKind::Table { rows } => {
                let mut lines: Vec<String> = rows
                    .iter()
                    .map(|row| {
                        let cells: Vec<_> = row.iter().map(|cell| write_line(cell).replace('|', "\\|")).collect();
                        format!("| {} |", cells.join(" | "))
                    })
                    .collect();
                lines.insert(1, format!("|{}", " --- |".repeat(rows[0].len())));
                lines.join("\n")
            }
        }
    });
    rows.collect::<Vec<_>>().join("\n")
}

fn write_line(line: &Line) -> String {
    let marks: Vec<_> = line
        .marks
        .iter()
        .filter_map(|(range, style)| {
            let (open, close) = match style {
                LineStyle::Bold => ("**", "**".to_owned()),
                LineStyle::Strikethrough => ("~~", "~~".to_owned()),
                LineStyle::Link(target) if target.strip_prefix("wiki:") == line.text.get(range.clone()) => {
                    ("[[", "]]".to_owned())
                }
                LineStyle::Link(target) => ("[", format!("]({target})")),
                LineStyle::Color(_) => return None,
            };
            Some((range, open, close))
        })
        .collect();
    let mut places: Vec<usize> = marks.iter().flat_map(|(range, ..)| [range.start, range.end]).collect();
    places.extend([0, line.text.len()]);
    places.sort_unstable();
    places.dedup();
    let mut text = String::new();
    // The marks open now, from the outermost. One that ends inside another closes that too, which opens again.
    let mut open: Vec<usize> = Vec::new();
    for (index, &place) in places.iter().enumerate() {
        if let Some(outermost) = open.iter().position(|&mark| marks[mark].0.end == place) {
            for mark in open.drain(outermost..).rev() {
                text.push_str(&marks[mark].2);
            }
        }
        let mut starting: Vec<usize> = (0..marks.len())
            .filter(|mark| marks[*mark].0.contains(&place) && !open.contains(mark))
            .collect();
        starting.sort_by_key(|&mark| std::cmp::Reverse(marks[mark].0.end));
        for mark in starting {
            text.push_str(marks[mark].1);
            open.push(mark);
        }
        if let Some(&next) = places.get(index + 1) {
            text.push_str(&line.text[place..next]);
        }
    }
    text
}

/// The rows of a text pasted: one for each of its lines, of the kind the mark at its start says.
pub(super) fn read(text: &str) -> Vec<Block> {
    let mut lines = text.strip_suffix('\n').unwrap_or(text).lines().peekable();
    let mut blocks = Vec::new();
    while let Some(line) = lines.next() {
        if let (Some(heading), Some(rule)) = (cells(line), lines.peek().and_then(|line| cells(line)))
            && rule.iter().all(|cell| is_rule(cell))
        {
            lines.next();
            let mut rows = vec![heading];
            while let Some(row) = lines.peek().and_then(|line| cells(line)) {
                rows.push(row);
                lines.next();
            }
            let rows = rows
                .into_iter()
                .map(|row| row.iter().map(|cell| read_line(cell)).collect())
                .collect();
            blocks.push(Block::new(BlockKind::Table { rows }, ""));
        } else {
            blocks.push(read_row(line));
        }
    }
    blocks.iter_mut().for_each(Block::tidy);
    blocks
}

/// The cells of a line of a table.
fn cells(line: &str) -> Option<Vec<String>> {
    let inside = line.trim().strip_prefix('|')?.strip_suffix('|')?;
    let mut cells = vec![String::new()];
    let mut escaped = false;
    for c in inside.chars() {
        match c {
            '|' if escaped => {
                cells.last_mut()?.pop();
                cells.last_mut()?.push('|');
            }
            '|' => cells.push(String::new()),
            _ => cells.last_mut()?.push(c),
        }
        escaped = c == '\\' && !escaped;
    }
    Some(cells.iter().map(|cell| cell.trim().to_owned()).collect())
}

fn is_rule(cell: &str) -> bool {
    let dashes = cell.trim_matches(':');
    !dashes.is_empty() && dashes.chars().all(|c| c == '-')
}

fn read_row(line: &str) -> Block {
    let text = line.trim_start_matches([' ', '\t']);
    if is_divider(text.trim_end()) {
        return Block::new(BlockKind::Divider, "");
    }
    let Some((mut kind, mut mark)) = mark(text) else {
        return Block::new(BlockKind::Text, read_line(line));
    };
    // `- [ ] ` is the mark of something to do.
    if kind == BlockKind::Bullet
        && let Some((todo @ BlockKind::Todo(_), after)) = self::mark(&text[mark..])
    {
        (kind, mark) = (todo, mark + after);
    }
    let indent: usize = line[..line.len() - text.len()]
        .chars()
        .map(|c| if c == '\t' { 2 } else { 1 })
        .sum();
    Block {
        depth: if kind.is_list() {
            (indent / 2).min(MAX_DEPTH.into()) as u8
        } else {
            0
        },
        ..Block::new(kind, read_line(&text[mark..]))
    }
}

/// Reads the looks in a line: a mark that has no end is a part of the text. So is the `*` of italics, which the page has
/// not.
pub(super) fn read_line(text: &str) -> Line {
    let mut line = Line::default();
    let mut rest = text;
    while !rest.is_empty() {
        let part = [("**", LineStyle::Bold), ("~~", LineStyle::Strikethrough)]
            .into_iter()
            .find_map(|(mark, style)| {
                let (inside, after) = enclosed(rest, mark)?;
                Some((read_line(inside), style, after))
            })
            .or_else(|| {
                let (name, after) = rest.strip_prefix("[[")?.split_once("]]")?;
                let name = name.trim();
                (!name.is_empty() && !name.contains(['[', ']']))
                    .then(|| (Line::from(name), LineStyle::Link(format!("wiki:{name}")), after))
            })
            .or_else(|| {
                let (name, after) = rest.strip_prefix('[')?.split_once("](")?;
                let (target, after) = after.split_once(')')?;
                (!name.is_empty() && !name.contains('[') && !target.is_empty())
                    .then(|| (read_line(name), LineStyle::Link(target.to_owned()), after))
            });
        if let Some((mut part, style, after)) = part {
            part.add(0..part.text.len(), style);
            line.append(&part);
            rest = after;
        } else {
            // Up to where the next mark may be.
            let first = rest.chars().next().map_or(0, char::len_utf8);
            let next = rest[first..].find(['*', '~', '[']).map_or(rest.len(), |at| at + first);
            line.append(&rest[..next].into());
            rest = &rest[next..];
        }
    }
    line
}

/// What is between `mark` at the start of a text and the next one, and what is after that.
fn enclosed<'a>(text: &'a str, mark: &str) -> Option<(&'a str, &'a str)> {
    let inside = text.strip_prefix(mark)?;
    let end = inside.find(mark)?;
    // The end of `**` is the last two of `***`.
    let end = if inside[end..].starts_with("***") { end + 1 } else { end };
    let part = &inside[..end];
    let closes = !part.is_empty() && !part.starts_with(char::is_whitespace) && !part.ends_with(char::is_whitespace);
    closes.then(|| (part, &inside[end + mark.len()..]))
}

/// A character of a mark, as it is typed on an English keyboard.
fn plain(c: char) -> char {
    match c {
        '＃' => '#',
        '＞' => '>',
        '・' | '－' | '−' => '-',
        '＊' => '*',
        '［' => '[',
        '］' => ']',
        '．' => '.',
        '　' => ' ',
        'ｘ' | 'X' => 'x',
        '０'..='９' => char::from(b'0' + (c as u32 - '０' as u32) as u8),
        _ => c,
    }
}

fn is_divider(text: &str) -> bool {
    text.chars().count() == 3 && text.chars().all(|c| plain(c) == '-' && c != '・')
}

/// The mark at the start of a row, with the space after it: the kind it is of and its length.
fn mark(text: &str) -> Option<(BlockKind, usize)> {
    let start: String = text.chars().take(6).map(plain).collect();
    let (kind, length) = [
        ("# ", BlockKind::Heading(1)),
        ("## ", BlockKind::Heading(2)),
        ("### ", BlockKind::Heading(3)),
        ("#### ", BlockKind::Heading(4)),
        ("##### ", BlockKind::Heading(5)),
        ("###### ", BlockKind::Heading(6)),
        ("- ", BlockKind::Bullet),
        ("* ", BlockKind::Bullet),
        ("> ", BlockKind::Quote),
        ("[] ", BlockKind::Todo(false)),
        ("[ ] ", BlockKind::Todo(false)),
        ("[x] ", BlockKind::Todo(true)),
    ]
    .into_iter()
    .find(|(mark, _)| start.starts_with(mark))
    .map(|(mark, kind)| (kind, mark.len()))
    .or_else(|| {
        let digits = start.chars().take_while(char::is_ascii_digit).count();
        ((1..=3).contains(&digits) && start[digits..].starts_with(". ")).then_some((BlockKind::Numbered, digits + 2))
    })?;
    Some((kind, text.chars().take(length).map(char::len_utf8).sum()))
}

/// Live headings keep the prefix in the editable text, so it participates in selection, IME and undo.
pub(super) fn expose_heading(row: &mut Block) -> usize {
    let BlockKind::Heading(level) = row.kind else { return 0 };
    let prefix = Line::from(format!("{} ", "#".repeat(level.clamp(1, 6).into())));
    row.line.replace(0..0, &prefix);
    row.kind = BlockKind::Text;
    prefix.text.len()
}

/// Restore the public representation, with any inline styles relative to the title again.
pub(super) fn restore_heading(row: &mut Block) -> usize {
    if row.kind != BlockKind::Text || !row.line.text.starts_with(['#', '＃']) {
        return 0;
    }
    let Some((kind @ BlockKind::Heading(_), len)) = mark(&row.line.text) else {
        return 0;
    };
    row.line.replace(0..len, &Line::default());
    row.kind = kind;
    len
}

/// The kind a row becomes by the mark whose end was just `written`, and the length of the mark.
pub(super) fn typed_mark(row: &Block, written: &Range<usize>) -> Option<(BlockKind, usize)> {
    let text = &row.line.text;
    let from_text = row.kind == BlockKind::Text;
    if from_text && is_divider(text) && written.contains(&(text.len() - 1)) {
        return Some((BlockKind::Divider, text.len()));
    }
    let (kind, length) = mark(text)?;
    if kind == BlockKind::Bullet
        && let Some((todo @ BlockKind::Todo(_), more)) = self::mark(&text[length..])
        && written.contains(&(length + more - 1))
    {
        return Some((todo, length + more));
    }
    let ends = written.contains(&(length - 1));
    (ends && kind != row.kind && (from_text || (row.kind.is_list() && kind.is_list()))).then_some((kind, length))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_comes_back_from_its_text() {
        let text = "# 題\n## 節\n### 項\n本文**太字**と~~消す~~と[行き先](to)\n\n- 一\n  - 二\n1. あ\n  1. い\n2. う\n\
                    - [ ] まだ\n- [x] 済み\n> 引用\n---\n| 名 | 値 |\n| --- | --- |\n| a\\|b | **c** |";
        let blocks = read(text);
        assert_eq!(write(&blocks), text);
        let kinds: Vec<_> = blocks.iter().map(|block| (&block.kind, block.depth)).collect();
        assert_eq!(kinds[6], (&BlockKind::Bullet, 1));
        assert_eq!(kinds[11], (&BlockKind::Todo(true), 0));
        assert_eq!(kinds[13], (&BlockKind::Divider, 0));
        let BlockKind::Table { rows } = kinds[14].0 else {
            panic!("{kinds:?}");
        };
        assert_eq!(rows[1][0].text, "a|b");
        assert_eq!(rows[1][1], Line::from("c").styled(0..1, LineStyle::Bold));
    }

    #[test]
    fn looks_that_cross_are_closed_in_order() {
        let line = Line::from("abcd")
            .styled(0..3, LineStyle::Bold)
            .styled(1..4, LineStyle::Strikethrough);
        assert_eq!(write_line(&line), "**a~~bc~~**~~d~~");
        assert_eq!(read_line("**a~~bc~~**~~d~~"), line);
        let both = Line::from("ab")
            .styled(0..2, LineStyle::Bold)
            .styled(1..2, LineStyle::Strikethrough);
        assert_eq!(read_line(&write_line(&both)), both);
        let same = Line::from("ab")
            .styled(0..2, LineStyle::Bold)
            .styled(0..2, LineStyle::Strikethrough);
        assert_eq!(read_line(&write_line(&same)), same);
    }

    #[test]
    fn italics_stay_as_they_are_written() {
        assert_eq!(read_line("***ab***"), Line::from("*ab*").styled(0..4, LineStyle::Bold));
    }

    #[test]
    fn marks_without_an_end_are_text() {
        for text in [
            "2 * 3 * 4",
            "2*3*4",
            "あ*い*う",
            "**",
            "*a",
            "[a] (b)",
            "~~ ~~",
            "＊注",
            "・点",
        ] {
            assert_eq!(read(text), [Block::text(text)], "{text}");
        }
    }

    #[test]
    fn a_mark_is_seen_when_its_space_is_written() {
        let typed = |text: &str, written: Range<usize>| typed_mark(&Block::text(text), &written).map(|(kind, _)| kind);
        assert_eq!(typed("# ", 1..2), Some(BlockKind::Heading(1)));
        assert_eq!(typed("＃＃　", 6..9), Some(BlockKind::Heading(2)));
        assert_eq!(typed("・　", 3..6), Some(BlockKind::Bullet));
        assert_eq!(typed("＞ ", 3..4), Some(BlockKind::Quote));
        assert_eq!(typed("１２． ", 9..10), Some(BlockKind::Numbered));
        assert_eq!(typed("［］　", 6..9), Some(BlockKind::Todo(false)));
        // All of it from the IME at once, with text after it.
        assert_eq!(typed("＃　題", 0..9), Some(BlockKind::Heading(1)));
        assert_eq!(typed("---", 2..3), Some(BlockKind::Divider));
        // Written after a mark that was there, and marks that are none.
        assert_eq!(typed("# a", 2..3), None);
        assert_eq!(typed("#a ", 2..3), None);
        assert_eq!(typed("・・・", 6..9), None);
        assert_eq!(typed("a---", 3..4), None);
        // A heading is not made a list by its number.
        let heading = Block::new(BlockKind::Heading(1), "1. ");
        assert_eq!(typed_mark(&heading, &(2..3)), None);
    }
}
