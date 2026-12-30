//! 注釈ファイルを読んだ構文木と報告を、コミットした期待する結果と比べる。

use std::collections::BTreeSet;
use std::fmt::{Debug, Write as _};
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

use kotomaki_core::model::INSTRUCTIONS;
use kotomaki_core::report::{ProjectPath, Report, TextRange};
use kotomaki_rules::codes::{self, RULE_CODES};
use kotomaki_rules::model::{Content, Definition};
use kotomaki_rules::syntax::{DefinitionLine, LineKind, Newline, RuleFile, parse_file, parse_line};

const UPDATE_VARIABLE: &str = "KOTOMAKI_UPDATE_GOLDEN";

const CONDITION_KEYS: [&str; 28] = [
    "fold",
    "boundary",
    "in",
    "not-in",
    "has",
    "not-has",
    "before",
    "not-before",
    "after",
    "not-after",
    "not-preceded-by",
    "not-followed-by",
    "start",
    "end",
    "length",
    "block",
    "level",
    "anchor",
    "meta",
    "scope",
    "nth",
    "count",
    "interval",
    "block-nth",
    "group",
    "expect",
    "force",
    "suppress",
];

/// ほかのファイルや定義を見て決まり、1つのファイルの読み取りでは出ない種別。
const CODES_BEYOND_ONE_FILE: [&str; 9] = [
    "rules/unreadable-file",
    "rules/self-reference-without-previous",
    "rules/undefined-name",
    "rules/reference-cycle",
    "rules/include-path",
    "rules/include-missing",
    "rules/include-cycle",
    "rules/no-inherit-ineffective",
    "rules/no-inherit-duplicate",
];

fn golden_folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

/// フォルダの中の、注釈ファイルと期待する結果の名前。
fn names(folder: &Path) -> (BTreeSet<String>, BTreeSet<String>) {
    let (inputs, snapshots): (BTreeSet<_>, BTreeSet<_>) = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .partition(|name| name.ends_with(".rules"));
    if let Some(other) = snapshots.iter().find(|name| !name.ends_with(".snap")) {
        panic!("{other}: 入力（.rules）でも期待する結果（.snap）でもない");
    }
    assert!(!inputs.is_empty(), "{}: 入力がない", folder.display());
    (inputs, snapshots)
}

fn path(name: &str) -> ProjectPath {
    ProjectPath::new(&format!("golden/{name}"))
}

/// ゴールデンのすべての入力の、名前と中身と読んだ結果。
fn golden_files() -> Vec<(String, String, RuleFile)> {
    let (inputs, _) = names(&golden_folder());
    let read = |name: String| {
        let text = fs::read_to_string(golden_folder().join(&name)).unwrap();
        let file = parse_file(&path(&name), text.as_bytes());
        (name, text, file)
    };
    inputs.into_iter().map(read).collect()
}

/// すべての入力を読んで、期待する結果と比べる。`update` なら、比べる代わりに書き直し、入力のないものを消す。
fn check(folder: &Path, update: bool) -> Result<(), String> {
    let (inputs, mut leftover) = names(folder);
    let mut failures = String::new();
    for input in inputs {
        let bytes = fs::read(folder.join(&input)).unwrap();
        let actual = snapshot(&path(&input), &parse_file(&path(&input), &bytes));
        let name = input.replace(".rules", ".snap");
        let file = folder.join(&name);
        let expected = leftover.remove(&name).then(|| fs::read(&file).unwrap());
        if expected.as_deref() == Some(actual.as_bytes()) {
            continue;
        }
        if update {
            fs::write(&file, actual).unwrap();
        } else if let Some(expected) = expected {
            let expected = String::from_utf8_lossy(&expected);
            let shown = first_difference(&expected, &actual);
            write!(failures, "\n{name}: 期待する結果と違う\n{shown}").unwrap();
        } else {
            write!(failures, "\n{name}: 期待する結果のファイルがない\n").unwrap();
        }
    }
    for name in leftover {
        if update {
            fs::remove_file(folder.join(name)).unwrap();
        } else {
            write!(failures, "\n{name}: 対応する入力がない\n").unwrap();
        }
    }
    if failures.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{failures}\n{UPDATE_VARIABLE}=1 を付けて実行すると書き直す。\
         違いの全体は、書き直した後の git diff で確かめる。"
    ))
}

fn first_difference(expected: &str, actual: &str) -> String {
    let mut expected = expected.split_inclusive('\n');
    let mut actual = actual.split_inclusive('\n');
    let mut number = 0;
    loop {
        number += 1;
        let (old, new) = (expected.next(), actual.next());
        if old != new || old.is_none() {
            return format!("{number} 行目\n- {old:?}\n+ {new:?}\n");
        }
    }
}

