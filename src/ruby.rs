//! Ruby (the reading over a word) and emphasis dots, written in a text the way Japanese novel sites take them:
//! `｜漢字《かんじ》` and `《《強調》》`. [`TextInput::ruby`](crate::TextInput::ruby) draws them and hides their signs. This is
//! not one of EasyUI's components; it was made for Fuminel's writing screen.
//!
//! The text keeps the signs, so copying, Undo and saving need nothing more. What is seen is a [`Shown`], which maps
//! offsets both ways, and every edit goes through [`edit`], which never leaves half of a mark behind. Offsets are UTF-8
//! bytes. A field an app draws itself can use these too.

use std::ops::Range;

/// The signs, which neither a base nor a reading can have in it.
const SIGNS: [char; 3] = ['｜', '《', '》'];

/// A part of a text with ruby or dots.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    /// All of it, with its signs.
    pub outer: Range<usize>,
    /// The letters that are seen in the line.
    pub base: Range<usize>,
    /// The ruby. `None` is emphasis dots.
    pub reading: Option<String>,
}

/// An edit of a text: `range` becomes `new`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    /// What is replaced.
    pub range: Range<usize>,
    /// What takes its place.
    pub new: String,
    /// Where what was put in is in the edited text.
    pub put: Range<usize>,
}

fn is_inner(text: &str) -> bool {
    !text.is_empty() && !text.contains('\n') && !text.contains(SIGNS)
}

/// The marks of `text`, in order. They do not nest, and none goes over a line break.
pub fn marks(text: &str) -> Vec<Mark> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(next) = text[at..].find(['｜', '《']) {
        let start = at + next;
        match mark_at(text, start) {
            Some(mark) => {
                at = mark.outer.end;
                found.push(mark);
            }
            None => at = start + '｜'.len_utf8(),
        }
    }
    found
}

fn mark_at(text: &str, start: usize) -> Option<Mark> {
    let rest = &text[start..];
    if let Some(inner) = rest.strip_prefix("《《") {
        let base = &inner[..inner.find(SIGNS)?];
        let from = start + "《《".len();
        let to = from + base.len();
        return (is_inner(base) && text[to..].starts_with("》》")).then(|| Mark {
            outer: start..to + "》》".len(),
            base: from..to,
            reading: None,
        });
    }
    let inner = rest.strip_prefix('｜')?;
    let base = &inner[..inner.find(SIGNS)?];
    let from = start + '｜'.len_utf8();
    let to = from + base.len();
    let after = text[to..].strip_prefix('《')?;
    let reading = &after[..after.find(SIGNS)?];
    (is_inner(base) && is_inner(reading) && after[reading.len()..].starts_with('》')).then(|| Mark {
        outer: start..to + '《'.len_utf8() + reading.len() + '》'.len_utf8(),
        base: from..to,
        reading: Some(reading.to_owned()),
    })
}

/// A text as it is seen, without the signs and the readings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    text: String,
    marks: Vec<Mark>,
    partial: bool,
}

impl Shown {
    /// `text` without its signs. A mark whose signs are still being composed by the IME (`composing`) is not one yet.
    pub fn new(text: &str, composing: Option<&Range<usize>>) -> Self {
        let mut marks = marks(text);
        let all = marks.len();
        if let Some(composing) = composing {
            marks.retain(|mark| {
                let apart = composing.end <= mark.outer.start || mark.outer.end <= composing.start;
                let inside = mark.base.start <= composing.start && composing.end <= mark.base.end;
                apart || inside
            });
        }
        let mut shown = String::with_capacity(text.len());
        let mut at = 0;
        for mark in &marks {
            shown.push_str(&text[at..mark.outer.start]);
            shown.push_str(&text[mark.base.clone()]);
            at = mark.outer.end;
        }
        shown.push_str(&text[at..]);
        Self {
            text: shown,
            partial: marks.len() != all,
            marks,
        }
    }

    /// What is seen.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The marks, in offsets of the whole text.
    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    /// Whether a mark was left out because of what is being composed: once that ends, the text has to be read again.
    pub fn is_partial(&self) -> bool {
        self.partial
    }

    /// The offset in what is seen of one in the whole text.
    pub fn to_shown(&self, at: usize) -> usize {
        let mut hidden = 0;
        for mark in &self.marks {
            if at <= mark.outer.start {
                break;
            }
            hidden += at.min(mark.base.start) - mark.outer.start;
            hidden += at.clamp(mark.base.end, mark.outer.end) - mark.base.end;
        }
        at - hidden
    }

