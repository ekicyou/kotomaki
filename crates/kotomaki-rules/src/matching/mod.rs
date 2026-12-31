//! 定義の一覧を本文に当てはめ、領域を返す。

mod attributes;
mod conditions;
mod evaluate;
mod literals;
mod pattern;
mod place;
mod plan;
mod positions;
mod regex;
mod region;
mod search;
mod sentences;
#[cfg(test)]
mod testing;

use std::sync::Arc;

use crate::builtin::{Native, native};
use crate::overlay::{DefinitionList, EntryId};

use pattern::{Collector, Parts, Translated, is_class};
use place::block_selectors;
use plan::{Plan, is_placeholder, plan};

pub use attributes::{Attribute, AttributeValue};
pub use plan::{Cause, Unevaluated};
pub use region::{BlockMatches, BoundaryDrop, LabelledPart, Region, RegionId};

/// 1つの定義の一覧から作った、照合の準備。
// 評価の処理をつなぐまで、テストだけが読む欄がある。
#[allow(dead_code)]
pub struct Matcher {
    list: Arc<DefinitionList>,
    unevaluated: Vec<Unevaluated>,
    /// 評価する定義。参照される側が先になる。
    order: Vec<EntryId>,
    /// 定義ごとの評価の方法。番号は一覧と同じで、`order` にない定義では `None`。
    methods: Vec<Option<Method>>,
    parts: Parts,
    /// ブロックの全体を選ぶ定義か。番号は一覧と同じ。
    selects_blocks: Vec<bool>,
    /// 文の区切りに使う定義。無効にされていれば `None`。
    sentence_end: Option<EntryId>,
    bracket: Option<EntryId>,
}

/// 定義の評価の方法。
#[allow(dead_code)]
enum Method {
    /// 組み込みの文字クラス。`Parts::class_units` で評価する。
    Class(Translated),
    /// Rust の処理。
    Native(Native),
    /// 照合の木の探索。
    Search(Translated),
}

impl Matcher {
    /// 定義の一覧から、照合の準備を作る。評価できない定義は `unevaluated` に入れ、ほかの定義の準備を続ける。
    ///
    /// 評価する定義に、結合文字の付いた文字が 65,534 種類を超えて書かれていれば panic する。
    pub fn new(list: Arc<DefinitionList>) -> Self {
        let Plan {
            order,
            unevaluated,
            sentence_end,
            bracket,
        } = plan(&list);
        let mut collector = Collector::default();
        let mut methods: Vec<_> = list.entries.iter().map(|_| None).collect();
        for &at in &order {
            let entry = &list.entries[at.0 as usize];
            methods[at.0 as usize] = Some(if is_placeholder(entry) {
                let name = entry.definition.definition.name.as_str();
                Method::Native(native(name).expect("中身のない組み込みの定義は評価しない"))
            } else {
                let translated = collector.translate(&list, at);
                let translated = translated.expect("評価する定義には、変えられるマッチがある");
                if is_class(entry) {
                    Method::Class(translated)
                } else {
                    Method::Search(translated)
                }
            });
        }
        Self {
            selects_blocks: block_selectors(&list, &order),
            parts: collector.finish(),
            list,
            unevaluated,
            order,
            methods,
            sentence_end,
            bracket,
        }
    }

    /// もとの定義の一覧。`Region::entry` は、この `entries` の番号である。
    pub fn list(&self) -> &Arc<DefinitionList> {
        &self.list
    }

    /// 未評価の定義。一覧の番号の順。
    pub fn unevaluated(&self) -> &[Unevaluated] {
        &self.unevaluated
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{entry_id, load};
    use super::*;
    use crate::normalize::Folds;

    const _: () = {
        const fn shared<T: Send + Sync>() {}
        shared::<Matcher>();
    };

    #[test]
    fn a_mixed_list_is_prepared_and_the_rest_is_returned_in_list_order() {
        let (list, _) = load(
            &[concat!(
                "後 : 章 \"様\" :\n",
                "章 : \"葛\u{E0100}\" fold=case scope=chapter :\n",
                "文 : \"岡本\" fold=kana start=sentence :\n",
                "引 : <\"\" \"岡本\" \"様\"> :\n",
                "大 : /(a{1,1000}){1,1000}/ :\n",
                "数 : digit{1,} | /[葛\u{E0101}]+/ | 文 :\n",
            )],
            "",
        );
        let matcher = Matcher::new(Arc::clone(&list));
        assert!(Arc::ptr_eq(matcher.list(), &list));

        let id = |name| entry_id(&list, name);
        let found = matcher.unevaluated().iter();
        let found: Vec<_> = found.map(|found| (found.entry, found.origin)).collect();
        assert_eq!(
            found,
            [
                (id("後"), id("章")),
                (id("章"), id("章")),
                (id("引"), id("引")),
                (id("大"), id("大")),
            ]
        );
        assert!(matches!(
            matcher.unevaluated()[0].causes[..],
            [Cause::Condition(_)]
        ));
        assert_eq!(matcher.unevaluated()[2].causes, [Cause::Quote]);
        assert!(matches!(
            matcher.unevaluated()[3].causes[..],
            [Cause::RegexTooLarge(_)]
        ));

        let method = |name| &matcher.methods[id(name).0 as usize];
        for name in ["後", "章", "引", "大", "dialogue"] {
            assert!(method(name).is_none(), "{name}");
        }
        for name in ["文", "数", "sentence_end"] {
            assert!(matches!(method(name), Some(Method::Search(_))), "{name}");
        }
        let prepared = matcher.methods.iter().filter(|method| method.is_some());
        assert_eq!(prepared.count(), matcher.order.len());

        // 未評価の定義の `fold` と文字は、準備に入らない。
        let case = |&(folds, _): &(Folds, bool)| folds.case;
        assert!(!matcher.parts.keys.iter().any(case));
        assert_eq!(matcher.parts.marked.iter().count(), 1);
    }

    #[test]
    fn redefined_builtins_are_searched_and_the_originals_keep_their_methods() {
        let (list, _) = load(
            &[concat!(
                "bracket : bracket | \"x\" :\n",
                "digit : digit{4,4} :\n",
                "見出し : body.block block=heading :\n",
                "sentence_end : :\n",
            )],
            "",
        );
        let matcher = Matcher::new(Arc::clone(&list));
        let original = |name| list.effective(name).unwrap().previous.unwrap();
        let method = |id: EntryId| matcher.methods[id.0 as usize].as_ref().unwrap();
        for name in ["bracket", "digit", "見出し"] {
            assert!(matches!(method(entry_id(&list, name)), Method::Search(_)));
        }
        assert!(matches!(method(original("bracket")), Method::Native(_)));
        assert!(matches!(method(original("digit")), Method::Class(_)));
        let block = entry_id(&list, "body.block");
        assert!(matches!(method(block), Method::Native(_)));

        assert_eq!(matcher.bracket, Some(entry_id(&list, "bracket")));
        assert_eq!(matcher.sentence_end, None);
        let selecting = (0..).map(EntryId).zip(&matcher.selects_blocks);
        let selecting = selecting.filter(|(_, selects)| **selects);
        assert_eq!(
            selecting.map(|(id, _)| id).collect::<Vec<_>>(),
            [block, entry_id(&list, "見出し")]
        );
    }
}
