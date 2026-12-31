//! コーパスの作品を取り込み直し、保存した結果と、引用が本文の1か所だけに当たることを確かめるテスト。

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::Command;

use kotomaki_core::markdown::{BodyProfile, FileInput, ReadOptions, read_file};
use kotomaki_core::model::BlockKind;
use kotomaki_core::report::ProjectPath;
use kotomaki_rules::model::Atom;
use kotomaki_rules::syntax::{LineKind, parse_file};

const FILES: [&str; 3] = ["010_本文.md", "_kotomaki.rules", "kotomaki.toml"];

#[test]
fn wagahaiwa_nekodearu() {
    reimport("wagahaiwa_nekodearu", false);
}

#[test]
fn kokoro() {
    reimport("kokoro", false);
}

#[test]
fn gingatetsudono_yoru() {
    reimport("gingatetsudono_yoru", true);
}

#[test]
fn rashomon() {
    reimport("rashomon", true);
}

#[test]
fn sangetsuki() {
    reimport("sangetsuki", true);
}

#[test]
fn chumonno_oi_ryoriten() {
    reimport("chumonno_oi_ryoriten", true);
}

#[test]
fn dogura_magura() {
    reimport("dogura_magura", false);
}

/// 元のファイルを一時フォルダに取り込み、書き出したものを確かめる。`saved` は、取り込んだ作品を保存しているか。
#[track_caller]
fn reimport(name: &str, saved: bool) {
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
    let source = corpus.join("source").join(format!("{name}.txt"));
    let bytes = fs::read(&source).unwrap_or_else(|error| panic!("{}: {error}", source.display()));
    assert_only_crlf(name, &bytes);

    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join(name);
    let output = Command::new(env!("CARGO_BIN_EXE_kotomaki"))
        .arg("import")
        .args([&source, &folder])
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "{name} を取り込めません: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(file_names(&folder), FILES, "{name} の書き出したファイル");

    if saved {
        assert_saved(name, &corpus.join("imported").join(name), &folder);
    }
    assert_quotes_hit_once(name, &folder);
}

#[track_caller]
fn assert_only_crlf(name: &str, bytes: &[u8]) {
    let count = |byte| bytes.iter().filter(|&&b| b == byte).count();
    let pairs = bytes.windows(2).filter(|pair| pair == b"\r\n").count();
    assert!(
        pairs > 0 && count(b'\r') == pairs && count(b'\n') == pairs,
        "corpus/source/{name}.txt の改行が CRLF ではありません。git の改行の変換を受けていないかを、.gitattributes で確かめてください"
    );
}

