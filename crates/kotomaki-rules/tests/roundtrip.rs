//! 注釈ファイルの読み取りと、正規化した書き出しの往復を確かめる。

use std::fs;
use std::path::Path;

use kotomaki_core::report::ProjectPath;
use kotomaki_rules::syntax::{DefinitionLine, LineKind, parse_file, parse_line};
use kotomaki_rules::writer::{format_definition, format_include};

/// ゴールデンのすべての行の、書いたとおりの文字列と読んだ結果。
fn golden_lines() -> Vec<(String, LineKind)> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let mut lines = Vec::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path
            .extension()
            .is_none_or(|extension| extension != "rules")
        {
            continue;
        }
        let file = parse_file(&ProjectPath::new("a.rules"), &fs::read(path).unwrap());
        for line in file.lines {
            let written = &file.text[line.range.start.offset..line.range.end.offset];
            lines.push((written.to_owned(), line.kind));
        }
    }
    lines
}

fn definition(line: &str) -> DefinitionLine {
    match parse_line(line) {
        Ok(LineKind::Definition(read)) => DefinitionLine::clone(&read),
        other => panic!("{line}: {other:?}"),
    }
}

/// 文字列と正規表現の外の空白を、すべて2つにする。
fn widen_spaces(line: &str) -> String {
    let mut out = String::new();
    let mut quote = None;
    let mut escaped = false;
    for c in line.chars() {
        out.push(c);
        match quote {
            Some(_) if escaped => escaped = false,
            Some(_) if c == '\\' => escaped = true,
            Some(end) if c == end => quote = None,
            Some(_) => {}
            None if c == '"' || c == '/' => quote = Some(c),
            None if c == ' ' => out.push(' '),
            None => {}
        }
    }
    out
}

#[test]
fn golden_definitions_survive_writing_and_reading_again() {
    let (mut canonical, mut rewritten) = (0, 0);
    for (written, kind) in golden_lines() {
        let LineKind::Definition(read) = kind else {
            continue;
        };
        let line = format_definition(&read.definition)
            .unwrap_or_else(|error| panic!("{written}: {error:?}"));
        let again = definition(&line);
        assert_eq!(again.definition, read.definition, "{written}");
        assert!(again.canonical, "{line}");
        assert_eq!(format_definition(&again.definition), Ok(line.clone()));

        assert_eq!(read.canonical, line == written, "{written}");
        if read.canonical {
            canonical += 1;
        } else {
            rewritten += 1;
        }

        let widened = widen_spaces(&line);
        assert_ne!(widened, line);
        for spaced in [widened, format!(" {line}"), format!("{line} ")] {
            let read_spaced = definition(&spaced);
            assert_eq!(read_spaced.definition, read.definition, "{spaced}");
            assert!(!read_spaced.canonical, "{spaced}");
        }
    }
    assert!(
        canonical >= 50 && rewritten >= 1,
        "確かめた定義が少なすぎる: 正規化した行 {canonical}、ほかの行 {rewritten}"
    );
}

#[test]
fn golden_includes_survive_writing_and_reading_again() {
    let (mut canonical, mut rewritten) = (0, 0);
    for (written, kind) in golden_lines() {
        let LineKind::Include(read) = kind else {
            continue;
        };
        let line =
            format_include(&read.path).unwrap_or_else(|error| panic!("{written}: {error:?}"));
        let Ok(LineKind::Include(again)) = parse_line(&line) else {
            panic!("{line}");
        };
        assert_eq!(again.path, read.path, "{written}");
        assert_eq!(format_include(&again.path), Ok(line.clone()));
        if line == written {
            canonical += 1;
        } else {
            rewritten += 1;
        }
    }
    assert!(
        canonical >= 1 && rewritten >= 1,
        "確かめた指定が少なすぎる: 正規化した行 {canonical}、ほかの行 {rewritten}"
    );
}
