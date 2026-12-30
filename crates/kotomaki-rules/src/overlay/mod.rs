//! 層を重ねて、定義の一覧を作る。

use std::ops::Range;
use std::sync::Arc;

use kotomaki_core::report::{LineIndex, ProjectPath, Report, TextRange, sort_reports};

use crate::model::{Name, NameRole};
use crate::syntax::{DefinitionLine, LineKind, ParsedLine, RuleFile};

mod order;
mod resolve;

/// 重ねた結果の定義の一覧。
#[derive(Clone, PartialEq, Debug)]
pub struct DefinitionList {
    /// 重ねた層。番号は並びの位置で、0 はいつも組み込みの定義の層。
    pub layers: Vec<LayerInfo>,
    /// 重ねた順の、すべての定義。定義し直される前の定義と、無効にする定義も含む。
    pub entries: Vec<Entry>,
    /// 有効な定義。参照される側が先になる。先に並べるものがなくなった定義のうち、重ねた順で最も前のものから並べる。
    /// 循環する定義は、循環の中の最初の定義の位置に、重ねた順でまとめる。
    pub order: Vec<EntryId>,
    /// 重ねて初めて分かる誤りの報告。`sort_reports` の順。組み込みの定義の誤りは、指すファイルがないので入らない。
    pub reports: Vec<Report>,
}

impl DefinitionList {
    /// 名前の有効な定義。一覧を後ろから順に探す。無効にした名前と、定義のない名前は `None`。
    pub fn effective(&self, name: &str) -> Option<&Entry> {
        self.entries
            .iter()
            .rfind(|entry| entry.definition.definition.name.as_str() == name)
            .filter(|entry| entry.state == EntryState::Effective)
    }
}

/// 層：継承の列の1つの要素と、そこから取り込んだファイル。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LayerInfo {
    /// 層の種類。
    pub kind: LayerKind,
    /// 層のファイル。入口のファイルが先頭で、取り込んだファイルが、取り込みの行の順に、深さを優先して続く。
    /// 組み込みの定義の層と、`RuleSet::load` で入口にしなかったファイルの層では空。
    pub files: Vec<LayerFile>,
}

/// 層の種類。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum LayerKind {
    /// 組み込みの定義。
    Builtin,
    /// フォルダの継承。
    Folder,
    /// 出力の設定。
    Edition,
}

/// 層の中の1つのファイル。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LayerFile {
    /// ファイルのパス。
    pub path: ProjectPath,
    /// 取り込みの行の並び。入口のファイルに書かれた行が先頭になる。空なら入口のファイル。
    pub includes: Vec<IncludeSite>,
}

/// 取り込みの行の場所。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct IncludeSite {
    /// 取り込みの行が書かれたファイル。
    pub file: ProjectPath,
    /// 1 から数える行の番号。
    pub line: usize,
    /// 行の範囲。
    pub range: TextRange,
}

/// 一覧の中の定義の番号。`DefinitionList::entries` の位置。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct EntryId(pub u32);

/// 一覧の中の1つの定義。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Entry {
    /// 読んだ定義の行。
    pub definition: Arc<DefinitionLine>,
    /// 書かれた場所。
    pub origin: Origin,
    /// 層の番号。
    pub layer: u32,
    /// 層の種類。
    pub kind: LayerKind,
    /// この定義に書かれた優先度。書かれていなければ 0。
    pub priority: i32,
    /// 同じ名前の1つ前の定義。無効にする定義のこともある。
    pub previous: Option<EntryId>,
    /// 定義の状態。
    pub state: EntryState,
    /// 評価できるか。誤りのある定義と、それを参照する定義では偽になる。
    pub evaluable: bool,
    /// 使っている定義名の指す先。`Definition::references` と同じ順。
    pub references: Vec<Resolved>,
}

/// 定義の書かれた場所。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Origin {
    /// ファイル。組み込みの定義では `None`。
    pub file: Option<ProjectPath>,
    /// 1 から数える行の番号。
    pub line: usize,
    /// 欄の範囲。
    pub fields: FieldTextRanges,
    /// 取り込みの行の並び。入口のファイルに書かれた行が先頭になる。
    pub includes: Vec<IncludeSite>,
}