    /// The offset in the whole text of one in what is seen. At either end of a mark, it is outside of it.
    pub fn to_text(&self, at: usize) -> usize {
        let mut hidden = 0;
        for mark in &self.marks {
            if at + hidden <= mark.outer.start {
                break;
            }
            let lead = mark.base.start - mark.outer.start;
            if at + hidden + lead < mark.base.end {
                return at + hidden + lead;
            }
            hidden += lead + mark.outer.end - mark.base.end;
        }
        at + hidden
    }

    /// The same place, out of the signs.
    pub fn settle(&self, at: usize) -> usize {
        self.to_text(self.to_shown(at))
    }

    /// The letters with ruby or dots, in offsets of what is seen, with the reading.
    pub fn bases(&self) -> impl Iterator<Item = (Range<usize>, Option<&str>)> {
        self.marks.iter().map(|mark| {
            let start = self.to_shown(mark.base.start);
            (start..start + mark.base.len(), mark.reading.as_deref())
        })
    }
}

/// `text` without the signs and the readings.
pub fn plain(text: &str) -> String {
    Shown::new(text, None).text
}

fn touched(text: &str, range: &Range<usize>) -> Vec<Mark> {
    let mut marks = marks(text);
    marks.retain(|mark| mark.outer.start < range.end && range.start < mark.outer.end);
    marks
}

/// `mark` on only the part `base` of what it was on.
fn rewrap(text: &str, mark: &Mark, base: Range<usize>) -> String {
    if base.is_empty() {
        return String::new();
    }
    let lead = &text[mark.outer.start..mark.base.start];
    let trail = &text[mark.base.end..mark.outer.end];
    format!("{lead}{}{trail}", &text[base])
}

/// Puts `new` in place of `range`. A mark that loses a part of its letters stays on the rest, and one that loses all of
/// them goes.
pub fn edit(text: &str, range: Range<usize>, new: &str) -> Edit {
    replace(text, range, new, false)
}

/// [`edit`], with `new` out of the mark it is put in the middle of if `apart`.
fn replace(text: &str, range: Range<usize>, new: &str, apart: bool) -> Edit {
    let whole = |range: Range<usize>, head: &str, tail: &str| {
        let start = range.start + head.len();
        Edit {
            range,
            new: format!("{head}{new}{tail}"),
            put: start..start + new.len(),
        }
    };
    let marks = touched(text, &range);
    let (Some(first), Some(last)) = (marks.first(), marks.last()) else {
        return whole(range, "", "");
    };
    let before = first.base.start..range.start.clamp(first.base.start, first.base.end);
    let after = range.end.clamp(last.base.start, last.base.end)..last.base.end;
    if marks.len() == 1 && !before.is_empty() && !after.is_empty() {
        if !apart && (new.is_empty() || is_inner(new)) {
            return whole(range, "", "");
        }
        // A line break or a sign would break the mark. Dots go on at both sides; a reading has no place to be cut.
        if first.reading.is_some() {
            return whole(first.outer.clone(), &text[before], &text[after]);
        }
    }
    let head = rewrap(text, first, before);
    let tail = rewrap(text, last, after);
    whole(
        range.start.min(first.outer.start)..range.end.max(last.outer.end),
        &head,
        &tail,
    )
}

/// What copying `range` takes: marks on the letters in it, and a reading only with its whole word.
pub fn copied(text: &str, range: Range<usize>) -> String {
    let mut out = String::new();
    let mut at = range.start;
    for mark in touched(text, &range) {
        out.push_str(&text[at.min(mark.outer.start)..mark.outer.start]);
        let within = |at: usize| at.clamp(mark.base.start, mark.base.end);
        let base = within(range.start)..within(range.end);
        if mark.reading.is_some() && base != mark.base {
            out.push_str(&text[base]);
        } else {
            out.push_str(&rewrap(text, &mark, base));
        }
        at = mark.outer.end;
    }
    out.push_str(&text[at.min(range.end)..range.end]);
    out
}

/// `range`, with the whole of each word with ruby that it touches.
fn with_words(text: &str, range: Range<usize>) -> Range<usize> {
    let marks = touched(text, &range);
    let words = marks.iter().filter(|mark| mark.reading.is_some());
    words.fold(range, |range, mark| {
        range.start.min(mark.outer.start)..range.end.max(mark.outer.end)
    })
}

