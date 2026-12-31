//! 青空文庫のテキストの取り込み。

use std::fs;
use std::io::ErrorKind;

use kotomaki_core::report::{ProjectPath, Report, TextRange, sort_reports};

pub(crate) use self::convert::Counts;
use self::decode::Undecodable;
use self::parts::Parts;
use crate::cli::{Format, ImportArgs};
use crate::output::{Outcome, count_line, import_count_line, import_json, reports_text};

mod accent;
mod codes;
mod context;
mod convert;
mod decode;
mod folder;
mod jis;
mod notes;
mod parts;
mod render;
mod scan;

/// 元のファイルを取り込んだ結果。
#[derive(Debug, PartialEq)]
struct Imported {
    /// 書き出す順の、ファイルの名前と中身。文字として読めなければ `None`。
    files: Option<[(&'static str, String); 3]>,
    reports: Vec<Report>,
    counts: Counts,
}

/// 元のファイルを取り込み、出力先に作品を書き出す。処理を実行できなければ、日本語の理由を返す。
pub(crate) fn run(args: &ImportArgs) -> Result<Outcome, String> {
    let shown = args.source.display();
    match fs::metadata(&args.source) {
        Ok(found) if found.is_dir() => {
            return Err(format!(
                "元のファイル「{shown}」はフォルダです。青空文庫のテキストのファイルを指定してください"
            ));
        }
        Err(cause) if matches!(cause.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            return Err(format!("元のファイル「{shown}」がありません"));
        }
        _ => {}
    }
    folder::prepare(&args.folder)?;

    let name = args
        .source
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    let imported = match fs::read(&args.source) {
        Ok(bytes) => import(&name, &bytes),
        Err(_) => Imported {
            files: None,
            reports: vec![codes::UNREADABLE_FILE.report(
                ProjectPath::new(&name),
                None,
                "元のファイルを開けません。読む権限があることを確かめてください",
            )],
            counts: Counts::default(),
        },
    };
    if let Some(files) = &imported.files {
        folder::write_new(&args.folder, files)?;
    }

    let Imported {
        reports, counts, ..
    } = imported;
    let stdout = match args.format {
        Format::Text => reports_text(&reports) + &import_count_line(counts) + &count_line(&reports),
        Format::Json => import_json(counts, &reports),
    };
    Ok(Outcome::new(stdout, String::new(), &reports))
}

/// 元のファイルのバイト列から、作品のファイルの中身を作る。`name` は、報告に出すファイル名。
fn import(name: &str, bytes: &[u8]) -> Imported {
    let path = ProjectPath::new(name);
    let source = match decode::decode(bytes) {
        Ok(source) => source,
        Err(Undecodable { at }) => {
            let report = codes::UNDECODABLE.report(
                path,
                Some(TextRange { start: at, end: at }),
                "ここから UTF-8 としても Shift_JIS としても読めないので、取り込みませんでした",
            );
            return Imported {
                files: None,
                reports: vec![report],
                counts: Counts::default(),
            };
        }
    };
    let Parts {
        front,
        body,
        mut reports,
    } = parts::split(&source, &path);
    let after_body = source.lines().get(body.end).cloned().unwrap_or_default();
    let after_body: String = source.chars[after_body].iter().collect();
    let work = convert::convert(&source, body, &path);
    let mut counts = work.counts;
    // 本文を終わらせた注記は、本文の行に入らないので、`convert` では数えられない。
    if parts::is_end_of_body(&after_body) {
        counts.converted += 1;
    }
    reports.extend(work.reports);
    sort_reports(&mut reports);
    Imported {
        files: Some([
            ("010_本文.md", render::body(&front, &work.paragraphs)),
            (
                "_kotomaki.rules",
                render::rules(&work.paragraphs, &work.marks),
            ),
            ("kotomaki.toml", render::CONFIG.to_owned()),
        ]),
        reports,
        counts,
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use kotomaki_core::lint::{FsAssetLookup, lint_file};
    use kotomaki_core::markdown::{BodyProfile, FileInput, ReadOptions, read_file};
    use kotomaki_core::model::BlockKind;
    use kotomaki_core::report::{Position, Severity};
    use kotomaki_rules::model::Atom;
    use kotomaki_rules::syntax::{LineKind, parse_file};

    use super::*;

    /// 元の書き方、本文の文字、ルビと注記の数。
    type Part = (&'static str, &'static str, usize);

    /// どの順につないでも、本文の文字と数が、それぞれをつないだものになる部品。
    const PARTS: &[Part] = &[
        ("甲", "甲", 0),
        ("山路", "山路", 0),
        ("を登りながら、", "を登りながら、", 0),
        ("　", "　", 0),
        (" ", " ", 0),
        ("\t", "\t", 0),
        ("\u{1}", "\u{1}", 0),
        ("\u{B}\u{C}", "\u{B}\u{C}", 0),
        ("\u{2028}", "\u{2028}", 0),
        ("\u{FEFF}", "\u{FEFF}", 0),
        ("#*\\\"{a}|", "#*\\\"{a}|", 0),
        ("》］〔本全集〕", "》］〔本全集〕", 0),
        ("※乙", "※乙", 0),
        ("／＼", "〳〵", 0),
        ("／″＼", "〴〵", 0),
        ("〔e'tude〕", "étude", 0),
        ("漢字《かんじ》", "漢字", 1),
        ("｜その人《ひと》", "その人", 1),
        ("〔re'sume'〕《レジュメ》", "résumé", 1),
        ("、《てん》", "、", 1),
        ("丙《》", "丙", 1),
        ("丁《a|b》", "丁", 1),
        ("戊《ぼ［＃「ぼ」はママ］》", "戊", 2),
        ("己《※［＃「口＋世」、U+546D、123-4］》", "己", 2),
        ("※［＃「てへん＋劣」、第3水準1-84-77］", "挘", 1),
        ("※［＃「口＋世」、U+546D、123-4］《せ》", "\u{546D}", 2),
        ("※［＃「謎の字」、12-3］", "〓", 1),
        (
            "※［＃「謎の字」、12-3］［＃「※［＃「謎の字」、12-3］」に傍点］",
            "〓",
            2,
        ),
        ("猫［＃「猫」に傍点］", "猫", 1),
        ("猫［＃「犬」に傍線］", "猫", 1),
        ("［＃「山路」は大見出し］", "", 1),
        ("12［＃「12」は縦中横］", "12", 1),
        ("［＃傍点］", "", 1),
        ("［＃傍点終わり］", "", 1),
        ("［＃太字］庚［＃太字終わり］", "庚", 2),
        ("［＃中見出し］", "", 1),
        ("［＃中見出し終わり］", "", 1),
        ("［＃ここから２字下げ］", "", 1),
        ("［＃ここから３字下げ、折り返して４字下げ］", "", 1),
        ("［＃ここで字下げ終わり］", "", 1),
        ("［＃ここから罫囲み］", "", 1),
        ("［＃ここで罫囲み終わり］", "", 1),
        ("［＃ここから小見出し］", "", 1),
        ("［＃ここで小見出し終わり］", "", 1),
        ("［＃５字下げ］", "", 1),
        ("［＃地付き］", "", 1),
        ("［＃地から２字上げ］", "", 1),
        ("［＃改丁］", "", 1),
        ("［＃ページの左右中央］", "", 1),
        ("［＃割り注］辛［＃割り注終わり］", "辛", 2),
        ("壬［＃「壬」は底本では「任」］", "壬", 1),
        ("［＃（テ）］［＃二］", "", 2),
        ("［＃\"\\\u{1}謎［＃改丁］］", "", 1),
        ("癸［＃本文終わり］", "癸", 1),
    ];

    /// 行の終わりまでが文字になるので、行の最後にだけ置く部品。
    const TAILS: &[Part] = &[
        ("《みち", "《みち", 1),
        ("｜甲", "｜甲", 0),
        ("［＃「猫」に傍点", "［＃「猫」に傍点", 1),
        ("《甲《おつ》［＃改丁］", "《甲《おつ》［＃改丁］", 1),
        (
            "［＃［＃改丁］｜甲《おつ》",
            "［＃［＃改丁］｜甲《おつ》",
            1,
        ),
    ];

    /// どの順にもつながる、記号と注記の断片。
    const FRAGMENTS: &[&str] = &[
        "\n",
        "\n",
        "\r\n",
        "\r",
        "［",
        "＃",
        "］",
        "［＃",
        "［＃",
        "］",
        "《",
        "》",
        "｜",
        "※",
        "※［＃",
        "〔",
        "〕",
        "e'",
        "／",
        "″",
        "＼",
        "「",
        "」",
        "は",
        "に傍点",
        "傍点",
        "終わり",
        "ここから",
        "ここで",
        "３字下げ",
        "字下げ",
        "、",
        "折り返して",
        "地付き",
        "地から",
        "１字上げ",
        "改丁",
        "大見出し",
        "太字",
        "縦中横",
        "割り注",
        "ママ",
        "底本",
        "底本：",
        "本文終わり",
        "［＃本文終わり］",
        "----------",
        "テキスト中に現れる記号について",
        "第3水準1-84-77",
        "U+546D",
        "U+0",
        "1-4-87",
        "猫",
        "猫",
        "甲乙",
        "あ",
        "ア",
        "Z",
        "1",
        "|",
        "\"",
        "\\",
        "#",
        "---",
        " ",
        "　",
        "\t",
        "\u{1}",
        "\u{85}",
        "\u{2028}",
        "\u{FEFF}",
        "\u{301}",
        "\u{E0100}",
        "𠮷",
    ];

    struct Random(u64);

    impl Random {
        fn below(&mut self, end: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % end as u64) as usize
        }

        fn pick<T: Copy>(&mut self, from: &[T]) -> T {
            from[self.below(from.len())]
        }
    }

    /// 重なりも数えて、`text` の中に `needle` が現れる数。
    fn occurrences(text: &str, needle: &str) -> usize {
        text.char_indices()
            .filter(|(at, _)| text[*at..].starts_with(needle))
            .count()
    }

    /// 2回取り込んで同じ結果になり、書き出したものを誤りなく読み直せて、どの引用も1か所だけに
    /// 当たることを確かめる。取り込んだ結果と、読み直した段落の文字を返す。
    #[track_caller]
    fn import_and_read_back(bytes: &[u8]) -> Option<(Imported, Vec<String>)> {
        let original = String::from_utf8_lossy(bytes);
        let imported = import("a.txt", bytes);
        assert_eq!(imported, import("a.txt", bytes), "{original:?}");
        let Some(
            [
                (body_name, body),
                (rules_name, rules),
                (config_name, config),
            ],
        ) = &imported.files
        else {
            assert_eq!(imported.reports.len(), 1, "{bytes:?}");
            assert_eq!(imported.counts, Counts::default(), "{bytes:?}");
            return None;
        };
        assert_eq!(
            [*body_name, *rules_name, *config_name],
            ["010_本文.md", "_kotomaki.rules", "kotomaki.toml"]
        );
        assert_eq!(config, "[body]\nreading = \"novel\"\n");

        let input = FileInput {
            path: body_name,
            bytes: body.as_bytes(),
        };
        let options = ReadOptions {
            profile: BodyProfile::Novel,
        };
        let file = read_file(input, &options);
        let assets = FsAssetLookup::new(Path::new("."));
        assert_eq!(lint_file(&file, &assets), [], "{original:?}");
        let mut paragraphs = Vec::new();
        let mut front_end = 0;
        for block in file.blocks() {
            match block.kind {
                BlockKind::Metadata => front_end = block.source.end,
                BlockKind::SceneBreak => {}
                BlockKind::Paragraph | BlockKind::Heading { .. } => {
                    paragraphs.push(block.text.as_ref().unwrap().as_str().to_owned());
                }
                _ => panic!("{:?}: {original:?}", block.kind),
            }
        }
        let written = body[front_end..].lines().filter(|line| !line.is_empty());
        assert_eq!(paragraphs.len(), written.count(), "{original:?}");

        let read = parse_file(&ProjectPath::new(rules_name), rules.as_bytes());
        assert_eq!(read.reports, [], "{original:?}");
        let text = paragraphs.join("\n");
        for line in &read.lines {
            let LineKind::Definition(line) = &line.kind else {
                panic!("{line:?}: {original:?}");
            };
            let pattern = line.definition.pattern.as_ref().unwrap();
            match &pattern.branches[0].items[0].atom {
                Atom::Quote {
                    prefix,
                    exact,
                    suffix,
                } => {
                    let quoted = format!("{prefix}{exact}{suffix}");
                    assert_eq!(occurrences(&text, &quoted), 1, "{quoted:?}: {original:?}");
                }
                Atom::Reference { .. } => {}
                atom => panic!("{atom:?}: {original:?}"),
            }
        }
        Some((imported, paragraphs))
    }

    fn run_on(source: &Path, folder: &Path) -> Result<(u8, String), String> {
        let args = ImportArgs {
            source: source.to_owned(),
            folder: folder.to_owned(),
            format: Format::Text,
        };
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let code = run(&args)?.write(&mut stdout, &mut stderr)?;
        assert_eq!(stderr, b"");
        Ok((code, String::from_utf8(stdout).unwrap()))
    }

    #[test]
    fn mistaken_paths_stop_the_import_and_leave_the_source() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("猫.txt");
        fs::write(&source, "題\n著者\n\n本文\n").unwrap();
        let folder = temp.path().join("作品");
        for (source, folder, reason) in [
            (&folder, &source, "がありません"),
            (&source.join("下"), &folder, "がありません"),
            (&temp.path().to_owned(), &source, "はフォルダです"),
            (&source, &source, "はフォルダではありません"),
        ] {
            let stopped = run_on(source, folder).unwrap_err();
            assert!(stopped.contains(reason), "{stopped}");
        }
        assert!(!folder.exists());
        assert_eq!(fs::read_to_string(&source).unwrap(), "題\n著者\n\n本文\n");
    }

    #[cfg(unix)]
    #[test]
    fn source_that_cannot_be_opened_is_reported() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::symlink;

        let temp = tempfile::tempdir().unwrap();
        // 自分を指すリンクは、root で動かしても開けない。
        let source = temp.path().join("輪.txt");
        symlink("輪.txt", &source).unwrap();
        let folder = temp.path().join("作品");
        let (code, stdout) = run_on(&source, &folder).unwrap();
        assert_eq!(code, 1);
        assert_eq!(
            stdout,
            "輪.txt: エラー: 元のファイルを開けません。読む権限があることを確かめてください \
             [import/unreadable-file]\n\
             変換 0 件、情報として残した注記 0 件、報告だけの注記 0 件\n\
             エラー 1 件、警告 0 件\n"
        );
        assert!(!folder.exists());

        // Unicode でない名前のファイルは、macOS では作れない。
        if cfg!(target_os = "linux") {
            let source = temp.path().join(OsStr::from_bytes(b"\xff.txt"));
            fs::write(&source, b"\xff").unwrap();
            let (code, stdout) = run_on(&source, &folder).unwrap();
            assert_eq!(code, 1);
            assert!(stdout.starts_with("\u{fffd}.txt:1:1: エラー: "), "{stdout}");
        }
    }

