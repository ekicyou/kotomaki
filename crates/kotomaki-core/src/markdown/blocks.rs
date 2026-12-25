//! ブロックの読み取り：パーサーのイベントから、入れ子のあるブロックの下書きを作る。

use pulldown_cmark::Event;

use super::{Draft, DraftId};
use crate::model::SourceSpan;

/// 文字を持つ1つのブロックの、インラインのイベントの列。範囲はファイルの頭から数える。
#[derive(Clone, Debug, PartialEq)]
pub(super) struct InlineEvents<'a> {
    /// 文字を持つブロックの下書きの番号。
    pub block: DraftId,
    /// 書かれた順のイベントと、そのソースの範囲。
    pub events: Vec<(Event<'a>, SourceSpan)>,
}

/// ソースの start から後ろを読み、ブロックと参照リンクの定義を下書きに足す。文字を持つブロックごとのイベントの列を返す。
pub(super) fn read<'a>(
    _source: &'a str,
    _start: usize,
    _draft: &mut Draft,
) -> Vec<InlineEvents<'a>> {
    Vec::new()
}
