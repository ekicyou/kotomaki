//! 照合の結果を、コミットした期待する結果と比べる。

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use kotomaki_core::markdown::BodyProfile;
use kotomaki_core::model::{BlockRef, Document, TextSpan};
use kotomaki_core::report::TextRange;
use kotomaki_rules::matching::{
    AttributeValue, BlockMatches, Matcher, Region, RegionId, match_document,
};
use kotomaki_rules::overlay::{DefinitionList, EntryId};

use crate::load;

const UPDATE_VARIABLE: &str = "KOTOMAKI_UPDATE_GOLDEN";

const SAMPLES: [(&str, BodyProfile); 2] = [
    ("technical", BodyProfile::Technical),
    ("novel", BodyProfile::Novel),
];

fn golden_file(name: &str, extension: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/matching/golden")
        .join(format!("{name}.{extension}"))
}

fn sample(name: &str, profile: BodyProfile) -> (Arc<DefinitionList>, Document) {
    let read = |extension| fs::read_to_string(golden_file(name, extension)).unwrap();
    load(&read("rules"), &read("md"), profile)
}

/// 未評価の定義と、ブロックごとの領域と落ちた一致。
///
/// 定義は `名前@行`、範囲は `行:列-行:列 «文字列»`、領域は `[番号]` で書く。
fn snapshot(document: &Document, matcher: &Matcher, blocks: &[BlockMatches]) -> String {
    let mut out = String::from("unevaluated\n");
    for definition in matcher.unevaluated() {
        let entry = definition_name(matcher, definition.entry);
        let origin = definition_name(matcher, definition.origin);
        writeln!(out, "  {entry} <- {origin} {:?}", definition.causes).unwrap();
    }
    for matches in blocks {
        dump_block(&mut out, document, matcher, matches);
    }
    out
}

fn definition_name(matcher: &Matcher, id: EntryId) -> String {
    let entry = &matcher.list().entries[id.0 as usize];
    let name = entry.definition.definition.name.as_str();
    match entry.origin.file {
        Some(_) => format!("{name}@{}", entry.origin.line),
        None => format!("{name}@builtin"),
    }
}

fn dump_block(out: &mut String, document: &Document, matcher: &Matcher, matches: &BlockMatches) {
    let at = matches.block;
    let block = document.block(at);
    let source = document.source_range(at.file, block.source);
    let (number, kind) = (at.block.0, block.kind.name());
    writeln!(out, "\n#{number} {kind} {}", position(source)).unwrap();
    if let Some(text) = &block.text {
        writeln!(out, "  text {}", quoted(text.as_str())).unwrap();
    }

    let listed = matches.regions().iter().enumerate();
    for (id, region) in listed {
        dump_region(out, document, matcher, at, RegionId(id as u32), region);
    }
    let parts = parts(matches);
    if !parts.is_empty() {
        writeln!(out, "  parts").unwrap();
    }
    for id in parts {
        dump_region(out, document, matcher, at, id, matches.region(id));
    }
    for drop in &matches.boundary_drops {
        let name = definition_name(matcher, drop.entry);
        writeln!(out, "  dropped {} {name}", place(document, at, drop.range)).unwrap();
    }
}

/// 結果の一覧になく、一覧の領域からたどれる領域。
fn parts(matches: &BlockMatches) -> BTreeSet<RegionId> {
    let mut found = BTreeSet::new();
    let mut rest: Vec<&Region> = matches.regions().iter().collect();
    while let Some(region) = rest.pop() {
        let labelled = region.labels.iter().flat_map(|part| &part.regions);
        for &id in region.same_range.iter().chain(labelled) {
            if id.0 as usize >= matches.regions().len() && found.insert(id) {
                rest.push(matches.region(id));
            }
        }
    }
    found
}

