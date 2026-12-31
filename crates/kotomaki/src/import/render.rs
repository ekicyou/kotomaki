//! 本文・front matter・注釈・`kotomaki.toml` の文字列を作る。

use super::convert::Paragraph;
use super::parts::FrontMatter;

/// 小説の読み方を指定する `kotomaki.toml` の中身。
pub(super) const CONFIG: &str = "[body]\nreading = \"novel\"\n";

/// 本文のファイルの中身を作る。
pub(super) fn body(front: &FrontMatter, paragraphs: &[Paragraph]) -> String {
    let mut out = String::new();
    if !front.entries.is_empty() {
        out.push_str("---\n");
        for (name, values) in &front.entries {
            out.push_str(name);
            out.push(':');
            if let [value] = values.as_slice() {
                out.push(' ');
                push_value(&mut out, value);
            } else {
                out.push('\n');
                for value in values {
                    out.push_str("  - ");
                    push_quoted(&mut out, value);
                }
            }
        }
        out.push_str("---\n");
    }
    for paragraph in paragraphs {
        out.push_str(&"\n".repeat(paragraph.blanks_before));
        if paragraph.level > 0 {
            out.push_str(&"#".repeat(paragraph.level.into()));
            out.push(' ');
        }
        push_text(&mut out, &paragraph.text);
        out.push('\n');
    }
    out
}

/// 1行の文字を、Markdown の記法として読まれないように書く。
fn push_text(out: &mut String, text: &str) {
    // 行の端の空白は読み飛ばされ、ファイルの先頭の U+FEFF は BOM として除かれる。
    let is_dropped = |c| matches!(c, ' ' | '\t' | '\u{B}' | '\u{C}' | '\u{FEFF}');
    let head = text.len() - text.trim_start_matches(is_dropped).len();
    let tail = text.trim_end_matches(is_dropped).len();
    for (at, c) in text.char_indices() {
        if at < head || at >= tail {
            out.push_str(&format!("&#{};", u32::from(c)));
            continue;
        }
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(c);
    }
}

/// front matter の値を、行の終わりまで書く。
fn push_value(out: &mut String, value: &str) {
    let has_text = value.contains(|c| c != '\n');
    if !value.contains('\n') || !has_text || value.contains(needs_escape) {
        return push_quoted(out, value);
    }
    let (lines, chomping) = match value.strip_suffix('\n') {
        None => (value, "-"),
        Some(lines) if lines.ends_with('\n') => (lines, "+"),
        Some(lines) => (lines, ""),
    };
    out.push_str("|2");
    out.push_str(chomping);
    out.push('\n');
    for line in lines.split('\n') {
        if !line.is_empty() {
            out.push_str("  ");
            out.push_str(line);
        }
        out.push('\n');
    }
}

fn push_quoted(out: &mut String, value: &str) {
    out.push('"');
    for c in value.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            _ if needs_escape(c) => out.push_str(&format!("\\u{:04X}", u32::from(c))),
            _ => out.push(c),
        }
    }
    out.push_str("\"\n");
}

