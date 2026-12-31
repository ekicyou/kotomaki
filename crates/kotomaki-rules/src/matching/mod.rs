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

use kotomaki_core::model::{BlockRef, Document};

use crate::builtin::{Native, native};
use crate::overlay::{DefinitionList, EntryId};

use pattern::{Collector, Parts, Translated, is_class};
use place::block_selectors;
use plan::{Plan, is_placeholder, plan};

pub use attributes::{Attribute, AttributeValue};
pub use plan::{Cause, Unevaluated};
pub use region::{BlockMatches, BoundaryDrop, LabelledPart, Region, RegionId};

/// 1つの定義の一覧から作った、照合の準備。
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

    /// 1つのブロックを評価する。文書全体を評価したときの、そのブロックの結果と等しい。
    ///
    /// `at` が `document` にない番号なら panic する。
    pub fn match_block(&self, document: &Document, at: BlockRef) -> BlockMatches {
        let mut state = self.begin(document, at);
        self.run(&mut state, &self.order);
        self.finish(state)
    }

    /// 領域に付く情報と指示。書いた行の属性、引き継いだ属性、`Region::info` の順。
    ///
    /// `region` には、この準備で評価した結果の領域を渡す。範囲を持たないラベルの属性は含まない。
    pub fn attributes<'a>(&'a self, region: &'a Region) -> impl Iterator<Item = Attribute<'a>> {
        attributes::attributes(&self.list, region)
    }
}

/// 文書全体の結果。
pub struct DocumentMatches {
    /// ファイルごとの照合の準備。同じ一覧のファイルは、同じ `Arc` を持つ。
    pub matchers: Vec<Arc<Matcher>>,
    /// すべてのブロックの結果。文書の順。
    pub blocks: Vec<BlockMatches>,
}

/// 文書全体を評価する。`lists` は、本文のファイルの順に、そのファイルに効く一覧を並べる。
///
/// `lists` の数が `document.files()` の数と違えば panic する。[`Matcher::new`] が panic する一覧でも panic する。
pub fn match_document(document: &Document, lists: &[Arc<DefinitionList>]) -> DocumentMatches {
    assert_eq!(
        lists.len(),
        document.files().len(),
        "定義の一覧の数は、本文のファイルの数と等しい"
    );
    let mut matchers: Vec<Arc<Matcher>> = Vec::with_capacity(lists.len());
    for list in lists {
        let mut known = matchers.iter();
        let known = known.find(|known| Arc::ptr_eq(known.list(), list)).cloned();
        matchers.push(known.unwrap_or_else(|| Arc::new(Matcher::new(Arc::clone(list)))));
    }
    let blocks = document.blocks();
    let blocks = blocks.map(|at| matchers[at.file.0 as usize].match_block(document, at));
    let blocks = blocks.collect();
    DocumentMatches { matchers, blocks }
}

#[cfg(test)]
mod tests {
    use std::fmt::Debug;

    use kotomaki_core::markdown::{BodyProfile, FileInput, ReadOptions, read_file};
    use kotomaki_core::model::FileId;
    use kotomaki_core::report::ProjectPath;

    use super::testing::{entry_id, load};
    use super::*;
    use crate::model::{Condition, GroupKind};
    use crate::normalize::Folds;
    use crate::overlay::LayerKind;

    const _: () = {
        const fn shared<T: Send + Sync>() {}
        shared::<Matcher>();
        const fn comparable<T: Debug + Clone + PartialEq>() {}
        comparable::<BlockMatches>();
        comparable::<Region>();
        comparable::<RegionId>();
        comparable::<LabelledPart>();
        comparable::<BoundaryDrop>();
        comparable::<Attribute<'_>>();
        comparable::<AttributeValue<'_>>();
        comparable::<Unevaluated>();
        comparable::<Cause>();
    };

    fn document(files: &[(&str, &str)]) -> Document {
        let files = files.iter().map(|&(path, markdown)| {
            let input = FileInput {
                path,
                bytes: markdown.as_bytes(),
            };
            let profile = BodyProfile::Novel;
            read_file(input, &ReadOptions { profile })
        });
        Document::assemble(files.collect())
    }

