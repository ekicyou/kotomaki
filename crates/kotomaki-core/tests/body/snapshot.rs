//! 本文を読んだ結果を、期待する結果のファイルと比べる処理。

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use crate::support::{Case, SNAPSHOT_SUFFIX, cases, dump, file_names, profile_name};

const UPDATE_VARIABLE: &str = "KOTOMAKI_UPDATE_GOLDEN";

/// 期待する結果のファイルの扱い。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// 比べるだけで、何も書かない。
    Compare,
    /// 読んだ結果で書き直し、対応する入力のないものを消す。
    Update,
}

impl Mode {
    /// 環境変数 `KOTOMAKI_UPDATE_GOLDEN` が `1` のときだけ書き直す。
    pub fn from_environment() -> Self {
        if std::env::var_os(UPDATE_VARIABLE).is_some_and(|value| value == "1") {
            Self::Update
        } else {
            Self::Compare
        }
    }
}

/// フォルダのすべての入力を読み、期待する結果と比べる。違いがあれば、すべての違いを行で示す文を返す。
pub fn check(folder: &Path, mode: Mode) -> Result<(), String> {
    let rendered: BTreeMap<String, String> = cases(folder)
        .into_iter()
        .map(|case| {
            let rendered = render(&case);
            (case.snapshot, rendered)
        })
        .collect();
    let existing: BTreeSet<String> = file_names(folder)
        .into_iter()
        .filter(|name| name.ends_with(SNAPSHOT_SUFFIX))
        .collect();

    let mut failures = String::new();
    for (name, actual) in &rendered {
        let path = folder.join(name);
        let expected = existing.contains(name).then(|| fs::read(&path).unwrap());
        if expected.as_deref() == Some(actual.as_bytes()) {
            continue;
        }
        if mode == Mode::Update {
            fs::write(&path, actual).unwrap();
            continue;
        }
        let problem = if expected.is_some() {
            "期待する結果と違う（- が期待、+ が結果）"
        } else {
            "期待する結果のファイルがない"
        };
        let expected = expected.unwrap_or_default();
        let shown = difference(&String::from_utf8_lossy(&expected), actual);
        write!(failures, "\n{name}: {problem}\n{shown}").unwrap();
    }
    for name in existing.iter().filter(|name| !rendered.contains_key(*name)) {
        if mode == Mode::Update {
            fs::remove_file(folder.join(name)).unwrap();
        } else {
            writeln!(failures, "\n{name}: 対応する入力がない").unwrap();
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{failures}\n結果が正しければ、{UPDATE_VARIABLE}=1 を付けて実行すると書き直す。"
        ))
    }
}

fn render(case: &Case) -> String {
    format!(
        "profile: {}\n{}",
        profile_name(case.profile),
        dump(&case.read())
    )
}

const CONTEXT_LINES: usize = 3;
const COMPARED_PAIRS_LIMIT: usize = 4_000_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    Same,
    Removed,
    Added,
}

/// 2つの文字列の違いを、前後の行を付けて行ごとに示す。
pub fn difference(expected: &str, actual: &str) -> String {
    let expected: Vec<&str> = expected.split_inclusive('\n').collect();
    let actual: Vec<&str> = actual.split_inclusive('\n').collect();
    let changes = line_changes(&expected, &actual);

    let mut near = vec![false; changes.len()];
    for (at, (change, _)) in changes.iter().enumerate() {
        if *change != Change::Same {
            let end = (at + CONTEXT_LINES + 1).min(changes.len());
            near[at.saturating_sub(CONTEXT_LINES)..end].fill(true);
        }
    }

    let mut shown = String::new();
    let (mut expected_line, mut actual_line) = (1, 1);
    for (at, (change, line)) in changes.iter().enumerate() {
        if near[at] {
            if at == 0 || !near[at - 1] {
                writeln!(
                    shown,
                    "@@ 期待 {expected_line} 行目、結果 {actual_line} 行目"
                )
                .unwrap();
            }
            let mark = match change {
                Change::Same => ' ',
                Change::Removed => '-',
                Change::Added => '+',
            };
            let (body, end) = match line.strip_suffix('\n') {
                Some(body) => (body, ""),
                None => (*line, "（行末に改行がない）"),
            };
            writeln!(shown, "{mark} {}{end}", body.replace('\r', "\\r")).unwrap();
        }
        expected_line += usize::from(*change != Change::Added);
        actual_line += usize::from(*change != Change::Removed);
    }
    shown
}

fn line_changes<'a>(expected: &[&'a str], actual: &[&'a str]) -> Vec<(Change, &'a str)> {
    let head = expected
        .iter()
        .zip(actual)
        .take_while(|(left, right)| left == right)
        .count();
    let tail = expected[head..]
        .iter()
        .rev()
        .zip(actual[head..].iter().rev())
        .take_while(|(left, right)| left == right)
        .count();
    let same =
        |lines: &[&'a str]| -> Vec<_> { lines.iter().map(|line| (Change::Same, *line)).collect() };
    let old = &expected[head..expected.len() - tail];
    let new = &actual[head..actual.len() - tail];

    let mut changes = same(&expected[..head]);
    let (mut i, mut j) = (0, 0);
    // 表の大きさは行数の積になるので、大きく違うときは対応を探さずに全体を示す。
    if old.len().saturating_mul(new.len()) <= COMPARED_PAIRS_LIMIT {
        let width = new.len() + 1;
        let mut common = vec![0_u32; (old.len() + 1) * width];
        for i in (0..old.len()).rev() {
            for j in (0..new.len()).rev() {
                common[i * width + j] = if old[i] == new[j] {
                    common[(i + 1) * width + j + 1] + 1
                } else {
                    common[(i + 1) * width + j].max(common[i * width + j + 1])
                };
            }
        }
        while i < old.len() && j < new.len() {
            if old[i] == new[j] {
                changes.push((Change::Same, old[i]));
                i += 1;
                j += 1;
            } else if common[(i + 1) * width + j] >= common[i * width + j + 1] {
                changes.push((Change::Removed, old[i]));
                i += 1;
            } else {
                changes.push((Change::Added, new[j]));
                j += 1;
            }
        }
    }
    changes.extend(old[i..].iter().map(|line| (Change::Removed, *line)));
    changes.extend(new[j..].iter().map(|line| (Change::Added, *line)));
    changes.extend(same(&expected[expected.len() - tail..]));
    changes
}