fn dump_region(
    out: &mut String,
    document: &Document,
    matcher: &Matcher,
    at: BlockRef,
    id: RegionId,
    region: &Region,
) {
    let mut put = |line: String| writeln!(out, "  {line}").unwrap();
    let name = definition_name(matcher, region.entry);
    let shown = place(document, at, region.range);
    put(format!("[{}] {shown} {name}", id.0));
    for attribute in matcher.attributes(region) {
        let mut line = match attribute.value {
            AttributeValue::Instruction(instruction) => format!("{instruction:?}"),
            AttributeValue::Info { name, value } => format!("{}={value:?}", name.as_str()),
        };
        if let Some(label) = attribute.label {
            let part = place(document, at, attribute.range);
            write!(line, " ${} {part}", label.as_str()).unwrap();
        } else {
            assert_eq!(attribute.range, region.range);
        }
        if attribute.written_in != region.entry {
            write!(
                line,
                " from {}",
                definition_name(matcher, attribute.written_in)
            )
            .unwrap();
        }
        put(format!("    {line}"));
    }
    for part in &region.labels {
        let shown = place(document, at, part.range);
        put(format!(
            "    label ${} {shown} {}",
            part.label.as_str(),
            ids(&part.regions)
        ));
    }
    if !region.same_range.is_empty() {
        put(format!("    same {}", ids(&region.same_range)));
    }
}

fn ids(ids: &[RegionId]) -> String {
    format!("{:?}", ids.iter().map(|id| id.0).collect::<Vec<_>>())
}

/// ソースの位置と、論理テキストの文字列。リンクの記号などで分かれた範囲は、位置を `+` でつなぐ。
fn place(document: &Document, at: BlockRef, range: TextSpan) -> String {
    let block = document.block(at);
    let Some(text) = &block.text else {
        assert_eq!((range.start, range.end), (0, 0));
        return position(document.source_range(at.file, block.source));
    };
    let located = document.locate(at, range).into_iter();
    let positions: Vec<_> = located.map(|found| position(found.range)).collect();
    let text = quoted(&text.as_str()[range.start..range.end]);
    format!("{} {text}", positions.join("+"))
}

fn position(TextRange { start, end }: TextRange) -> String {
    format!(
        "{}:{}-{}:{}",
        start.line, start.column, end.line, end.column
    )
}

/// 改行と全角の空白とインラインコードの記号が、見て分かる形にする。
fn quoted(text: &str) -> String {
    let shown = text.replace('\n', "\\n").replace('\u{3000}', "\\u{3000}");
    format!("«{}»", shown.replace('\u{fffc}', "\\u{fffc}"))
}

#[test]
fn samples_match_their_snapshots() {
    let update = std::env::var_os(UPDATE_VARIABLE).is_some_and(|value| value == "1");
    let mut failures = String::new();
    for (name, profile) in SAMPLES {
        let (list, document) = sample(name, profile);
        let matches = match_document(&document, &[list]);
        let actual = snapshot(&document, &matches.matchers[0], &matches.blocks);
        let file = golden_file(name, "snap");
        if update {
            fs::write(file, actual).unwrap();
            continue;
        }
        let expected = fs::read_to_string(&file).unwrap_or_default();
        if expected == actual {
            continue;
        }
        let same = expected
            .split_inclusive('\n')
            .zip(actual.split_inclusive('\n'));
        let same = same.take_while(|(old, new)| old == new).count();
        let line = |text: &str| text.split_inclusive('\n').nth(same).map(str::to_owned);
        let (old, new) = (line(&expected), line(&actual));
        let number = same + 1;
        writeln!(
            failures,
            "\n{name}.snap: {number} 行目\n- {old:?}\n+ {new:?}"
        )
        .unwrap();
    }
    assert!(
        failures.is_empty(),
        "期待する結果と違うか、期待する結果のファイルがない\n{failures}\n\
         {UPDATE_VARIABLE}=1 を付けて実行すると書き直す。違いの全体は、書き直した後の git diff で確かめる。"
    );
}

#[test]
fn blocks_evaluated_alone_in_reverse_order_equal_the_whole_document() {
    for (name, profile) in SAMPLES {
        let (list, document) = sample(name, profile);
        let matcher = Matcher::new(list.clone());
        let blocks: Vec<_> = document.blocks().collect();
        let alone = blocks.iter().rev();
        let mut alone: Vec<_> = alone
            .map(|&at| matcher.match_block(&document, at))
            .collect();
        alone.reverse();
        assert_eq!(match_document(&document, &[list]).blocks, alone, "{name}");
    }
}