/// The letters that [`set_reading`] would put ruby on for `range`, and the reading they have. `None` if they cannot have
/// one, as when they go over a line break.
pub fn word(text: &str, range: Range<usize>) -> Option<(String, String)> {
    let range = with_words(text, range);
    let readings = touched(text, &range).into_iter().filter_map(|mark| mark.reading);
    let word = plain(&copied(text, range));
    (is_inner(&word) && !word.trim().is_empty()).then(|| (word, readings.collect()))
}

/// Puts ruby on the letters in `range`, in place of what they have. An empty reading takes it off.
pub fn set_reading(text: &str, range: Range<usize>, reading: &str) -> Option<Edit> {
    let (word, _) = word(text, range.clone())?;
    let reading = reading.replace(SIGNS, "").replace(['\r', '\n'], "");
    let new = match reading.trim() {
        "" => word,
        reading => format!("｜{word}《{reading}》"),
    };
    Some(edit(text, with_words(text, range), &new))
}

/// The parts of `range`: where each is, whether it has dots, and whether it can have some, which a word with ruby cannot.
fn parts(text: &str, range: &Range<usize>) -> Vec<(Range<usize>, bool, bool)> {
    let mut parts = Vec::new();
    let mut at = range.start;
    for mark in touched(text, range) {
        parts.push((at.min(mark.outer.start)..mark.outer.start, false, true));
        let within = |at: usize| at.clamp(mark.base.start, mark.base.end);
        let base = within(range.start)..within(range.end);
        at = mark.outer.end;
        match mark.reading {
            Some(_) => parts.push((mark.outer, false, false)),
            None => parts.push((base, true, true)),
        }
    }
    parts.push((at.min(range.end)..range.end, false, true));
    parts
}

fn is_blank(text: &str) -> bool {
    text.chars().all(|c| c.is_whitespace() || SIGNS.contains(&c))
}

/// Whether all the letters in `range` that can have dots have them.
pub fn has_dots(text: &str, range: Range<usize>) -> bool {
    let mut parts = parts(text, &with_words(text, range));
    parts.retain(|(part, _, free)| *free && !is_blank(&text[part.clone()]));
    !parts.is_empty() && parts.iter().all(|(_, dotted, _)| *dotted)
}

