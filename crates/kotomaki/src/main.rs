//! 言巻（kotomaki）の CLI。
//!
//! git で管理できるテキストに、注釈とスタイル（CSS）を合成して組版を出力する。
//! 開発中で、まだ機能はない。

mod check;
mod cli;
mod list;
mod output;
mod target;

use std::io::{self, ErrorKind, Write};
use std::process::ExitCode;

use clap::Parser;

use cli::{Cli, Command};

fn main() -> ExitCode {
    match Cli::try_parse() {
        Ok(cli) => match cli.command {
            Command::List(_) => fail("list はまだ使えません"),
            Command::Check(_) => fail("check はまだ使えません"),
        },
        Err(error) if is_display(&error) => match error.print() {
            Err(cause) if cause.kind() != ErrorKind::BrokenPipe => {
                fail("結果を書き出せませんでした")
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

/// 処理を実行できない理由を標準エラー出力に書き、そのときの終了コードを返す。
fn fail(reason: &str) -> ExitCode {
    let _ = writeln!(io::stderr(), "エラー: {reason}");
    ExitCode::from(2)
}
