//! What changed between two versions of a page, and where a place in the one is in the other.

use std::ops::Range;

use crate::text_input::history::difference;

use super::content::{Block, Field, snap};
use super::page::Pos;

/// Rows that differ: those of `old` gave way to those of `new`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Hunk {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

/// The most rows put in and taken out that are told apart. Past it, all from the first to the last change is one hunk.
const MOST_EDITS: usize = 1000;

/// The rows that differ, from the top. The rows between them are the same in both.
pub(super) fn hunks(old: &[Block], new: &[Block]) -> Vec<Hunk> {
    let head = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let (a, b) = (&old[head..], &new[head..]);
    let tail = a.iter().rev().zip(b.iter().rev()).take_while(|(a, b)| a == b).count();
    let (a, b) = (&a[..a.len() - tail], &b[..b.len() - tail]);
    let mut hunks = Vec::new();
    let mut from = (0, 0);
    for (x, y) in same_rows(a, b).into_iter().chain([(a.len(), b.len())]) {
        if (x, y) != from {
            hunks.push(Hunk {
                old: head + from.0..head + x,
                new: head + from.1..head + y,
            });
        }
        from = (x + 1, y + 1);
    }
    hunks
}

/// The pairs of the same rows in a shortest way from `a` to `b` (Myers' algorithm).
fn same_rows(a: &[Block], b: &[Block]) -> Vec<(usize, usize)> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    if n == 0 || m == 0 {
        return Vec::new();
    }
    // `reach[k + d]` is how far into `a` the paths of `d` edits come on the diagonal `k = x - y`.
    let mut rounds: Vec<Vec<isize>> = Vec::new();
    let previous = |rounds: &[Vec<isize>], d: isize, k: isize| -> (isize, isize) {
        let Some(last) = rounds.get((d - 1) as usize).filter(|_| d > 0) else {
            return (0, 0);
        };
        let at = |k: isize| last.get((k + d - 1) as usize).copied();
        let (down, right) = (at(k + 1), (k > -d).then(|| at(k - 1)).flatten());
        match (down, right) {
            (Some(down), Some(right)) if down > right => (down, k + 1),
            (_, Some(right)) => (right, k - 1),
            (Some(down), None) => (down, k + 1),
            (None, None) => (0, 0),
        }
    };
    let found = (0..=(n + m).min(MOST_EDITS as isize)).find(|&d| {
        let mut reach = vec![0; 2 * d as usize + 1];
        let mut done = false;
        for k in (-d..=d).step_by(2) {
            let (from, diagonal) = previous(&rounds, d, k);
            let mut x = if diagonal == k - 1 { from + 1 } else { from };
            while x < n && x - k >= 0 && x - k < m && a[x as usize] == b[(x - k) as usize] {
                x += 1;
            }
            reach[(k + d) as usize] = x;
            done |= x >= n && x - k >= m;
        }
        rounds.push(reach);
        done
    });
    let Some(mut d) = found else {
        return Vec::new();
    };
    let mut pairs = Vec::new();
    let mut k = n - m;
    let mut x = n;
    loop {
        let (from, diagonal) = previous(&rounds, d, k);
        let start = if d == 0 {
            0
        } else if diagonal == k - 1 {
            from + 1
        } else {
            from
        };
        while x > start {
            x -= 1;
            pairs.push((x as usize, (x - k) as usize));
        }
        if d == 0 {
            break;
        }
        (x, k, d) = (from, diagonal, d - 1);
    }
    pairs.reverse();
    pairs
}

/// Where `offset` of `old` is in `new`, and whether the text around it is still there. In a part that changed, it is
/// after what came in its place.
fn moved(old: &str, new: &str, offset: usize) -> (usize, bool) {
    match difference(old, new) {
        Some((before, _)) if offset <= before.start => (offset, true),
        Some((before, after)) if offset < before.end => (after.end, false),
        Some((before, after)) => (after.end + offset - before.end, before.end < old.len()),
        None => (offset, true),
    }
}