fn snapshot(path: &ProjectPath, file: &RuleFile) -> String {
    let newline = match file.newline {
        Newline::Lf => "lf",
        Newline::CrLf => "crlf",
        Newline::Cr => "cr",
    };
    format!(
        "newline: {newline}\nends-with-newline: {}\n{}",
        file.ends_with_newline,
        dump(path, file)
    )
}

/// 行ごとの種類と構文木と報告。ファイルの改行の種類と、BOM の有無によらない。
///
/// 範囲の横の «» は、その範囲を元の文字列から切り出したもの。
fn dump(path: &ProjectPath, file: &RuleFile) -> String {
    let mut out = String::new();
    let mut reports = file.reports.iter().peekable();
    for line in &file.lines {
        let text = &file.text[line.range.start.offset..line.range.end.offset];
        assert_eq!(line.range.start.line, line.number);
        let kind = match &line.kind {
            LineKind::Blank => "blank",
            LineKind::Comment => "comment",
            LineKind::Include(_) => "include",
            LineKind::NoInherit => "no-inherit",
            LineKind::Definition(_) => "definition",
            LineKind::Invalid => "invalid",
        };
        writeln!(out, "\n{} {kind}", place(file, line.range)).unwrap();
        match &line.kind {
            LineKind::Include(include) => {
                let range = slice(text, &include.path_range);
                writeln!(out, "  path: {:?} {range}", include.path).unwrap();
            }
            LineKind::Definition(definition) => dump_definition(&mut out, text, definition),
            _ => {}
        }
        let on_line = |report: &&Report| {
            let range = report.range.expect("範囲のない報告");
            range.start.line == line.number
        };
        while let Some(report) = reports.next_if(on_line) {
            assert_eq!(&report.path, path);
            assert!(report.related.is_empty() && report.data.is_empty());
            let at = place(file, report.range.unwrap());
            let (severity, code) = (report.severity, report.code.as_str());
            writeln!(out, "  {severity:?} {code} {at}").unwrap();
            writeln!(out, "    {}", report.message).unwrap();
        }
    }
    assert_eq!(reports.next(), None, "行の順に並んでいない報告");
    out
}

fn dump_definition(out: &mut String, text: &str, line: &DefinitionLine) {
    let mut put = |name: &str, value: &dyn std::fmt::Display| {
        writeln!(out, "  {name}: {value}").unwrap();
    };
    let Definition {
        name,
        pattern,
        conditions,
        content: Content { items },
    } = &line.definition;
    put("canonical", &line.canonical);
    if line.definition.is_disabling() {
        put("disabling", &true);
    }
    let at_name = slice(text, &line.fields.name);
    put("name", &format_args!("{:?} {at_name}", name.as_str()));
    put("match", &slice(text, &line.fields.pattern));
    for branch in pattern.iter().flat_map(|pattern| &pattern.branches) {
        put("  branch", &format_args!("{} part(s)", branch.items.len()));
        for item in &branch.items {
            put("    part", &shown(item));
        }
    }
    for condition in conditions {
        put("  condition", &shown(condition));
    }
    put("content", &slice(text, &line.fields.content));
    for item in items {
        put("  item", &shown(item));
    }
    let references = line.definition.references();
    assert_eq!(references.len(), line.uses.len());
    for (used, range) in references.iter().zip(&line.uses) {
        let (name, role) = (used.name.as_str(), used.role);
        let at = slice(text, range);
        put("use", &format_args!("{role:?} {name:?} {at}"));
    }
}

/// 構文木の値。読みやすくするため、書かれていない項目を省く。
fn shown(value: &impl Debug) -> String {
    let mut shown = format!("{value:?}");
    for absent in [
        ", filter: []",
        ", repeat: None",
        ", label: None",
        ", target: None",
    ] {
        shown = shown.replace(absent, "");
    }
    shown
}

/// `行:列-行:列` と、その範囲の文字列。
fn place(file: &RuleFile, TextRange { start, end }: TextRange) -> String {
    format!(
        "{}:{}-{}:{} «{}»",
        start.line,
        start.column,
        end.line,
        end.column,
        &file.text[start.offset..end.offset]
    )
}

/// 行の中のバイトの範囲と、その範囲の文字列。
fn slice(line: &str, range: &Range<usize>) -> String {
    format!("{range:?} «{}»", &line[range.clone()])
}

/// 列挙の値の名前を、注釈ファイルに書く形（`NotIn` なら `not-in`）にする。
fn written_name(value: &impl Debug) -> String {
    let debug = format!("{value:?}");
    let mut name = String::new();
    for c in debug.chars().take_while(char::is_ascii_alphanumeric) {
        if c.is_ascii_uppercase() && !name.is_empty() {
            name.push('-');
        }
        name.push(c.to_ascii_lowercase());
    }
    name
}

fn set<'a>(names: impl IntoIterator<Item = &'a str>) -> BTreeSet<String> {
    names.into_iter().map(str::to_owned).collect()
}