fn file_names(folder: &Path) -> Vec<String> {
    let entries =
        fs::read_dir(folder).unwrap_or_else(|error| panic!("{}: {error}", folder.display()));
    let mut names: Vec<_> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[track_caller]
fn assert_saved(name: &str, saved: &Path, folder: &Path) {
    const REMAKE: &str = "変換を変えたときは、corpus/README.md の「取り込んだ作品を作り直す」の手順で作り直してください";
    assert!(
        saved.is_dir(),
        "corpus/imported/{name} がありません。{REMAKE}"
    );
    assert_eq!(
        file_names(saved),
        FILES,
        "corpus/imported/{name} のファイル。{REMAKE}"
    );
    for file in FILES {
        let [old, new] = [saved, folder].map(|folder| fs::read(folder.join(file)).unwrap());
        if old == new {
            continue;
        }
        let [old, new] = [&old, &new].map(|bytes| String::from_utf8_lossy(bytes));
        let [mut old, mut new] = [&old, &new].map(|text| text.split('\n'));
        let mut number = 1;
        let (old, new) = loop {
            let lines = (old.next(), new.next());
            if lines.0 != lines.1 || lines.0.is_none() {
                break lines;
            }
            number += 1;
        };
        panic!(
            "corpus/imported/{name}/{file} の {number} 行目が、取り込み直した結果と違います。{REMAKE}\n保存したもの: {old:?}\n取り込み直し: {new:?}"
        );
    }
}

/// どの引用も、前後の文字列とつないだものが、段落と見出しを改行1つでつないだ本文に1回だけ現れることを確かめる。
#[track_caller]
fn assert_quotes_hit_once(name: &str, folder: &Path) {
    let [body, rules] = [FILES[0], FILES[1]].map(|file| fs::read(folder.join(file)).unwrap());
    let input = FileInput {
        path: FILES[0],
        bytes: &body,
    };
    let options = ReadOptions {
        profile: BodyProfile::Novel,
    };
    let file = read_file(input, &options);
    let paragraphs: Vec<_> = file
        .blocks()
        .iter()
        .filter(|block| matches!(block.kind, BlockKind::Paragraph | BlockKind::Heading { .. }))
        .map(|block| block.text.as_ref().unwrap().as_str())
        .collect();
    let text = paragraphs.join("\n");
    let index = Index::new(&text);

    let read = parse_file(&ProjectPath::new(FILES[1]), &rules);
    assert_eq!(read.reports, [], "{name} の注釈");
    let mut quotes = 0;
    let mut wrong = Vec::new();
    for line in &read.lines {
        let LineKind::Definition(definition) = &line.kind else {
            panic!(
                "{name} の {} の {} 行目が、定義ではありません",
                FILES[1], line.number
            );
        };
        let definition = &definition.definition;
        let pattern = definition.pattern.as_ref().unwrap();
        for item in pattern.branches.iter().flat_map(|branch| &branch.items) {
            if let Atom::Quote {
                prefix,
                exact,
                suffix,
            } = &item.atom
            {
                quotes += 1;
                let quoted = format!("{prefix}{exact}{suffix}");
                let count = index.count(&quoted);
                if count != 1 {
                    wrong.push(format!(
                        "{}: {quoted:?} が {count} か所",
                        definition.name.as_str()
                    ));
                }
            }
        }
    }
    assert!(quotes > 0, "{name} に引用がありません");
    assert!(
        wrong.is_empty(),
        "{name} の {quotes} 件の引用のうち {} 件が、本文の1か所に決まりません。\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// 本文の、続く2文字ごとの位置の表。1文字だけの検索のために、1文字ごとの数も持つ。
struct Index<'a> {
    text: &'a str,
    pairs: HashMap<&'a str, Vec<usize>>,
    singles: HashMap<char, usize>,
}

impl<'a> Index<'a> {
    fn new(text: &'a str) -> Self {
        let mut pairs: HashMap<_, Vec<_>> = HashMap::new();
        let mut singles = HashMap::new();
        for (at, c) in text.char_indices() {
            *singles.entry(c).or_default() += 1;
            if let Some(pair) = first_pair(&text[at..]) {
                pairs.entry(pair).or_default().push(at);
            }
        }
        Self {
            text,
            pairs,
            singles,
        }
    }

    /// 重なって現れるものも別に数える。
    fn count(&self, quoted: &str) -> usize {
        match first_pair(quoted) {
            Some(pair) => self.pairs.get(pair).map_or(0, |places| {
                let hit = |&&at: &&usize| self.text[at..].starts_with(quoted);
                places.iter().filter(hit).count()
            }),
            None => quoted
                .chars()
                .next()
                .map_or(0, |c| self.singles.get(&c).copied().unwrap_or(0)),
        }
    }
}

/// 先頭の2文字。2文字なければ `None`。
fn first_pair(text: &str) -> Option<&str> {
    let (at, c) = text.char_indices().nth(1)?;
    Some(&text[..at + c.len_utf8()])
}

#[test]
fn overlapping_places_are_counted_separately() {
    let index = Index::new("ああああ\nいあ");
    for (quoted, count) in [
        ("ああ", 3),
        ("あああ", 2),
        ("ああああ", 1),
        ("あ\nい", 1),
        ("あ", 5),
        ("い", 1),
        ("いう", 0),
        ("う", 0),
        ("", 0),
    ] {
        assert_eq!(index.count(quoted), count, "{quoted:?}");
    }
}
