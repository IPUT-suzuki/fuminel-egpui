//! What the menus of the editor say, and what can be put in a page.

use gpui::{App, Global, SharedString};

use crate::icon::IconName;

use super::content::BlockKind;

/// How the menus of every [`PageEditor`](super::PageEditor) are worded. Set one as GPUI's global (`cx.set_global(words)`)
/// to use it; the default is English. Cutting, copying and pasting are named by [`TextMenu`](crate::TextMenu).
#[derive(Clone, Debug, PartialEq)]
#[allow(missing_docs, reason = "each is what the menus call the thing it is named after")]
pub struct PageWords {
    pub text: SharedString,
    pub show_more: SharedString,
    pub heading: SharedString,
    pub heading_1: SharedString,
    pub heading_2: SharedString,
    pub other_headings: SharedString,
    pub image_frame: SharedString,
    pub heading_3: SharedString,
    pub bullet: SharedString,
    pub numbered: SharedString,
    pub todo: SharedString,
    pub quote: SharedString,
    pub divider: SharedString,
    pub property: SharedString,
    pub add_column: SharedString,
    pub flatten: SharedString,
    pub below_columns: SharedString,
    pub move_before: SharedString,
    pub move_after: SharedString,
    pub add_property: SharedString,
    pub widths: [SharedString; 4],
    pub part_name: SharedString,
    pub part_value: SharedString,
    pub table: SharedString,
    pub image: SharedString,
    pub insert_image: SharedString,
    pub image_caption: SharedString,
    pub replace_image: SharedString,
    pub crop_image: SharedString,
    pub free_crop: SharedString,
    pub reset_crop: SharedString,
    pub cancel_crop: SharedString,
    pub apply_crop: SharedString,
    pub turn_into: SharedString,
    pub duplicate: SharedString,
    pub delete: SharedString,
    pub row_above: SharedString,
    pub row_below: SharedString,
    pub column_left: SharedString,
    pub column_right: SharedString,
    pub delete_row: SharedString,
    pub delete_column: SharedString,
    pub text_to_hint: SharedString,
    pub hint_to_text: SharedString,
}

impl Default for PageWords {
    fn default() -> Self {
        Self {
            text: "Text".into(),
            show_more: "Show more".into(),
            heading: "Heading".into(),
            heading_1: "Heading 1".into(),
            heading_2: "Heading 2".into(),
            heading_3: "Heading 3".into(),
            other_headings: "Other headings".into(),
            image_frame: "Image frame".into(),
            bullet: "Bulleted list".into(),
            numbered: "Numbered list".into(),
            todo: "To-do".into(),
            quote: "Quote".into(),
            divider: "Divider".into(),
            property: "Property".into(),
            add_column: "Add column on the right".into(),
            flatten: "Stack vertically".into(),
            below_columns: "Continue below columns".into(),
            move_before: "Move earlier".into(),
            move_after: "Move later".into(),
            add_property: "Add property".into(),
            widths: ["¼ width", "½ width", "¾ width", "Full width"].map(Into::into),
            part_name: "Label".into(),
            part_value: "Write here".into(),
            table: "Table".into(),
            image: "Image".into(),
            insert_image: "Insert image here".into(),
            image_caption: "Caption".into(),
            replace_image: "Replace image".into(),
            crop_image: "Crop".into(),
            free_crop: "Free".into(),
            reset_crop: "Reset".into(),
            cancel_crop: "Cancel".into(),
            apply_crop: "Apply".into(),
            turn_into: "Turn into".into(),
            duplicate: "Duplicate".into(),
            delete: "Delete".into(),
            row_above: "Insert row above".into(),
            row_below: "Insert row below".into(),
            column_left: "Insert column left".into(),
            column_right: "Insert column right".into(),
            delete_row: "Delete row".into(),
            delete_column: "Delete column".into(),
            text_to_hint: "Make it a hint".into(),
            hint_to_text: "Make the hint text".into(),
        }
    }
}

impl Global for PageWords {}

impl PageWords {
    pub(super) fn get(cx: &App) -> Self {
        cx.try_global::<Self>().cloned().unwrap_or_default()
    }
}

/// Both ways of opening the insert menu run exactly the same actions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Insert {
    Block(BlockKind),
    Column,
    BelowColumns,
}