/// 3つの欄の、ファイルの中の範囲。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FieldTextRanges {
    /// 定義名。
    pub name: TextRange,
    /// マッチ。
    pub pattern: TextRange,
    /// 注釈内容。
    pub content: TextRange,
}

/// 定義の状態。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EntryState {
    /// 有効：その名前の最後の定義である。
    Effective,
    /// 後ろの同じ名前の定義に、定義し直されている。
    Redefined,
    /// マッチと注釈内容の両方が空で、その名前を無効にする。
    Disabling,
}

/// 使っている定義名と、その指す先。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Resolved {
    /// 使っている定義名。
    pub name: Name,
    /// 役割。
    pub role: NameRole,
    /// 指す先。
    pub target: Target,
}

/// 定義名の指す先。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    /// 一覧の中の定義。
    Entry(EntryId),
    /// 無効にした名前。何にも一致しない。
    Nothing,
    /// 中身が渡されていない組み込みの名前。
    BuiltinWithoutBody,
    /// 定義がない。
    Undefined,
}

/// 組み込みの定義の下に `layers` を重ねる。`layers` は上の層から順に並べ、組み込みの層を含めない。
///
/// `file` は、`LayerInfo::files` のパスから、読んだファイルを引く。`None` を返したファイルは、定義のないファイルとして扱う。
pub(crate) fn overlay<'a>(
    builtin: Option<&'a RuleFile>,
    layers: Vec<LayerInfo>,
    file: impl Fn(&ProjectPath) -> Option<&'a RuleFile>,
) -> DefinitionList {
    let mut all = vec![LayerInfo {
        kind: LayerKind::Builtin,
        files: Vec::new(),
    }];
    all.extend(layers);
    let mut stack = Stack::default();
    if let Some(builtin) = builtin {
        let builtin = stack.open(None, Some(builtin));
        stack.push_layer(0, &all[0], builtin, &file);
    }
    for (number, layer) in all.iter().enumerate().skip(1) {
        if let Some(entry) = layer.files.first() {
            let entry = stack.open(Some(entry), file(&entry.path));
            stack.push_layer(number, layer, entry, &file);
        }
    }

    let Stack {
        mut entries,
        indexes,
        index_of,
    } = stack;
    let mut reports = resolve::resolve(&mut entries, builtin.is_some(), |at, bytes| {
        indexes[index_of[at]].range(bytes)
    });
    let (order, cycles) = order::order(&mut entries);
    reports.extend(cycles);
    sort_reports(&mut reports);
    DefinitionList {
        layers: all,
        entries,
        order,
        reports,
    }
}

/// 重ねた順に積んでいる定義と、範囲を求める表。
#[derive(Default)]
struct Stack<'a> {
    entries: Vec<Entry>,
    indexes: Vec<LineIndex<'a>>,
    /// 定義ごとの、`indexes` の番号。
    index_of: Vec<usize>,
}

/// 読み進めている途中のファイル。
struct Open<'a, 'f> {
    /// 組み込みの定義では `None`。
    file: Option<&'f LayerFile>,
    lines: std::slice::Iter<'a, ParsedLine>,
    index: usize,
}