/// Where a place in `old` is in `new`.
pub(super) fn follow(pos: Pos, hunks: &[Hunk], old: &[Block], new: &[Block]) -> Pos {
    let Some(hunk) = hunks.iter().rev().find(|hunk| hunk.old.start <= pos.block) else {
        return pos;
    };
    if pos.block >= hunk.old.end {
        return Pos {
            block: pos.block - hunk.old.end + hunk.new.end,
            ..pos
        };
    }
    let row = pos.block - hunk.old.start;
    let text = old[pos.block].text_of(pos.field);
    let paired = |block: usize| {
        let field = if new[block].has(pos.field) {
            pos.field
        } else {
            new[block].last_field()
        };
        let to = new[block].text_of(field);
        Pos {
            block,
            field,
            offset: snap(to, moved(text, to, pos.offset).0),
        }
    };
    if hunk.old.len() == hunk.new.len() {
        return paired(hunk.new.start + row);
    }
    if hunk.new.is_empty() {
        return match new.get(hunk.new.start) {
            Some(block) => Pos {
                block: hunk.new.start,
                field: block.first_field(),
                offset: 0,
            },
            None => Pos::end_of(new, new.len() - 1),
        };
    }
    // A row was split, joined, put in or taken out here: look at the rows as one text.
    if pos.field == Field::Text {
        let joined = |rows: &[Block]| {
            rows.iter()
                .map(|row| row.line.text.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        };
        let before: usize = old[hunk.old.start..pos.block]
            .iter()
            .map(|row| row.line.text.len() + 1)
            .sum();
        let (mut at, known) = moved(
            &joined(&old[hunk.old.clone()]),
            &joined(&new[hunk.new.clone()]),
            before + pos.offset,
        );
        if known {
            for block in hunk.new.clone() {
                let text = &new[block].line.text;
                if at <= text.len() && new[block].has(Field::Text) {
                    return Pos {
                        block,
                        field: Field::Text,
                        offset: snap(text, at),
                    };
                }
                at = at.saturating_sub(text.len() + 1);
            }
        }
    }
    // The row that kept the most of the text.
    let kept = |block: &usize| match difference(text, new[*block].text_of(pos.field)) {
        Some((changed, _)) => text.len() - changed.len(),
        None => usize::MAX,
    };
    paired(hunk.new.clone().rev().max_by_key(kept).unwrap_or(hunk.new.start))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(text: &str) -> Vec<Block> {
        text.split(' ').map(Block::text).collect()
    }

    // Any two pages: the hunks turn the one into the other, and what is between them is the same.
    #[test]
    fn hunks_turn_one_page_into_the_other() {
        let mut seed = 7u32;
        let mut random = |most: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) % most
        };
        for _ in 0..500 {
            let mut page = || -> Vec<Block> { (0..random(9)).map(|_| Block::text(random(4).to_string())).collect() };
            let (old, new) = (page(), page());
            let mut made = old.clone();
            for hunk in hunks(&old, &new).into_iter().rev() {
                made.splice(hunk.old, new[hunk.new].iter().cloned());
            }
            assert_eq!(made, new);
        }
    }

    #[test]
    fn changes_far_apart_are_told_apart() {
        let old = rows("a b c d e f");
        let new = rows("A b c x d e");
        let expected = [(0..1, 0..1), (3..3, 3..4), (5..6, 6..6)].map(|(old, new)| Hunk { old, new });
        assert_eq!(hunks(&old, &new), expected);
        assert_eq!(hunks(&old, &old), []);
    }

    #[test]
    fn a_place_stays_with_its_text() {
        let check = |old: &str, at: (usize, usize), new: &str, to: (usize, usize)| {
            let (old, new) = (rows(old), rows(new));
            let pos = |(block, offset)| Pos {
                block,
                field: Field::Text,
                offset,
            };
            assert_eq!(follow(pos(at), &hunks(&old, &new), &old, &new), pos(to));
        };
        // Rows put in and taken out above.
        check("a b cd", (2, 1), "a x y b cd", (4, 1));
        check("a b cd", (2, 1), "cd", (0, 1));
        // The same row, written in before the place, and after it.
        check("abcd", (0, 2), "xxabcd", (0, 4));
        check("abcd", (0, 2), "abcdxx", (0, 2));
        // The row split before and after the place, and joined.
        check("abcd", (0, 3), "ab cd", (1, 1));
        check("abcd", (0, 1), "ab cd", (0, 1));
        check("ab cd", (1, 1), "abcd", (0, 3));
        // A row put in right above one that changed too.
        check("abcd", (0, 4), "new abcde", (1, 4));
        // The row itself gone, and the last row gone.
        check("a b c", (1, 1), "a c", (1, 0));
        check("a b", (1, 1), "a", (0, 1));
    }
}