/// An entry in the insert menu.
pub(super) struct Choice {
    pub label: SharedString,
    pub icon: IconName,
    /// The last entry of the short menu expands it instead of inserting a row.
    pub action: Option<Insert>,
    /// What finds it besides its label.
    aliases: &'static str,
}

fn choice(label: &SharedString, icon: IconName, kind: BlockKind, aliases: &'static str) -> Choice {
    Choice {
        label: label.clone(),
        icon,
        action: Some(Insert::Block(kind)),
        aliases,
    }
}

/// Size is chosen when styling a row, not when adding it.
pub(super) fn text_styles(words: &PageWords, all_levels: bool) -> Vec<Choice> {
    let mut items = vec![
        choice(&words.text, IconName::Type, BlockKind::Text, "text 文章 ぶんしょう"),
        choice(
            &words.heading_1,
            IconName::Heading1,
            BlockKind::Heading(1),
            "heading1 h1 見出し1 みだし1",
        ),
        choice(
            &words.heading_2,
            IconName::Heading2,
            BlockKind::Heading(2),
            "heading2 h2 見出し2 みだし2",
        ),
        choice(
            &words.heading_3,
            IconName::Heading3,
            BlockKind::Heading(3),
            "heading3 h3 見出し3 みだし3",
        ),
    ];
    if all_levels {
        for n in 4..=6 {
            items.push(choice(
                &format!("{} {n}", words.heading).into(),
                IconName::Type,
                BlockKind::Heading(n),
                "",
            ));
        }
    }
    items
}

/// The kinds of rows, in the order they are offered in.
pub(super) fn choices(words: &PageWords, in_column: bool, expanded: bool) -> Vec<Choice> {
    let mut items = vec![
        choice(
            &words.heading,
            IconName::Type,
            BlockKind::Heading(1),
            "heading h1 見出し みだし",
        ),
        choice(
            &words.image,
            IconName::Image,
            BlockKind::Image { key: String::new() },
            "image 画像 がぞう",
        ),
        choice(
            &words.bullet,
            IconName::List,
            BlockKind::Bullet,
            "list bullet 箇条書き かじょうがき リスト",
        ),
    ];
    if !expanded {
        items.push(Choice {
            label: words.show_more.clone(),
            icon: IconName::ChevronDown,
            action: None,
            aliases: "",
        });
        return items;
    }
    items.extend([
        choice(
            &words.property,
            IconName::Tag,
            BlockKind::Property { name: String::new() },
            "property 項目 こうもく",
        ),
        if in_column {
            Choice {
                label: words.below_columns.clone(),
                icon: IconName::ArrowDown,
                action: Some(Insert::BelowColumns),
                aliases: "below 段組みの下 だんぐみのした した",
            }
        } else {
            Choice {
                label: words.add_column.clone(),
                icon: IconName::Columns2,
                action: Some(Insert::Column),
                aliases: "column 列 れつ 右 みぎ",
            }
        },
        choice(
            &words.numbered,
            IconName::ListOrdered,
            BlockKind::Numbered,
            "number numbered list 番号 ばんごう リスト",
        ),
        choice(
            &words.todo,
            IconName::ListTodo,
            BlockKind::Todo(false),
            "todo check チェック ちぇっく",
        ),
        choice(
            &words.quote,
            IconName::TextQuote,
            BlockKind::Quote,
            "quote 引用 いんよう",
        ),
        choice(
            &words.divider,
            IconName::Minus,
            BlockKind::Divider,
            "divider hr line 区切り線 くぎりせん",
        ),
        choice(&words.table, IconName::Table, BlockKind::table(3, 3), "table 表 ひょう"),
    ]);
    items
}

impl Choice {
    /// Whether what was written after the slash looks for this.
    pub fn is_found_by(&self, query: &str) -> bool {
        let plain = |text: &str| -> String {
            text.chars()
                .flat_map(char::to_lowercase)
                .map(|c| match c {
                    // Letters and digits as wide as kana.
                    '！'..='～' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
                    _ => c,
                })
                .collect()
        };
        let query = plain(query);
        plain(&self.label).contains(&query) || self.aliases.split(' ').any(|alias| alias.starts_with(&query))
    }
}
