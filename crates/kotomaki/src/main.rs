//! 言巻（kotomaki）の CLI。
//!
//! git で管理できるテキストに、注釈とスタイル（CSS）を合成して組版を出力する。
//! 今あるのは、本文の並びと効く注釈・CSS の一覧（`list`）、原稿の検査（`check`）、
//! 青空文庫のテキストの取り込み（`import`）。
//! 組版の出力は、まだない。

mod check;
mod cli;
mod import;
mod list;
mod output;
mod rules;
mod target;

use std::io::{self, ErrorKind, Write};
use std::process::ExitCode;

use clap::Parser;

use cli::{Cli, Command};
use output::{Outcome, escaped};

fn main() -> ExitCode {
    match Cli::try_parse() {
        Ok(cli) => match cli.command {
            Command::List(args) => finish(list::run(&args)),
            Command::Check(args) => finish(check::run(&args)),
            Command::Import(args) => finish(import::run(&args)),
        },
        Err(error) if is_display(&error) => match error.print() {
            Err(cause) if cause.kind() != ErrorKind::BrokenPipe => {
                fail(&format!("結果を書き出せませんでした（{cause}）"))
            }
            _ if error.use_stderr() => ExitCode::from(2),
            _ => ExitCode::SUCCESS,
        },
        Err(error) => fail(&cli::describe_error(&error)),
    }
}

fn is_display(error: &clap::Error) -> bool {
    use clap::error::ErrorKind::{
        DisplayHelp, DisplayHelpOnMissingArgumentOrSubcommand, DisplayVersion,
    };
    matches!(
        error.kind(),
        DisplayHelp | DisplayHelpOnMissingArgumentOrSubcommand | DisplayVersion
    )
}

/// 結果を書き出し、終了コードを決める。
fn finish(result: Result<Outcome, String>) -> ExitCode {
    let written = result.and_then(|outcome| outcome.write(&mut io::stdout(), &mut io::stderr()));
    match written {
        Ok(code) => ExitCode::from(code),
        Err(reason) => fail(&escaped(&reason)),
    }
}

/// 処理を実行できない理由を標準エラー出力に書き、そのときの終了コードを返す。
fn fail(reason: &str) -> ExitCode {
    let _ = writeln!(io::stderr(), "エラー: {reason}");
    ExitCode::from(2)
}