    fn total(counts: Counts) -> usize {
        counts.converted + counts.kept_as_info + counts.reported_only
    }

    #[test]
    fn a_work_becomes_three_files_and_ordered_reports() {
        let source = "題［＃「題」に傍点］\n著者\n\n\
                      猫《ねこ》［＃謎］と《みち\n［＃太字］犬\n［＃本文終わり］\n底本：「甲」［＃改丁］\n";
        let (imported, _) = import_and_read_back(source.as_bytes()).unwrap();
        let body = r#"---
title: "題［＃「題」に傍点］"
author: "著者"
aozora_colophon: |2
  底本：「甲」［＃改丁］
---
猫と《みち
犬
"#;
        let rules = r#"aozora.ruby.0001 : <"" "猫" ""> : ruby="ねこ"
aozora.note.0002 : <"" "猫" ""> : aozora_note="［＃謎］"
aozora.note.0003 : <"" "犬" ""> : aozora_note="［＃太字］"
"#;
        let [(_, actual_body), (_, actual_rules), _] = imported.files.unwrap();
        assert_eq!(actual_body, body);
        assert_eq!(actual_rules, rules);
        let reports: Vec<_> = imported
            .reports
            .iter()
            .map(|report| {
                let start = report.range.unwrap().start;
                (start.line, start.column, report.code.as_str())
            })
            .collect();
        assert_eq!(
            reports,
            [
                (4, 6, "import/unknown-note"),
                (4, 11, "import/unclosed-mark"),
                (5, 1, "import/unpaired-note"),
            ]
        );
        assert_eq!(
            imported.counts,
            Counts {
                converted: 2,
                kept_as_info: 2,
                reported_only: 1,
            }
        );
    }

