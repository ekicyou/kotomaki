//! 本文の検査：本文のファイルをすべて読み、文書にして本文のリンターにかける。

use std::fs;

use kotomaki_core::lint::{FsAssetLookup, UNREADABLE_FILE, lint_document};
use kotomaki_core::markdown::{BodyProfile, FileInput, ReadOptions, read_file};
use kotomaki_core::model::Document;
use kotomaki_core::project::{Project, ReadingMode};
use kotomaki_core::report::{Report, sort_reports};

/// 開けないファイルの報告も含めて、本文の問題をすべて、文書の中の順で返す。
pub(crate) fn check(project: &Project) -> Vec<Report> {
    let options = ReadOptions {
        profile: match project.config().reading {
            ReadingMode::Technical => BodyProfile::Technical,
            ReadingMode::Novel => BodyProfile::Novel,
        },
    };
    let mut files = Vec::new();
    let mut reports = Vec::new();
    for path in project.text_files() {
        match fs::read(project.real_path(path)) {
            Ok(bytes) => {
                let input = FileInput {
                    path: path.as_str(),
                    bytes: &bytes,
                };
                files.push(read_file(input, &options));
            }
            Err(_) => reports.push(UNREADABLE_FILE.report(
                path.clone(),
                "本文のファイルを開けません。ファイルがあることと、読む権限があることを確かめてください",
            )),
        }
    }
    let assets = FsAssetLookup::new(project.root());
    reports.extend(lint_document(&Document::assemble(files), &assets));
    sort_reports(&mut reports);
    reports
}

#[cfg(test)]
mod tests {
    use std::fs;

    use kotomaki_core::report::Severity;
    use tempfile::TempDir;

    use super::*;

    fn open(files: &[(&str, &str)]) -> (TempDir, Project) {
        let temp = tempfile::tempdir().unwrap();
        for (path, content) in files {
            fs::write(temp.path().join(path), content).unwrap();
        }
        let project = Project::open(temp.path()).unwrap();
        (temp, project)
    }

    /// 報告ごとに、パスと種類の名前を空白でつないだもの。
    fn found(project: &Project) -> Vec<String> {
        check(project)
            .iter()
            .map(|report| format!("{} {}", report.path.as_str(), report.code.as_str()))
            .collect()
    }

    #[test]
    fn file_that_cannot_be_opened_is_reported_and_the_others_are_checked() {
        let (temp, project) = open(&[
            ("kotomaki.toml", ""),
            ("010.md", "[](#ない)\n"),
            ("020.md", "[](#ない)\n"),
            ("030.md", "**甲**\n"),
        ]);
        fs::remove_file(temp.path().join("020.md")).unwrap();

        assert_eq!(
            found(&project),
            [
                "010.md body/unresolved-reference",
                "020.md body/unreadable-file",
                "030.md body/format-emphasis",
            ]
        );
        let unreadable = &check(&project)[1];
        assert_eq!(unreadable.severity, Severity::Error);
        assert_eq!(unreadable.range, None);
        assert_eq!(
            unreadable.message,
            "本文のファイルを開けません。ファイルがあることと、読む権限があることを確かめてください"
        );
    }

    #[test]
    fn every_file_is_read_in_the_mode_of_the_project() {
        let files = [("010.md", "甲\n---\n"), ("020.md", "乙\n---\n")];
        let setext = ["010.md body/setext-heading", "020.md body/setext-heading"];
        for (config, expected) in [
            ("", &setext[..]),
            ("[body]\nreading = \"technical\"\n", &setext),
            ("[body]\nreading = \"novel\"\n", &[]),
        ] {
            let (_temp, project) = open(&[&[("kotomaki.toml", config)], &files[..]].concat());
            assert_eq!(found(&project), expected, "{config}");
        }
    }

    #[test]
    fn images_are_looked_up_from_the_root_every_time() {
        let (temp, project) = open(&[("kotomaki.toml", ""), ("010.md", "![図](a.png)\n")]);
        assert_eq!(found(&project), ["010.md body/image-not-found"]);
        fs::write(temp.path().join("a.png"), "").unwrap();
        assert!(found(&project).is_empty());
    }
}
