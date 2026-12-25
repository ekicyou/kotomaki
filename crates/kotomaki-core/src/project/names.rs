//! 名前だけで決まる規則：本文に含めるか、NFC、大文字と小文字、番号の桁数。

use std::collections::BTreeMap;

use unicode_normalization::is_nfc;

use super::codes::{CASE_CONFLICT, NOT_NFC, UNEVEN_DIGITS};
use crate::report::{ProjectPath, Related, Report};

pub(crate) const RULES_FILE: &str = "_kotomaki.rules";
pub(crate) const CSS_FILE: &str = "_kotomaki.css";

/// 名前の分類。ファイルかフォルダかは、呼ぶ側が調べる。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NameClass {
    /// 継承に使う、決まった名前。
    Inherited(&'static str),
    /// 中の決まった名前と、大文字と小文字だけが違う名前。
    Misnamed(&'static str),
    /// `_` か `.` で始まる、本文に含めない名前。
    Hidden,
    /// 拡張子が `.md` の名前。
    Markdown,
    /// どれでもない名前。
    Other,
}

pub(crate) fn classify(name: &str) -> NameClass {
    for fixed in [RULES_FILE, CSS_FILE] {
        if name == fixed {
            return NameClass::Inherited(fixed);
        }
        if fold_case(name) == fold_case(fixed) {
            return NameClass::Misnamed(fixed);
        }
    }
    if name.starts_with(['_', '.']) {
        return NameClass::Hidden;
    }
    match name.rsplit_once('.') {
        Some((_, extension)) if extension.eq_ignore_ascii_case("md") => NameClass::Markdown,
        _ => NameClass::Other,
    }
}

/// `folder` にある `names` から、NFC、大文字と小文字、番号の桁数の警告を作る。
///
/// `names` には、本文のファイルと、中に本文のファイルがあるフォルダの名前だけを渡す。
/// 結果は、渡す順によらない。
pub(crate) fn check_names(folder: &ProjectPath, names: &[&str]) -> Vec<Report> {
    let mut names = names.to_vec();
    names.sort_unstable();
    let mut reports = not_nfc(folder, &names);
    reports.extend(case_conflicts(folder, &names));
    reports.extend(uneven_digits(folder, &names));
    reports
}

fn not_nfc(folder: &ProjectPath, names: &[&str]) -> Vec<Report> {
    names
        .iter()
        .filter(|name| !is_nfc(name))
        .map(|name| {
            Report::warning(
                NOT_NFC,
                folder.join(name),
                "名前が Unicode 正規化形式 C（NFC）になっていません",
            )
        })
        .collect()
}

fn case_conflicts(folder: &ProjectPath, names: &[&str]) -> Vec<Report> {
    let mut groups: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for name in names {
        groups.entry(fold_case(name)).or_default().push(name);
    }
    let mut reports = Vec::new();
    for group in groups.values().filter(|group| group.len() > 1) {
        for name in group {
            let others: Vec<&str> = group
                .iter()
                .copied()
                .filter(|other| other != name)
                .collect();
            let report = Report::warning(
                CASE_CONFLICT,
                folder.join(name),
                format!(
                    "大文字と小文字だけが違う名前（{}）が同じフォルダにあります。Windows では一緒に置けません",
                    others.join("、")
                ),
            );
            reports.push(others.iter().fold(report, |report, other| {
                report.with_related(Related {
                    path: folder.join(other),
                    message: "大文字と小文字だけが違う名前".to_owned(),
                    range: None,
                })
            }));
        }
    }
    reports
}

fn uneven_digits(folder: &ProjectPath, names: &[&str]) -> Option<Report> {
    let mut first_names: BTreeMap<usize, &str> = BTreeMap::new();
    for name in names {
        let digits = name.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 {
            first_names.entry(digits).or_insert(name);
        }
    }
    if first_names.len() < 2 {
        return None;
    }
    let examples: Vec<String> = first_names
        .iter()
        .map(|(digits, name)| format!("{digits}桁: {name}"))
        .collect();
    let report = Report::warning(
        UNEVEN_DIGITS,
        folder.clone(),
        format!("番号の桁数がそろっていません（{}）", examples.join("、")),
    );
    Some(first_names.iter().fold(report, |report, (digits, name)| {
        report.with_related(Related {
            path: folder.join(name),
            message: format!("{digits}桁の番号"),
            range: None,
        })
    }))
}

/// 文字ごとに大文字にする。大文字にすると2文字以上になる文字は、そのままにする。
fn fold_case(name: &str) -> String {
    name.chars()
        .map(|c| {
            let mut upper = c.to_uppercase();
            match (upper.next(), upper.next()) {
                (Some(single), None) => single,
                _ => c,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::{Code, Severity};

    /// 渡す順を変えても同じ結果になることも確かめる。
    fn check(folder: &str, names: &[&str]) -> Vec<Report> {
        let folder = ProjectPath::new(folder);
        let reports = check_names(&folder, names);
        let mut names = names.to_vec();
        for _ in 0..names.len() {
            names.rotate_left(1);
            assert_eq!(check_names(&folder, &names), reports, "{names:?}");
        }
        names.reverse();
        assert_eq!(check_names(&folder, &names), reports, "{names:?}");
        for report in &reports {
            assert_eq!(report.severity, Severity::Warning);
            assert_eq!(report.range, None);
        }
        reports
    }

    fn found(reports: &[Report]) -> Vec<(Code, &str)> {
        reports
            .iter()
            .map(|report| (report.code, report.path.as_str()))
            .collect()
    }

    fn related(report: &Report) -> Vec<(&str, &str)> {
        report
            .related
            .iter()
            .map(|related| (related.path.as_str(), related.message.as_str()))
            .collect()
    }

    #[test]
    fn classifies_fixed_names() {
        for (name, class) in [
            ("_kotomaki.rules", NameClass::Inherited(RULES_FILE)),
            ("_kotomaki.css", NameClass::Inherited(CSS_FILE)),
            ("_Kotomaki.rules", NameClass::Misnamed(RULES_FILE)),
            ("_KOTOMAKI.RULES", NameClass::Misnamed(RULES_FILE)),
            ("_kotomaki.CSS", NameClass::Misnamed(CSS_FILE)),
            ("_kotomaki.rules.md", NameClass::Hidden),
            ("_kotomaki", NameClass::Hidden),
            ("kotomaki.rules", NameClass::Other),
            ("人物.rules", NameClass::Other),
        ] {
            assert_eq!(classify(name), class, "{name}");
        }
    }

    #[test]
    fn classifies_other_names() {
        for (name, class) in [
            ("_メモ.md", NameClass::Hidden),
            ("_下書き", NameClass::Hidden),
            (".md", NameClass::Hidden),
            (".git", NameClass::Hidden),
            ("010_序章.md", NameClass::Markdown),
            ("010_序章.MD", NameClass::Markdown),
            ("010_序章.Md", NameClass::Markdown),
            ("a.txt.md", NameClass::Markdown),
            ("a.md.txt", NameClass::Other),
            ("a.markdown", NameClass::Other),
            ("a.ｍｄ", NameClass::Other),
            ("md", NameClass::Other),
            ("010_序章", NameClass::Other),
            ("＿全角.md", NameClass::Markdown),
        ] {
            assert_eq!(classify(name), class, "{name}");
        }
    }

    #[test]
    fn plain_names_make_no_report() {
        assert_eq!(check(".", &[]), []);
        assert_eq!(
            check("本文", &["010_が.md", "020_ガ", "あとがき.md", "a.md"]),
            []
        );
    }

    #[test]
    fn reports_each_name_that_is_not_nfc() {
        let reports = check("本文", &["か\u{3099}.md", "が.md", "は\u{309a}"]);
        assert_eq!(
            found(&reports),
            [
                (NOT_NFC, "本文/か\u{3099}.md"),
                (NOT_NFC, "本文/は\u{309a}")
            ]
        );
        assert_eq!(
            reports[0].message,
            "名前が Unicode 正規化形式 C（NFC）になっていません"
        );
        assert!(reports[0].related.is_empty());
    }

    #[test]
    fn reports_each_name_of_a_case_conflict() {
        let reports = check("本文", &["a.md", "b.md", "A.md", "a.MD"]);
        assert_eq!(
            found(&reports),
            [
                (CASE_CONFLICT, "本文/A.md"),
                (CASE_CONFLICT, "本文/a.MD"),
                (CASE_CONFLICT, "本文/a.md"),
            ]
        );
        let other = "大文字と小文字だけが違う名前";
        assert_eq!(
            related(&reports[1]),
            [("本文/A.md", other), ("本文/a.md", other)]
        );
        assert_eq!(
            reports[1].message,
            "大文字と小文字だけが違う名前（A.md、a.md）が同じフォルダにあります。Windows では一緒に置けません"
        );
    }

    #[test]
    fn compares_case_outside_ascii() {
        assert_eq!(check(".", &["é.md", "É.md"]).len(), 2);
        assert_eq!(check(".", &["ａ.md", "Ａ.md"]).len(), 2);
        assert_eq!(check(".", &["σ.md", "ς.md", "Σ.md"]).len(), 3);
    }

    #[test]
    fn keeps_a_character_whose_uppercase_is_longer() {
        assert_eq!(check(".", &["straße.md", "strasse.md", "STRASSE"]), []);
        assert_eq!(
            found(&check(".", &["straße.md", "STRAßE.md"])),
            [(CASE_CONFLICT, "STRAßE.md"), (CASE_CONFLICT, "straße.md")]
        );
    }

    #[test]
    fn reports_uneven_digits_once_with_the_first_name_of_each_length() {
        let reports = check(
            "020_第一章",
            &["10_別れ.md", "2_再会.md", "3_旅.md", "11_帰郷", "序.md"],
        );
        assert_eq!(found(&reports), [(UNEVEN_DIGITS, "020_第一章")]);
        assert_eq!(
            reports[0].message,
            "番号の桁数がそろっていません（1桁: 2_再会.md、2桁: 10_別れ.md）"
        );
        assert_eq!(
            related(&reports[0]),
            [
                ("020_第一章/2_再会.md", "1桁の番号"),
                ("020_第一章/10_別れ.md", "2桁の番号"),
            ]
        );
    }

    #[test]
    fn orders_uneven_digits_by_length() {
        let reports = check(".", &["010", "10.md", "9章.md"]);
        assert_eq!(found(&reports), [(UNEVEN_DIGITS, ".")]);
        assert_eq!(
            related(&reports[0]),
            [
                ("9章.md", "1桁の番号"),
                ("10.md", "2桁の番号"),
                ("010", "3桁の番号"),
            ]
        );
    }

    #[test]
    fn counts_only_leading_ascii_digits() {
        assert_eq!(check(".", &["10_a.md", "２_b.md", "第3章.md", "序.md"]), []);
        assert_eq!(check(".", &["1_10.md", "2-3.md", "3章"]), []);
        assert_eq!(check(".", &["2_a.md"]), []);
    }

    #[test]
    fn reports_every_kind_for_the_same_names() {
        let reports = check(".", &["1_e\u{301}.md", "1_E\u{301}.md", "02.md"]);
        assert_eq!(
            found(&reports),
            [
                (NOT_NFC, "1_E\u{301}.md"),
                (NOT_NFC, "1_e\u{301}.md"),
                (CASE_CONFLICT, "1_E\u{301}.md"),
                (CASE_CONFLICT, "1_e\u{301}.md"),
                (UNEVEN_DIGITS, "."),
            ]
        );
    }
}
