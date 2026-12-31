//! 本文の並びと、効く注釈と CSS を表示する一覧のコマンド。

use kotomaki_core::project::Inheritance;
use kotomaki_core::report::Report;

use crate::cli::{Format, ListArgs};
use crate::output::{FileEntry, Outcome, list_json, list_text, reports_text};
use crate::rules::{affecting, list_entries, list_reports, load};
use crate::target::{Failure, find_edition, open, scoped};

/// 一覧を作る。処理を実行できなければ、日本語の理由を返す。
pub(crate) fn run(args: &ListArgs) -> Result<Outcome, String> {
    let (files, reports) = match collect(args) {
        Ok((files, reports)) => (Some(files), reports),
        Err(Failure::Config(reports)) => (None, reports),
        Err(Failure::CannotRun(reason)) => return Err(reason),
    };
    let files = files.as_deref();
    let (stdout, stderr) = match args.common.format {
        Format::Text => (
            files.map(list_text).unwrap_or_default(),
            reports_text(&reports),
        ),
        Format::Json => (
            list_json(files.unwrap_or_default(), &reports),
            String::new(),
        ),
    };
    Ok(Outcome::new(stdout, stderr, &reports))
}

fn collect(args: &ListArgs) -> Result<(Vec<FileEntry>, Vec<Report>), Failure> {
    let opened = open(&args.common.target)?;
    let project = &opened.project;
    let mut reports = project.reports().to_vec();
    let edition = match &args.edition {
        Some(name) => {
            let (layers, missing) = project.edition_layers(find_edition(project.config(), name)?);
            reports.extend(missing);
            Some(layers)
        }
        None => None,
    };
    let editions: Vec<_> = edition.iter().collect();
    let rule_set = load(project, &editions);
    reports.extend(list_reports(&rule_set));
    let files = opened
        .files
        .iter()
        .map(|path| {
            let Inheritance { rules, css } =
                project.inheritance(path, edition.as_ref(), rule_set.stops());
            FileEntry {
                path: path.clone(),
                rules: list_entries(&rule_set, &rules),
                css,
            }
        })
        .collect();
    let keep = affecting(&opened, &editions);
    Ok((files, scoped(reports, &opened.target, &keep)))
}
