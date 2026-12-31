//! 引数の定義と、引数の誤りの日本語の説明。

use std::path::PathBuf;

use clap::builder::ArgAction;
use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{Arg, Args, Parser, Subcommand, ValueEnum};

use crate::output::escaped;

const HELP_TEMPLATE: &str = "\
{about-with-newline}
使い方: {usage}

{all-args}
";

const USAGE: &str = "\
kotomaki list [対象] [--edition <名前>] [--format <形式>]
        kotomaki check [対象] [--format <形式>]
        kotomaki import <元のファイル> <出力先> [--format <形式>]";

const HOW_TO_USE: &str =
    "使い方を見るには、kotomaki --help か kotomaki <サブコマンド> --help を実行してください。";

/// 言巻：テキストに注釈とスタイルを合成して組む日本語組版システム
#[derive(Debug, Parser)]
#[command(
    name = "kotomaki",
    version,
    help_template = HELP_TEMPLATE,
    override_usage = USAGE,
    subcommand_help_heading = "サブコマンド",
    disable_help_subcommand = true,
    disable_help_flag = true,
    disable_version_flag = true,
    arg = help_flag(),
    arg = version_flag(),
)]
pub(crate) struct Cli {
    #[command(subcommand)]
    pub(crate) command: Command,
}

/// サブコマンドと、その引数。
#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// 本文の並びと、効く注釈と CSS を表示する
    #[command(
        help_template = HELP_TEMPLATE,
        override_usage = "kotomaki list [対象] [--edition <名前>] [--format <形式>]",
        next_line_help = true,
        disable_help_flag = true,
        arg = help_flag(),
    )]
    List(ListArgs),
    /// 問題を報告する
    #[command(
        help_template = HELP_TEMPLATE,
        override_usage = "kotomaki check [対象] [--format <形式>]",
        next_line_help = true,
        disable_help_flag = true,
        arg = help_flag(),
    )]
    Check(CheckArgs),
    /// 青空文庫のテキストを、言巻の作品として取り込む
    #[command(
        help_template = HELP_TEMPLATE,
        override_usage = "kotomaki import <元のファイル> <出力先> [--format <形式>]",
        next_line_help = true,
        disable_help_flag = true,
        arg = help_flag(),
    )]
    Import(ImportArgs),
}

#[derive(Debug, Args)]
pub(crate) struct ListArgs {
    #[command(flatten)]
    pub(crate) common: CommonArgs,
    /// 出力の設定の名前。指定すると、その設定の注釈と CSS を加えて表示する
    #[arg(
        long,
        value_name = "名前",
        help_heading = "オプション",
        display_order = 0
    )]
    pub(crate) edition: Option<String>,
}

#[derive(Debug, Args)]
pub(crate) struct CheckArgs {
    #[command(flatten)]
    pub(crate) common: CommonArgs,
}

#[derive(Debug, Args)]
pub(crate) struct ImportArgs {
    /// 青空文庫のテキストのファイル。ルビと注記の付いた .txt を指定する
    #[arg(value_name = "元のファイル", help_heading = "引数", display_order = 0)]
    pub(crate) source: PathBuf,
    /// 作品を書き出すフォルダ。空のフォルダか、まだないフォルダを指定する
    #[arg(value_name = "出力先", help_heading = "引数", display_order = 1)]
    pub(crate) folder: PathBuf,
    /// 出力の形式。text（人が読む形式）か json（機械で読む形式）。省略すると text
    #[arg(
        long,
        value_name = "形式",
        help_heading = "オプション",
        value_enum,
        default_value_t = Format::Text,
        hide_default_value = true,
        hide_possible_values = true
    )]
    pub(crate) format: Format,
}

#[derive(Debug, Args)]
pub(crate) struct CommonArgs {
    /// 対象のフォルダか本文のファイル。省略すると、現在のフォルダを対象にする
    #[arg(
        value_name = "対象",
        help_heading = "引数",
        default_value = ".",
        hide_default_value = true
    )]
    pub(crate) target: PathBuf,
    /// 出力の形式。text（人が読む形式）か json（機械で読む形式）。省略すると text
    #[arg(
        long,
        value_name = "形式",
        help_heading = "オプション",
        value_enum,
        default_value_t = Format::Text,
        hide_default_value = true,
        hide_possible_values = true
    )]
    pub(crate) format: Format,
}

/// 出力の形式。
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum Format {
    Text,
    Json,
}

fn help_flag() -> Arg {
    Arg::new("help")
        .short('h')
        .long("help")
        .help("ヘルプを表示する")
        .help_heading("オプション")
        .display_order(998)
        .action(ArgAction::Help)
}

fn version_flag() -> Arg {
    Arg::new("version")
        .short('V')
        .long("version")
        .help("版を表示する")
        .help_heading("オプション")
        .display_order(999)
        .action(ArgAction::Version)
}

/// 引数の誤りの理由と、使い方の見方を、日本語の文にする。
pub(crate) fn describe_error(error: &clap::Error) -> String {
    let reason = match known_reason(error) {
        Some(reason) => escaped(&reason),
        None => {
            let original = error.to_string();
            let lines: Vec<String> = original.trim_end().lines().map(escaped).collect();
            format!("引数が正しくありません\n{}", lines.join("\n"))
        }
    };
    format!("{reason}\n{HOW_TO_USE}")
}

