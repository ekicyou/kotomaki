//! 言巻（kotomaki）の共通モデルと本文のパース。
//!
//! 今あるのは、報告の型、プロジェクトの構成（根の判定、設定、本文のファイルの並び、継承の列）、
//! Markdown の本文をブロックの列と段落ごとの論理テキストにする読み込み、本文の検査。
//! Markdown のほかの形式の読み込みは、まだない。

pub mod lint;
pub mod markdown;
pub mod model;
pub mod project;
pub mod report;