    #[test]
    fn unreadable_bytes_give_one_error_and_no_work() {
        let imported = import("猫.txt", b"\x88\x9F\r\n\x88\x9F\xF0\x40");
        assert_eq!(imported.files, None);
        assert_eq!(imported.counts, Counts::default());
        let [report] = &imported.reports[..] else {
            panic!("{:?}", imported.reports);
        };
        assert_eq!(report.code.as_str(), "import/undecodable");
        assert_eq!(report.severity, Severity::Error);
        assert_eq!(report.path.as_str(), "猫.txt");
        assert!(report.message.contains("UTF-8") && report.message.contains("Shift_JIS"));
        let at = Position {
            offset: 6,
            line: 2,
            column: 2,
        };
        assert_eq!(report.range, Some(TextRange { start: at, end: at }));
    }

    #[test]
    fn any_file_name_is_accepted() {
        for name in ["", ".", "..", "a\\b.txt", "/a//b", "C:\\猫.txt", "\n"] {
            assert_eq!(import(name, b"\0").reports.len(), 1, "{name:?}");
            assert_eq!(import(name, b"").reports.len(), 3, "{name:?}");
        }
    }

    #[test]
    fn every_ruby_and_note_is_counted_once_and_no_text_is_lost() {
        let mut random = Random(0x9E37_79B9_7F4A_7C15);
        for _ in 0..3_000 {
            let mut source = String::from("題［＃改丁］\n著者\n\n");
            if random.below(4) == 0 {
                source += "----------\n【テキスト中に現れる記号について】\n\n《》：ルビ\n［＃］：注\n----------\n";
            }
            let mut expected = Vec::new();
            let mut count = 0;
            for _ in 0..random.below(8) {
                let mut text = String::new();
                let mut parts: Vec<Part> =
                    (0..random.below(7)).map(|_| random.pick(PARTS)).collect();
                if random.below(6) == 0 {
                    parts.push(random.pick(TAILS));
                }
                for (written, read, notes) in parts {
                    source += written;
                    text += read;
                    count += notes;
                }
                source += random.pick(&["\n", "\r\n", "\r"]);
                if !text.trim_matches([' ', '\t', '　']).is_empty() {
                    expected.push(text);
                }
            }
            if random.below(2) == 0 {
                source += "　［＃本文終わり］\n";
                count += 1;
            }
            source += "底本：「甲」［＃「甲」に傍点］\n";
            let (imported, paragraphs) = import_and_read_back(source.as_bytes()).unwrap();
            assert_eq!(paragraphs, expected, "{source:?}");
            assert_eq!(total(imported.counts), count, "{source:?}");
        }
    }

    #[test]
    fn any_sequence_of_marks_can_be_imported() {
        let mut random = Random(0xD1B5_4A32_D192_ED03);
        for _ in 0..4_000 {
            let source: String = (0..random.below(40))
                .map(|_| random.pick(FRAGMENTS))
                .collect();
            assert!(import_and_read_back(source.as_bytes()).is_some());
        }
        for _ in 0..1_000 {
            let bytes: Vec<u8> = (0..random.below(12))
                .map(|_| random.below(256) as u8)
                .collect();
            import_and_read_back(&bytes);
        }
    }
}