fn known_reason(error: &clap::Error) -> Option<String> {
    let context = |kind| error.get(kind).map(ToString::to_string);
    if error.kind() == ErrorKind::InvalidUtf8 {
        return Some("Unicode の文字として読めない値は指定できません".to_owned());
    }
    if error.kind() == ErrorKind::InvalidSubcommand {
        let name = context(ContextKind::InvalidSubcommand)?;
        return Some(format!("サブコマンド「{name}」はありません"));
    }
    if error.kind() == ErrorKind::MissingRequiredArgument {
        let Some(ContextValue::Strings(missing)) = error.get(ContextKind::InvalidArg) else {
            return None;
        };
        return Some(format!(
            "{} の指定がありません。元のファイルと、出力先のフォルダを指定してください",
            missing.join(" と ")
        ));
    }

    let arg = context(ContextKind::InvalidArg)?;
    let name = arg.split(' ').next().unwrap_or(&arg);
    match error.kind() {
        ErrorKind::UnknownArgument if arg.starts_with('-') => {
            Some(format!("引数「{arg}」は使えません"))
        }
        ErrorKind::UnknownArgument => Some(format!("引数「{arg}」は余分です")),
        ErrorKind::ArgumentConflict if context(ContextKind::PriorArg)? == arg => {
            Some(format!("{name} は1回だけ指定できます"))
        }
        ErrorKind::TooManyValues => Some(format!("{name} に値は指定できません")),
        ErrorKind::InvalidValue => {
            let value = context(ContextKind::InvalidValue)?;
            match (name, value.as_str()) {
                ("--edition", "") => Some(
                    "--edition の値がありません。出力の設定の名前を指定してください".to_owned(),
                ),
                ("--format", "") => {
                    Some("--format の値がありません。text か json を指定してください".to_owned())
                }
                ("--format", value) => Some(format!(
                    "--format の値「{value}」は使えません。text か json を指定してください"
                )),
                ("[対象]", "") => Some("対象のパスが空です".to_owned()),
                ("<元のファイル>", "") => Some("元のファイルのパスが空です".to_owned()),
                ("<出力先>", "") => Some("出力先のパスが空です".to_owned()),
                _ => None,
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Command {
        Cli::try_parse_from([&["kotomaki"], args].concat())
            .unwrap()
            .command
    }

    #[test]
    fn omitted_arguments_mean_current_folder_and_text() {
        let Command::List(list) = parse(&["list"]) else {
            panic!("list のはず");
        };
        assert_eq!(list.common.target, PathBuf::from("."));
        assert_eq!(list.common.format, Format::Text);
        assert_eq!(list.edition, None);

        let Command::Check(check) = parse(&["check"]) else {
            panic!("check のはず");
        };
        assert_eq!(check.common.target, PathBuf::from("."));
        assert_eq!(check.common.format, Format::Text);

        let Command::Import(import) = parse(&["import", "猫.txt", "猫"]) else {
            panic!("import のはず");
        };
        assert_eq!(import.source, PathBuf::from("猫.txt"));
        assert_eq!(import.folder, PathBuf::from("猫"));
        assert_eq!(import.format, Format::Text);
    }

    #[test]
    fn given_arguments_are_kept() {
        let Command::List(list) =
            parse(&["list", "第一章", "--edition", "文庫", "--format", "json"])
        else {
            panic!("list のはず");
        };
        assert_eq!(list.common.target, PathBuf::from("第一章"));
        assert_eq!(list.common.format, Format::Json);
        assert_eq!(list.edition.as_deref(), Some("文庫"));

        let Command::Check(check) = parse(&["check", "--format", "json", "第一章"]) else {
            panic!("check のはず");
        };
        assert_eq!(check.common.target, PathBuf::from("第一章"));
        assert_eq!(check.common.format, Format::Json);

        let Command::Import(import) = parse(&["import", "--format", "json", "猫.txt", "猫"])
        else {
            panic!("import のはず");
        };
        assert_eq!(import.source, PathBuf::from("猫.txt"));
        assert_eq!(import.folder, PathBuf::from("猫"));
        assert_eq!(import.format, Format::Json);
    }

    #[cfg(unix)]
    #[test]
    fn target_may_be_a_path_that_is_not_unicode() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let broken = OsStr::from_bytes(b"\xff");
        let cli =
            Cli::try_parse_from([OsStr::new("kotomaki"), OsStr::new("check"), broken]).unwrap();
        let Command::Check(check) = cli.command else {
            panic!("check のはず");
        };
        assert_eq!(check.common.target, PathBuf::from(broken));
    }

    #[test]
    fn error_without_its_own_sentence_keeps_the_original_text() {
        let error = clap::Error::raw(ErrorKind::NoEquals, "original\n\n  text\u{1b}\n");
        let text = describe_error(&error);
        assert!(text.starts_with("引数が正しくありません\n"), "{text}");
        assert!(text.contains("original\n\n  text\\u{1b}\n"), "{text}");
        assert!(text.ends_with(HOW_TO_USE), "{text}");
    }
}
