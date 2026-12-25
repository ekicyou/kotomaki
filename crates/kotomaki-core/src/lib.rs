//! 言巻（kotomaki）の共通モデルと本文のパース。
//!
//! 今あるのは、報告の型と、プロジェクトの構成（根の判定、設定、本文のファイルの並び、継承の列）。
//! 本文の形式の違いを吸収し、ブロックの列と段落ごとの論理テキストにする処理は、まだない。

pub mod lint;
pub mod markdown;
pub mod model;
pub mod project;
pub mod report;
