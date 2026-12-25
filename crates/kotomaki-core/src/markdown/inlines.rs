//! インラインの読み取り：イベントを断片の列にし、断片の列から論理テキストと位置の表を作る。

use super::blocks::InlineEvents;
use super::{Draft, DraftText};
use crate::model::{LogicalText, SyntaxNote};

/// イベントの列を断片の列にして、下書きのブロックに入れる。path は画像のパスの解決に使う。
pub(super) fn read(_path: &str, _source: &str, _events: Vec<InlineEvents<'_>>, _draft: &mut Draft) {
}

/// 断片の列から論理テキストを確定する。強調などの所見は notes に足す。
pub(super) fn build(_source: &str, text: DraftText, _notes: &mut Vec<SyntaxNote>) -> LogicalText {
    LogicalText::new(String::new(), Vec::new(), Vec::new(), text.origin)
}