impl<'a> Stack<'a> {
    fn open<'f>(
        &mut self,
        file: Option<&'f LayerFile>,
        read: Option<&'a RuleFile>,
    ) -> Open<'a, 'f> {
        self.indexes
            .push(LineIndex::new(read.map_or("", |read| &read.text)));
        Open {
            file,
            lines: read.map_or(&[][..], |read| &read.lines).iter(),
            index: self.indexes.len() - 1,
        }
    }

    /// 1つの層の定義を積む。取り込んだファイルの定義は、取り込みの行の位置に入れる。
    fn push_layer<'f>(
        &mut self,
        number: usize,
        layer: &'f LayerInfo,
        entry: Open<'a, 'f>,
        file: impl Fn(&ProjectPath) -> Option<&'a RuleFile>,
    ) {
        let mut included = layer.files.iter().skip(1).peekable();
        let mut open = vec![entry];
        while let Some(current) = open.last_mut() {
            let Some(line) = current.lines.next() else {
                open.pop();
                continue;
            };
            match &line.kind {
                LineKind::Definition(definition) => {
                    let (from, index) = (current.file, current.index);
                    self.push(number, layer.kind, from, index, line, definition);
                }
                LineKind::Include(_) => {
                    let here = |next: &&LayerFile| {
                        next.includes.last().is_some_and(|site| {
                            site.line == line.number
                                && current.file.is_some_and(|file| file.path == site.file)
                        })
                    };
                    if let Some(next) = included.next_if(here) {
                        open.push(self.open(Some(next), file(&next.path)));
                    }
                }
                LineKind::Blank | LineKind::Comment | LineKind::NoInherit | LineKind::Invalid => {}
            }
        }
        debug_assert!(included.peek().is_none(), "取り込みの行の順に並んでいない");
    }

    fn push(
        &mut self,
        layer: usize,
        kind: LayerKind,
        file: Option<&LayerFile>,
        index: usize,
        line: &ParsedLine,
        definition: &Arc<DefinitionLine>,
    ) {
        let start = line.range.start.offset;
        let range = |field: &Range<usize>| {
            self.indexes[index].range(start + field.start..start + field.end)
        };
        let fields = FieldTextRanges {
            name: range(&definition.fields.name),
            pattern: range(&definition.fields.pattern),
            content: range(&definition.fields.content),
        };
        self.index_of.push(index);
        self.entries.push(Entry {
            definition: Arc::clone(definition),
            origin: Origin {
                file: file.map(|file| file.path.clone()),
                line: line.number,
                fields,
                includes: file.map_or_else(Vec::new, |file| file.includes.clone()),
            },
            layer: layer as u32,
            kind,
            priority: definition.definition.content.priority(),
            previous: None,
            state: EntryState::Effective,
            evaluable: true,
            references: Vec::new(),
        });
    }
}

#[cfg(test)]
mod testing {
    use std::collections::BTreeMap;

    use super::*;
    use crate::syntax::parse_file;