#[test]
fn golden_inputs_match_their_snapshots() {
    let update = std::env::var_os(UPDATE_VARIABLE).is_some_and(|value| value == "1");
    if let Err(message) = check(&golden_folder(), update) {
        panic!("{message}");
    }
}

#[test]
fn golden_inputs_cover_every_condition_instruction_and_code() {
    let mut conditions = BTreeSet::new();
    let mut instructions = BTreeSet::new();
    let mut found = set([codes::INVALID_UTF8.code.as_str()]);
    for (_, _, file) in golden_files() {
        found.extend(file.reports.iter().map(|r| r.code.as_str().to_owned()));
        for line in &file.lines {
            if let LineKind::Definition(line) = &line.kind {
                let definition = &line.definition;
                conditions.extend(definition.conditions.iter().map(written_name));
                let written = definition.content.instructions();
                instructions.extend(written.map(|(instruction, _)| written_name(instruction)));
            }
        }
    }
    assert_eq!(conditions, set(CONDITION_KEYS));
    assert_eq!(instructions, set(INSTRUCTIONS));

    found.extend(set(CODES_BEYOND_ONE_FILE));
    let all = RULE_CODES.iter().map(|rule| rule.code.as_str());
    assert_eq!(found, set(all));
}

#[test]
fn condition_keys_are_the_ones_the_reader_knows() {
    let problems = parse_line("a : \"b\" 知らないキー=1 :").unwrap_err();
    let (_, keys) = problems[0].message.split_once("書けるキーは").unwrap();
    assert_eq!(set(keys.split('`').skip(1).step_by(2)), set(CONDITION_KEYS));
}

#[test]
fn line_ends_and_bom_do_not_change_what_is_read() {
    for (name, text, lf) in golden_files() {
        assert!(!text.contains('\r') && !text.starts_with('\u{feff}'));
        for (bom, end, newline) in [
            ("", "\r\n", Newline::CrLf),
            ("", "\r", Newline::Cr),
            ("\u{feff}", "\n", Newline::Lf),
            ("\u{feff}", "\r\n", Newline::CrLf),
        ] {
            let changed = format!("{bom}{}", text.replace('\n', end));
            let read = parse_file(&path(&name), changed.as_bytes());
            let shown = format!("{name} {bom:?} {end:?}");
            let kinds = |file: &RuleFile| -> Vec<_> {
                file.lines.iter().map(|line| line.kind.clone()).collect()
            };
            assert_eq!(kinds(&read), kinds(&lf), "{shown}");
            assert_eq!(
                dump(&path(&name), &read),
                dump(&path(&name), &lf),
                "{shown}"
            );
            assert_eq!(read.text, changed, "{shown}");
            assert_eq!(read.newline, newline, "{shown}");
            assert_eq!(read.ends_with_newline, lf.ends_with_newline, "{shown}");
        }
    }
}

#[test]
fn a_file_that_is_not_utf8_gives_one_report_and_no_lines() {
    let mut bytes = "人物 : \"岡本\" :\n敵 : \"".as_bytes().to_vec();
    bytes.extend(b"\x89\xaa :\n");
    let file = parse_file(&path("a.rules"), &bytes);
    assert_eq!((file.text.as_str(), file.lines.len()), ("", 0));
    let [report] = file.reports.as_slice() else {
        panic!("{:?}", file.reports);
    };
    assert_eq!(report.code, codes::INVALID_UTF8.code);
    assert_eq!(report.path, path("a.rules"));
    let range = report.range.unwrap();
    assert_eq!((range.start.line, range.start.column), (2, 6));
    assert_eq!(range.start, range.end);
    assert!(report.message.contains("UTF-8 にして保存し直してください"));
}

#[test]
fn changed_missing_and_leftover_snapshots_fail_until_updated() {
    let temp = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| fs::write(temp.path().join(name), text).unwrap();
    write("a.rules", "a : \"b\" :\n");
    write("old.snap", "");
    let message = check(temp.path(), false).unwrap_err();
    assert!(message.contains("a.snap: 期待する結果のファイルがない"));
    assert!(message.contains("old.snap: 対応する入力がない"));

    check(temp.path(), true).unwrap();
    check(temp.path(), false).unwrap();
    assert!(!temp.path().join("old.snap").exists());

    let correct = fs::read_to_string(temp.path().join("a.snap")).unwrap();
    for wrong in [
        correct.replace("canonical: true", "canonical: false"),
        correct.replace('\n', "\r\n"),
        correct.trim_end().to_owned(),
        format!("{correct}\n"),
    ] {
        write("a.snap", &wrong);
        let message = check(temp.path(), false).unwrap_err();
        assert!(message.contains("a.snap: 期待する結果と違う"), "{message}");
    }
}