/// Puts dots on the letters in `range`, or takes them off if all of them have some. Words with ruby stay as they are.
pub fn toggle_dots(text: &str, range: Range<usize>) -> Option<Edit> {
    let range = with_words(text, range);
    let found = parts(text, &range);
    if !found
        .iter()
        .any(|(part, _, free)| *free && !is_blank(&text[part.clone()]))
    {
        return None;
    }
    if has_dots(text, range.clone()) {
        let kept = found.into_iter().map(|(part, ..)| &text[part]);
        return Some(replace(text, range, &kept.collect::<String>(), true));
    }
    // Joined with the dots it touches.
    let range = touched(text, &range).iter().fold(range, |range, mark| {
        range.start.min(mark.outer.start)..range.end.max(mark.outer.end)
    });
    let mut new = String::new();
    let mut run = String::new();
    let close = |run: &mut String, new: &mut String| {
        if is_blank(run) {
            new.push_str(run);
        } else {
            new.push_str(&format!("《《{run}》》"));
        }
        run.clear();
    };
    for (part, _, free) in parts(text, &range) {
        if !free {
            close(&mut run, &mut new);
            new.push_str(&text[part]);
            continue;
        }
        for c in text[part].chars() {
            if c == '\n' || SIGNS.contains(&c) {
                close(&mut run, &mut new);
                new.push(c);
            } else {
                run.push(c);
            }
        }
    }
    close(&mut run, &mut new);
    Some(edit(text, range, &new))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "青い｜漢字《かんじ》と《《強調》》だ";

    /// The bytes of `part` in `text`.
    fn of(text: &str, part: &str) -> Range<usize> {
        let start = text.find(part).unwrap();
        start..start + part.len()
    }

    fn apply(text: &str, edit: Edit) -> String {
        let mut text = text.to_owned();
        text.replace_range(edit.range, &edit.new);
        text
    }

    #[test]
    fn signs_are_read_only_when_whole() {
        assert_eq!(plain(TEXT), "青い漢字と強調だ");
        for text in [
            "《本》",
            "｜漢字",
            "｜漢\n字《か》",
            "《《》》",
            "｜《か》",
            "｜漢《》",
            "漢字《かんじ》",
        ] {
            assert_eq!(plain(text), text);
        }
    }

    #[test]
    fn places_map_both_ways() {
        let shown = Shown::new(TEXT, None);
        for (at, _) in shown.text().char_indices() {
            assert_eq!(shown.to_shown(shown.to_text(at)), at);
        }
        assert_eq!(shown.to_text(shown.text().len()), TEXT.len());
        // Both ends of a mark are outside of it.
        let word = of(shown.text(), "漢字");
        assert_eq!(
            shown.to_text(word.start)..shown.to_text(word.end),
            of(TEXT, "｜漢字《かんじ》")
        );
        assert_eq!(shown.settle(of(TEXT, "《か").start), of(TEXT, "と").start);
    }

    #[test]
    fn a_sign_being_composed_makes_no_mark_yet() {
        let text = "｜漢字《かんじ》";
        let closing = of(text, "》");
        let shown = Shown::new(text, Some(&closing));
        assert!(shown.is_partial());
        assert_eq!(shown.text(), text);
        let inside = Shown::new(text, Some(&of(text, "字")));
        assert!(!inside.is_partial());
        assert_eq!(inside.text(), "漢字");
    }

    #[test]
    fn an_edit_leaves_no_half_of_a_mark() {
        let to = |from: &str, to: &str| of(TEXT, from).start..of(TEXT, to).end;
        let edited = |range, new| apply(TEXT, edit(TEXT, range, new));
        assert_eq!(edited(to("い", "漢"), ""), "青｜字《かんじ》と《《強調》》だ");
        assert_eq!(edited(to("字", "強"), "a"), "青い｜漢《かんじ》a《《調》》だ");
        assert_eq!(edited(of(TEXT, "漢字"), "海"), "青い海と《《強調》》だ");
        let middle = of(TEXT, "字").start;
        assert_eq!(edited(middle..middle, "の"), "青い｜漢の字《かんじ》と《《強調》》だ");
        assert_eq!(edited(middle..middle, "\n"), "青い漢\n字と《《強調》》だ");
        let middle = of(TEXT, "調").start;
        assert_eq!(
            edited(middle..middle, "\n"),
            "青い｜漢字《かんじ》と《《強》》\n《《調》》だ"
        );
        for (at, _) in TEXT.char_indices() {
            let made = edit(TEXT, at..TEXT.len(), "x");
            let put = made.put.clone();
            assert_eq!(&apply(TEXT, made)[put], "x");
        }
    }

    #[test]
    fn copying_takes_whole_marks() {
        let to = |from: &str, to: &str| of(TEXT, from).start..of(TEXT, to).end;
        assert_eq!(copied(TEXT, 0..TEXT.len()), TEXT);
        assert_eq!(copied(TEXT, to("字", "強")), "字と《《強》》");
        assert_eq!(copied(TEXT, of(TEXT, "青")), "青");
    }

    #[test]
    fn readings_are_put_on_changed_and_taken_off() {
        let read = |text: &str, part: &str, reading: &str| {
            let edit = set_reading(text, of(text, part), reading)?;
            Some(apply(text, edit))
        };
        assert_eq!(read("青い海", "海", "うみ").unwrap(), "青い｜海《うみ》");
        assert_eq!(read(TEXT, "字", "もじ").unwrap(), TEXT.replace("かんじ", "もじ"));
        assert_eq!(read(TEXT, "漢", "").unwrap(), "青い漢字と《《強調》》だ");
        assert_eq!(
            read("《《青い海》》", "い", "《い》").unwrap(),
            "《《青》》｜い《い》《《海》》"
        );
        assert_eq!(read("青\n海", "青\n海", "あ"), None);
        assert_eq!(word(TEXT, of(TEXT, "漢")), Some(("漢字".into(), "かんじ".into())));
    }

    #[test]
    fn dots_are_put_on_joined_and_taken_off() {
        let dot = |text: &str, part: &str| Some(apply(text, toggle_dots(text, of(text, part))?));
        assert_eq!(dot("青い海", "い").unwrap(), "青《《い》》海");
        assert_eq!(dot("青い\n\n海", "青い\n\n海").unwrap(), "《《青い》》\n\n《《海》》");
        assert_eq!(dot("《《青い海》》", "い").unwrap(), "《《青》》い《《海》》");
        assert_eq!(dot("《《青い》》海", "い》》海").unwrap(), "《《青い海》》");
        assert_eq!(dot(TEXT, TEXT).unwrap(), "《《青い》》｜漢字《かんじ》《《と強調だ》》");
        assert_eq!(dot(TEXT, "漢"), None);
    }
}