/// YAML のブロックに、そのまま書けない文字か。
fn needs_escape(c: char) -> bool {
    c != '\n' && (c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{FEFF}'))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use kotomaki_core::lint::{FsAssetLookup, lint_file};
    use kotomaki_core::markdown::{BodyProfile, FileInput, ReadOptions, read_file};
    use kotomaki_core::model::{BlockKind, MetaValue, ParsedFile};

    use super::super::parts::is_blank;
    use super::*;

    const NAMES: [&str; 8] = [
        "title",
        "original_title",
        "subtitle",
        "author",
        "editor",
        "translator",
        "aozora_header",
        "aozora_colophon",
    ];

    /// 記法や YAML として読まれうる断片。
    const FRAGMENTS: &[&str] = &[
        "---",
        "...",
        "***",
        "___",
        "===",
        "- ",
        "* ",
        "+ ",
        "1. ",
        "1) ",
        "> ",
        "# ",
        "### ",
        "| a | b |",
        "|---|---|",
        "```",
        "~~~",
        "~~a~~",
        "**a**",
        "*a*",
        "_a_",
        "`a`",
        "\\",
        "\\\\",
        "<b>",
        "<!-- a -->",
        "<https://a.example/>",
        "https://a.example/?a=b&c=d",
        "www.example.com",
        "a@example.com",
        "[a](b)",
        "![a](b.png)",
        "[a]",
        "[a]: b",
        "[^1]",
        "[^1]: a",
        "[ ] ",
        "> [!NOTE]",
        "{ruby=\"a\"}",
        "[a]{.b}",
        "{#a}",
        "{.a}",
        ":::",
        ": a",
        "図：",
        "&amp;",
        "&#32;",
        "&#x20;",
        "&nbsp;",
        "&",
        "#",
        "%YAML 1.2",
        "!!str",
        "&a ",
        "*a",
        "key: ",
        "\"",
        "'",
        "?? ",
        "null",
        "true",
        "0x1F",
        "|2-",
        ">-",
        "\\n",
        "\\u3042",
        "  ",
        "    ",
        "\t",
        "\u{3000}",
        "\u{3000}\u{3000}",
        "吾輩",
        "は",
        "猫",
        "である",
        "。",
        "「",
        "」",
        "、",
        "a",
        "Z",
        "0",
        "･",
        "ｱ",
        "ﾞ",
        "＊",
        "＃",
        "｛",
        "―",
        "〳〵",
        "𠀋",
        "👩\u{200D}👩",
        "が",
        "か\u{3099}",
        "e\u{301}",
        "\u{301}",
        "葛\u{E0100}",
        "\u{FE00}",
        "\u{1}",
        "\u{8}",
        "\u{B}",
        "\u{C}",
        "\u{1B}",
        "\u{1C}",
        "\u{1F}",
        "\u{7F}",
        "\u{80}",
        "\u{85}",
        "\u{9F}",
        "\u{A0}",
        "\u{AD}",
        "\u{2003}",
        "\u{200B}",
        "\u{200E}",
        "\u{202E}",
        "\u{2028}",
        "\u{2029}",
        "\u{E000}",
        "\u{F8FF}",
        "\u{10FFFD}",
        "\u{FEFF}",
        "\u{FFFC}",
        "\u{FFFD}",
        "\u{FFFE}",
        "\u{FFFF}",
        "\u{FDD0}",
    ];

    struct Random(u64);

    impl Random {
        fn below(&mut self, end: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % end as u64) as usize
        }

        fn line(&mut self) -> String {
            (0..=self.below(8))
                .map(|_| match self.below(4) {
                    0 => char::from(1 + self.below(127) as u8)
                        .to_string()
                        .replace(['\n', '\r'], " "),
                    _ => FRAGMENTS[self.below(FRAGMENTS.len())].to_owned(),
                })
                .collect()
        }

        fn paragraphs(&mut self) -> Vec<Paragraph> {
            let mut paragraphs: Vec<Paragraph> = Vec::new();
            for _ in 0..self.below(7) {
                let text = self.line();
                if !is_blank(&text) {
                    let level = self.below(8).saturating_sub(4) as u8;
                    let blanks = self.below(4);
                    let blanks_before = if paragraphs.is_empty() { 0 } else { blanks };
                    paragraphs.push(paragraph(level, &text, blanks_before));
                }
            }
            paragraphs
        }
    }

    fn paragraph(level: u8, text: &str, blanks_before: usize) -> Paragraph {
        Paragraph {
            level,
            text: text.to_owned(),
            blanks_before,
        }
    }

    fn front(entries: &[(&'static str, &[&str])]) -> FrontMatter {
        let entries = entries.iter().map(|(name, values)| {
            let values = values.iter().map(|&value| value.to_owned()).collect();
            (*name, values)
        });
        FrontMatter {
            entries: entries.collect(),
        }
    }

    fn read(written: &str) -> ParsedFile {
        let input = FileInput {
            path: "010_本文.md",
            bytes: written.as_bytes(),
        };
        let options = ReadOptions {
            profile: BodyProfile::Novel,
        };
        read_file(input, &options)
    }

    /// 書いたものを小説の読み方で読み直し、元と同じになることと、検査の報告がないことを確かめる。
    #[track_caller]
    fn assert_round_trip(front: &FrontMatter, paragraphs: &[Paragraph]) {
        let written = body(front, paragraphs);
        assert!(!written.contains('\r'), "{written:?}");
        let file = read(&written);
        let assets = FsAssetLookup::new(Path::new("."));
        assert_eq!(lint_file(&file, &assets), [], "{written:?}");

        let entries: Vec<_> = front
            .entries
            .iter()
            .map(|(name, values)| {
                let mut values: Vec<_> = values.iter().cloned().map(MetaValue::String).collect();
                let value = match values.len() {
                    1 => values.remove(0),
                    _ => MetaValue::Sequence(values),
                };
                ((*name).to_owned(), value)
            })
            .collect();
        let read_entries = file.metadata().map_or(&[][..], |found| &found.entries);
        assert_eq!(read_entries, entries, "{written:?}");

        let mut read_back: Vec<Paragraph> = Vec::new();
        let mut scene_break = false;
        let mut end = 0;
        for block in file.blocks() {
            let level = match block.kind {
                BlockKind::Metadata => continue,
                BlockKind::SceneBreak => {
                    scene_break = true;
                    continue;
                }
                BlockKind::Paragraph => 0,
                BlockKind::Heading { level, .. } => level,
                _ => panic!("{:?}: {written:?}", block.kind),
            };
            let text = block.text.as_ref().unwrap();
            assert_eq!(text.inlines(), [], "{written:?}");
            let between = &written[end..block.source.start];
            let blanks_before = match read_back.last() {
                Some(last) => {
                    let blanks = between.matches('\n').count() - 1;
                    let is_scene_break = blanks > 0 && last.level == 0 && level == 0;
                    assert_eq!(scene_break, is_scene_break, "{written:?}");
                    blanks
                }
                None => 0,
            };
            read_back.push(paragraph(level, text.as_str(), blanks_before));
            scene_break = false;
            end = block.source.end;
        }
        assert_eq!(read_back, paragraphs, "{written:?}");
    }

    #[test]
    fn the_config_selects_the_novel_reading() {
        assert_eq!(CONFIG, "[body]\nreading = \"novel\"\n");
    }

    #[test]
    fn headings_paragraphs_and_blank_lines_are_written_as_lines() {
        let front = front(&[
            ("title", &["\"草枕\" \\ 抄"]),
            ("translator", &["甲訳", "乙訳"]),
            ("aozora_colophon", &["底本：「丙」\n\n　　丁\n"]),
        ]);
        let paragraphs = [
            paragraph(1, "一", 0),
            paragraph(0, "　山路を*登り*ながら", 1),
            paragraph(0, " \u{B}a b\t", 0),
            paragraph(3, " 二\u{C}", 2),
        ];
        let expected = r#"---
title: "\"草枕\" \\ 抄"
translator:
  - "甲訳"
  - "乙訳"
aozora_colophon: |2
  底本：「丙」

  　　丁
---
# 一

　山路を\*登り\*ながら
&#32;&#11;a b&#9;


### &#32;二&#12;
"#;
        assert_eq!(body(&front, &paragraphs), expected);
        assert_round_trip(&front, &paragraphs);
    }

    #[test]
    fn values_are_written_as_a_block_only_when_they_have_a_newline_and_are_readable() {
        for (value, expected) in [
            ("", "\"\""),
            ("a", "\"a\""),
            ("\n", "\"\\n\""),
            ("\n\n", "\"\\n\\n\""),
            ("a\nb", "|2-\n  a\n  b"),
            ("a\nb\n", "|2\n  a\n  b"),
            ("a\nb\n\n", "|2+\n  a\n  b\n"),
            ("\n a\n", "|2\n\n   a"),
            ("a\n\tb", "\"a\\n\\u0009b\""),
            ("a\n\u{2028}", "\"a\\n\\u2028\""),
            ("a\n\u{2029}", "\"a\\n\\u2029\""),
            ("a\n\u{FEFF}", "\"a\\n\\uFEFF\""),
            ("a\n\u{85}", "\"a\\n\\u0085\""),
        ] {
            let front = front(&[("aozora_colophon", &[value])]);
            let written = format!("---\naozora_colophon: {expected}\n---\n");
            assert_eq!(body(&front, &[]), written, "{value:?}");
            assert_round_trip(&front, &[]);
        }
    }

    #[test]
    fn a_work_without_a_body_or_front_matter_can_be_read_back() {
        assert_eq!(body(&front(&[]), &[]), "");
        assert_round_trip(&front(&[]), &[]);
        assert_round_trip(
            &front(&[]),
            &[paragraph(0, "---", 0), paragraph(0, "---", 0)],
        );
        assert_round_trip(&front(&[("title", &["甲"])]), &[]);
        assert_round_trip(&front(&[]), &[paragraph(0, "\u{FEFF} 甲", 0)]);
    }

    #[test]
    fn every_ascii_character_can_be_read_back_at_every_place() {
        for c in (1..=127).map(char::from) {
            if matches!(c, '\n' | '\r') {
                continue;
            }
            for text in [
                format!("{c}"),
                format!("{c}甲"),
                format!("甲{c}"),
                format!("甲{c}乙"),
                format!("{c}{c}{c}"),
                format!("{c} a"),
                format!("a{c}{c}a{c}{c}a"),
            ] {
                if is_blank(&text) {
                    continue;
                }
                for level in 0..=3 {
                    let around = [
                        paragraph(0, "前", 0),
                        paragraph(level, &text, 0),
                        paragraph(0, "後", 0),
                    ];
                    assert_round_trip(&front(&[("title", &[&text])]), &around);
                }
            }
        }
    }

    #[test]
    fn random_bodies_and_front_matter_can_be_read_back() {
        let mut random = Random(0x9E37_79B9_7F4A_7C15);
        for _ in 0..5_000 {
            let mut entries = Vec::new();
            for name in NAMES {
                match random.below(6) {
                    0 => entries.push((name, vec![random.line()])),
                    1 => entries.push((name, vec![random.line(), random.line()])),
                    2 => {
                        let lines: Vec<_> = (0..random.below(6))
                            .map(|_| match random.below(3) {
                                0 => String::new(),
                                1 => " ".repeat(random.below(5)) + "底本： # - a\"\\",
                                _ => random.line(),
                            })
                            .collect();
                        entries.push((name, vec![lines.join("\n")]));
                    }
                    _ => {}
                }
            }
            assert_round_trip(&FrontMatter { entries }, &random.paragraphs());
        }
    }
}