    /// 読んだファイルの集まり。
    pub(super) struct Files(BTreeMap<&'static str, RuleFile>);

    impl Files {
        pub(super) fn new<const N: usize>(files: [(&'static str, &str); N]) -> Self {
            Self(BTreeMap::from(files.map(|(path, text)| {
                let read = parse_file(&ProjectPath::new(path), text.as_bytes());
                assert_eq!(read.reports, [], "{path}");
                (path, read)
            })))
        }

        /// `files` は、ファイルのパスと、取り込みの行の並び（ファイルと行の番号）。
        pub(super) fn layer(
            &self,
            kind: LayerKind,
            files: &[(&str, &[(&str, usize)])],
        ) -> LayerInfo {
            let site = |&(file, line): &(&str, usize)| IncludeSite {
                file: ProjectPath::new(file),
                line,
                range: self.0[file].lines[line - 1].range,
            };
            let file = |&(path, includes): &(&str, &[(&str, usize)])| LayerFile {
                path: ProjectPath::new(path),
                includes: includes.iter().map(site).collect(),
            };
            LayerInfo {
                kind,
                files: files.iter().map(file).collect(),
            }
        }

        pub(super) fn overlay(&self, layers: Vec<LayerInfo>) -> DefinitionList {
            overlay(None, layers, |path| self.0.get(path.as_str()))
        }
    }

    /// 1つのファイルだけの一覧。
    pub(super) fn single(text: &str) -> DefinitionList {
        let files = Files::new([("a.rules", text)]);
        files.overlay(vec![files.layer(LayerKind::Folder, &[("a.rules", &[])])])
    }

    /// 組み込みの定義の下に、1つのファイルを重ねた一覧。
    pub(super) fn over_builtin(builtin: &str, text: &str) -> DefinitionList {
        let files = Files::new([("組み込み", builtin), ("a.rules", text)]);
        let layer = files.layer(LayerKind::Folder, &[("a.rules", &[])]);
        overlay(Some(&files.0["組み込み"]), vec![layer], |path| {
            files.0.get(path.as_str())
        })
    }

    /// 報告ごとの種別と、範囲が指す文字列と、範囲の始まり。
    pub(super) fn reports<'a>(
        list: &DefinitionList,
        path: &str,
        text: &'a str,
    ) -> Vec<(&'static str, &'a str, usize)> {
        let index = LineIndex::new(text);
        let reports = list.reports.iter().map(|report| {
            assert_eq!(report.path.as_str(), path);
            let range = report.range.unwrap();
            let bytes = range.start.offset..range.end.offset;
            assert_eq!(range, index.range(bytes.clone()));
            (report.code.as_str(), &text[bytes], range.start.offset)
        });
        reports.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{Files, over_builtin, single};
    use super::*;
    use crate::model::Atom;

    /// 定義の書かれたファイル・行と、マッチの最初の文字列。
    fn written(list: &DefinitionList) -> Vec<(&str, usize, &str)> {
        let entries = list.entries.iter().map(|entry| {
            let pattern = entry.definition.definition.pattern.as_ref().unwrap();
            let Atom::Text(text) = &pattern.branches[0].items[0].atom else {
                panic!("{pattern:?}");
            };
            let file = entry.origin.file.as_ref().unwrap().as_str();
            (file, entry.origin.line, text.as_str())
        });
        entries.collect()
    }

    #[test]
    fn included_definitions_land_at_the_include_line() {
        let files = Files::new([
            (
                "a.rules",
                "x : \"1\" :\n@include \"b.rules\"\nx : \"3\" :\n",
            ),
            ("b.rules", "x : \"2\" :\n"),
        ]);
        let layer = files.layer(
            LayerKind::Folder,
            &[("a.rules", &[]), ("b.rules", &[("a.rules", 2)])],
        );
        let list = files.overlay(vec![layer]);
        assert_eq!(
            written(&list),
            [
                ("a.rules", 1, "1"),
                ("b.rules", 1, "2"),
                ("a.rules", 3, "3")
            ]
        );
        let previous: Vec<_> = list.entries.iter().map(|entry| entry.previous).collect();
        assert_eq!(previous, [None, Some(EntryId(0)), Some(EntryId(1))]);
        assert_eq!(list.effective("x"), Some(&list.entries[2]));
        assert!(list.entries.iter().all(|entry| entry.layer == 1));
        assert_eq!(list.reports, []);
    }

    #[test]
    fn nested_includes_keep_their_positions_and_the_lines_that_led_to_them() {
        let files = Files::new([
            (
                "a.rules",
                "@include \"b.rules\"\n@include \"b.rules\"\n@include \"d.rules\"\na : \"a\" :",
            ),
            (
                "b.rules",
                "\u{feff}b : \"b1\" :\r\n@include \"c.rules\"\r\nb : \"b2\" :",
            ),
            ("c.rules", "@include \"a.rules\"\nc : \"c\" :"),
            ("d.rules", "d : \"d\" :"),
        ]);
        let layer = files.layer(
            LayerKind::Edition,
            &[
                ("a.rules", &[]),
                ("b.rules", &[("a.rules", 1)]),
                ("c.rules", &[("a.rules", 1), ("b.rules", 2)]),
                ("d.rules", &[("a.rules", 3)]),
            ],
        );
        let list = files.overlay(vec![layer.clone()]);
        assert_eq!(
            written(&list),
            [
                ("b.rules", 1, "b1"),
                ("c.rules", 2, "c"),
                ("b.rules", 3, "b2"),
                ("d.rules", 1, "d"),
                ("a.rules", 4, "a"),
            ]
        );
        let includes: Vec<_> = list.entries.iter().map(|e| &e.origin.includes).collect();
        let expected = [1, 2, 1, 3, 0].map(|at: usize| &layer.files[at].includes);
        assert_eq!(includes, expected);
        assert_eq!(list.layers[1], layer);
    }

    #[test]
    fn a_file_that_could_not_be_read_has_no_definitions() {
        let files = Files::new([("a.rules", "@include \"b.rules\"\na : \"a\" :")]);
        let layer = files.layer(
            LayerKind::Folder,
            &[("a.rules", &[]), ("b.rules", &[("a.rules", 1)])],
        );
        let missing = LayerInfo {
            kind: LayerKind::Edition,
            files: vec![LayerFile {
                path: ProjectPath::new("ない.rules"),
                includes: vec![],
            }],
        };
        let list = files.overlay(vec![layer, missing]);
        assert_eq!(written(&list), [("a.rules", 2, "a")]);
        assert_eq!(list.layers.len(), 3);
    }

    #[test]
    fn layers_are_numbered_from_the_builtin_layer_even_for_the_same_file() {
        let files = Files::new([
            ("_kotomaki.rules", "x : \"根\" : priority=-2"),
            ("本文/_kotomaki.rules", "x : x | \"本文\" : priority=3"),
        ]);
        let list = files.overlay(vec![
            files.layer(LayerKind::Folder, &[("_kotomaki.rules", &[])]),
            files.layer(LayerKind::Folder, &[("本文/_kotomaki.rules", &[])]),
            files.layer(LayerKind::Edition, &[("_kotomaki.rules", &[])]),
        ]);
        let kinds: Vec<_> = list.layers.iter().map(|layer| layer.kind).collect();
        use LayerKind::{Builtin, Edition, Folder};
        assert_eq!(kinds, [Builtin, Folder, Folder, Edition]);
        assert_eq!(list.layers[0].files, []);
        let entries: Vec<_> = list
            .entries
            .iter()
            .map(|entry| (entry.layer, entry.kind, entry.priority, entry.state))
            .collect();
        assert_eq!(
            entries,
            [
                (1, Folder, -2, EntryState::Redefined),
                (2, Folder, 3, EntryState::Redefined),
                (3, Edition, -2, EntryState::Effective),
            ]
        );
        assert!(Arc::ptr_eq(
            &list.entries[0].definition,
            &list.entries[2].definition
        ));
    }

    #[test]
    fn builtin_definitions_come_first_without_a_file() {
        let list = over_builtin("kanji : /[一-龠]/ :", "kanji : kanji | \"々\" :");
        let builtin = &list.entries[0];
        assert_eq!((builtin.layer, builtin.kind), (0, LayerKind::Builtin));
        assert_eq!((&builtin.origin.file, builtin.origin.line), (&None, 1));
        assert_eq!(builtin.state, EntryState::Redefined);
        assert_eq!(list.entries[1].layer, 1);
        assert_eq!(list.entries[1].previous, Some(EntryId(0)));
        assert_eq!(list.reports, []);
    }

    #[test]
    fn fields_are_ranges_in_the_file() {
        let text =
            "\u{feff}# 見出し\r\n  人物 :  \"岡本\" fold=kana : 分類=\"人\"\r\n部品 : \"a\" :";
        let list = single(text);
        let index = LineIndex::new(text);
        let fields = |entry: &Entry| {
            let FieldTextRanges {
                name,
                pattern,
                content,
            } = entry.origin.fields;
            [name, pattern, content].map(|range| {
                let bytes = range.start.offset..range.end.offset;
                assert_eq!(range, index.range(bytes.clone()));
                &text[bytes]
            })
        };
        assert_eq!(
            fields(&list.entries[0]),
            ["人物", "\"岡本\" fold=kana", "分類=\"人\""]
        );
        assert_eq!(fields(&list.entries[1]), ["部品", "\"a\"", ""]);
        let name = list.entries[0].origin.fields.name.start;
        assert_eq!((name.line, name.column), (2, 3));
        assert_eq!(list.entries[0].origin.line, 2);
    }

    #[test]
    fn a_long_chain_of_includes_does_not_recurse() {
        const FILES: usize = 300;
        let path = |at: usize| ProjectPath::new(&format!("{at}.rules"));
        let read: Vec<RuleFile> = (0..FILES)
            .map(|at| {
                let text = format!("@include \"{}.rules\"\nx : \"{at}\" :", at + 1);
                crate::syntax::parse_file(&path(at), text.as_bytes())
            })
            .collect();
        let site = |at: usize| IncludeSite {
            file: path(at),
            line: 1,
            range: read[at].lines[0].range,
        };
        let file = |at: usize| LayerFile {
            path: path(at),
            includes: (0..at).map(site).collect(),
        };
        let layer = LayerInfo {
            kind: LayerKind::Folder,
            files: (0..FILES).map(file).collect(),
        };
        let list = overlay(None, vec![layer], |path| {
            let at: usize = path.as_str().strip_suffix(".rules")?.parse().ok()?;
            read.get(at)
        });
        let lengths: Vec<_> = list
            .entries
            .iter()
            .map(|e| e.origin.includes.len())
            .collect();
        assert_eq!(lengths, (0..FILES).rev().collect::<Vec<_>>());
    }
}