    #[test]
    fn a_whole_document_gives_the_same_result_as_its_blocks_one_by_one() {
        let document = document(&[
            ("a.md", "# 岡本の章\n\n岡本様とMAIL\n\n---\n\n> 保本様\n"),
            ("b.md", "保本様\n\n> 岡本様\n>\n> - 保本様\n"),
            ("c.md", "岡本様「AI」\n"),
        ]);
        let first =
            "人物 : \"岡本\" :\n人物 : 人物 | \"AI\" :\nx : 人物$n kanji$k start=sentence :\n";
        let (first, _) = load(&[first], "");
        let (second, _) = load(&["人物 : \"保本\" :\nx : 人物 \"様\" :\n"], "");
        let lists = [&first, &second, &first].map(Arc::clone);

        let whole = match_document(&document, &lists);
        assert!(
            document
                .blocks()
                .eq(whole.blocks.iter().map(|found| found.block))
        );
        assert_eq!(whole.matchers.len(), 3);
        for (matcher, list) in whole.matchers.iter().zip(&lists) {
            assert!(Arc::ptr_eq(matcher.list(), list));
        }
        assert!(Arc::ptr_eq(&whole.matchers[0], &whole.matchers[2]));

        let hits: Vec<_> = whole
            .blocks
            .iter()
            .flat_map(|found| {
                let matcher = &whole.matchers[found.block.file.0 as usize];
                let text = document.block(found.block).text.as_ref();
                let text = text.map_or("", |text| text.as_str());
                let x = entry_id(matcher.list(), "x");
                let regions = found
                    .regions()
                    .iter()
                    .filter(move |region| region.entry == x);
                regions.map(move |region| &text[region.range.start..region.range.end])
            })
            .collect();
        assert_eq!(hits, ["岡本様", "保本様", "保本様", "岡本様"]);
        assert!(
            whole
                .blocks
                .iter()
                .any(|found| !found.boundary_drops.is_empty())
        );

        let fresh = lists.map(Matcher::new);
        let blocks: Vec<_> = document.blocks().collect();
        for (&at, found) in blocks.iter().zip(&whole.blocks).rev() {
            assert_eq!(&fresh[at.file.0 as usize].match_block(&document, at), found);
        }
    }

    #[test]
    #[should_panic(expected = "定義の一覧の数")]
    fn a_missing_definition_list_panics() {
        match_document(&document(&[("a.md", "岡本\n")]), &[]);
    }

    #[test]
    fn a_region_leads_to_its_definition_its_attributes_and_the_source() {
        let layers = [
            "場面 : body.block block=scene-break :\n",
            "\n人物 : \"岡本\" group=term : 分類=\"人\" priority=2\n",
        ];
        let (list, _) = load(&layers, "");
        let document = document(&[("a.md", "表紙\n"), ("b.md", "# 章\n\n**岡**本\n\n---\n")]);
        let whole = match_document(&document, &[Arc::clone(&list), Arc::clone(&list)]);
        let find = |name| {
            let id = entry_id(&list, name);
            let mut found = whole.blocks.iter().flat_map(|found| {
                let regions = found.regions().iter();
                regions.map(move |region| (found.block, region))
            });
            found.find(|(_, region)| region.entry == id).unwrap()
        };

        let (at, person) = find("人物");
        let matcher = &whole.matchers[at.file.0 as usize];
        let entry = &matcher.list().entries[person.entry.0 as usize];
        assert_eq!(
            entry.origin.file,
            Some(ProjectPath::new("d/_kotomaki.rules"))
        );
        assert_eq!((entry.origin.line, entry.layer, entry.priority), (2, 2, 2));
        assert_eq!(entry.kind, LayerKind::Folder);
        let conditions = &entry.definition.definition.conditions;
        assert_eq!(conditions[..], [Condition::Group(GroupKind::Term)]);

        let attributes: Vec<_> = matcher.attributes(person).collect();
        let [attribute] = &attributes[..] else {
            panic!("{attributes:?}");
        };
        assert!(matches!(
            attribute.value,
            AttributeValue::Info { value: "人", .. }
        ));
        assert_eq!(
            (attribute.range, attribute.written_in),
            (person.range, person.entry)
        );

        let source = document.file(FileId(1)).source_text();
        let found = document.locate(at, person.range);
        let texts = found.iter().map(|found| {
            assert_eq!((found.file, found.range.start.line), (FileId(1), 3));
            &source[found.range.start.offset..found.range.end.offset]
        });
        assert_eq!(texts.collect::<String>(), "岡本");

        let (at, scene) = find("場面");
        assert!(document.locate(at, scene.range).is_empty());
        let range = document.source_range(at.file, document.block(at).source);
        assert_eq!((at.file, range.start.line), (FileId(1), 5));
    }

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
