//! 照合の時間を手で計測する。

use std::collections::HashSet;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use kotomaki_core::markdown::BodyProfile;
use kotomaki_core::model::{BlockRef, Document};
use kotomaki_rules::matching::{Matcher, match_document};
use kotomaki_rules::overlay::DefinitionList;

use crate::load;

const TEXTS: usize = 1_500;
const REGEXES: usize = 200;
const COMBINATIONS: usize = 300;
const BODY_BYTES: usize = 600_000;
const PARAGRAPH_CHARS: usize = 2_000;
const DOCUMENT_ROUNDS: usize = 5;
const PARAGRAPH_ROUNDS: usize = 11;

/// 段落のほとんどの文字に領域を作る正規表現。`REGEXES` に含める。
const WIDE_REGEXES: [&str; 5] = [
    "/./",
    r"/\S/",
    "/[^、。]/",
    r"/\P{P}/",
    r"/[\p{Han}\p{Hiragana}\p{Katakana}ー]/",
];

/// 段落のほとんどの文字に領域を作る参照の組み合わせ。`COMBINATIONS` に含める。
const WIDE_COMBINATIONS: [&str; 5] = [
    "any",
    "any not-in=bracket",
    "any not-followed-by=punct",
    "any not-preceded-by=digit",
    "kanji | hiragana | katakana",
];

/// 参照の組み合わせのうち、ラベルと、入れ子の繰り返しを使うものの数。
#[derive(Clone, Copy)]
struct Mix {
    labelled: usize,
    nested: usize,
}

#[test]
#[ignore = "時間を手で計測する"]
fn speed() {
    let lines = document_lines();
    let words = words(&lines);
    let body = body(&lines);
    let paragraphs = paragraphs(&lines);

    let natural = Mix {
        labelled: 30,
        nested: 10,
    };
    measure(
        "ラベル 30 個、入れ子の繰り返し 10 個を含む",
        &rules(&words, natural),
        &body,
        &paragraphs,
    );
    let plain = Mix {
        labelled: 0,
        nested: 0,
    };
    measure(
        "ラベルと入れ子の繰り返しを含まない",
        &rules(&words, plain),
        &body,
        &paragraphs,
    );
}

fn measure(title: &str, rules: &str, body: &str, paragraphs: &[String]) {
    let (list, document) = load(rules, body, BodyProfile::Technical);
    let paragraphs: Vec<_> = paragraphs.iter().map(|text| paragraph(text)).collect();
    check_wide_definitions(&list, &paragraphs[0]);

    let lists = [Arc::clone(&list)];
    let mut regions = 0;
    let whole = times(DOCUMENT_ROUNDS, || {
        let started = Instant::now();
        let matches = match_document(&document, &lists);
        let time = started.elapsed();
        regions = matches.blocks.iter().map(|at| at.regions().len()).sum();
        time
    });
    let preparation = times(DOCUMENT_ROUNDS, || {
        let started = Instant::now();
        let matcher = Matcher::new(Arc::clone(&list));
        let time = started.elapsed();
        drop(matcher);
        time
    });
    let first = times(DOCUMENT_ROUNDS, || {
        let matcher = Matcher::new(Arc::clone(&list));
        paragraph_time(&matcher, &paragraphs[0])
    });

    let warm = match_document(&document, &lists).matchers.remove(0);
    let again = times(PARAGRAPH_ROUNDS, || paragraph_time(&warm, &paragraphs[0]));
    let mut every: Vec<_> = paragraphs
        .iter()
        .map(|at| times(PARAGRAPH_ROUNDS, || paragraph_time(&warm, at))[PARAGRAPH_ROUNDS / 2])
        .collect();
    every.sort_unstable();

    let blocks = document.blocks().map(|at| document.block(at));
    let texts: Vec<_> = blocks.filter_map(|block| block.text.as_ref()).collect();
    let bytes: usize = texts.iter().map(|text| text.as_str().len()).sum();
    println!("\n{title}");
    println!(
        "  本文 {} バイト（文字のあるブロック {} 個、論理テキスト {bytes} バイト）、領域 {regions} 個",
        body.len(),
        texts.len()
    );
    println!("  600KB（準備と初回の評価を含む）  {}", summary(&whole));
    println!(
        "    準備だけ                       {}",
        summary(&preparation)
    );
    println!("  段落1つ、準備の直後              {}", summary(&first));
    println!("  段落1つ、全体を評価した後        {}", summary(&again));
    println!(
        "    段落 {} 個それぞれの中央値     {}",
        every.len(),
        summary(&every)
    );
}

fn times(rounds: usize, run: impl FnMut() -> Duration) -> Vec<Duration> {
    let mut times: Vec<_> = std::iter::repeat_with(run).take(rounds).collect();
    times.sort_unstable();
    times
}

/// `times` は昇順に並べておく。
fn summary(times: &[Duration]) -> String {
    let ms = |time: Duration| time.as_secs_f64() * 1_000.0;
    format!(
        "中央値 {:.2}ms（最小 {:.2}、最大 {:.2}）",
        ms(times[times.len() / 2]),
        ms(times[0]),
        ms(times[times.len() - 1])
    )
}

fn paragraph(text: &str) -> (Document, BlockRef) {
    let (_, document) = load("", text, BodyProfile::Technical);
    let mut blocks = document.blocks();
    let at = blocks.next().unwrap();
    assert!(blocks.next().is_none());
    drop(blocks);
    let text = document.block(at).text.as_ref().unwrap();
    assert_eq!(text.as_str().chars().count(), PARAGRAPH_CHARS);
    (document, at)
}

fn paragraph_time(matcher: &Matcher, (document, at): &(Document, BlockRef)) -> Duration {
    let started = Instant::now();
    let matches = matcher.match_block(document, *at);
    let time = started.elapsed();
    assert!(!matches.regions().is_empty());
    time
}

/// 定義の数と、`広い.` の定義がどれも段落の半分より多くの文字に領域を作ることを確かめる。
fn check_wide_definitions(list: &Arc<DefinitionList>, (document, at): &(Document, BlockRef)) {
    let written = list.entries.iter().filter(|at| at.origin.file.is_some());
    assert_eq!(written.count(), TEXTS + REGEXES + COMBINATIONS);
    let matcher = Matcher::new(Arc::clone(list));
    let name = |id: usize| list.entries[id].definition.definition.name.as_str();
    for definition in matcher.unevaluated() {
        let entry = &list.entries[definition.entry.0 as usize];
        assert!(
            entry.origin.file.is_none(),
            "{}",
            name(definition.entry.0 as usize)
        );
    }

    let matches = matcher.match_block(document, *at);
    let mut counts = vec![0; list.entries.len()];
    for region in matches.regions() {
        counts[region.entry.0 as usize] += 1;
    }
    let wide = (0..counts.len()).filter(|&id| name(id).starts_with("広い."));
    let wide: Vec<_> = wide.map(|id| counts[id]).collect();
    assert_eq!(wide.len(), WIDE_REGEXES.len() + WIDE_COMBINATIONS.len());
    assert!(
        wide.iter().all(|&count| count > PARAGRAPH_CHARS / 2),
        "{wide:?}"
    );
}

/// `doc/` の文書の、空行とコードの囲みを除いた行。
fn document_lines() -> Vec<String> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../doc");
    let entries = fs::read_dir(folder).unwrap();
    let mut files: Vec<_> = entries.map(|entry| entry.unwrap().path()).collect();
    files.retain(|path| path.extension().is_some_and(|extension| extension == "md"));
    files.sort();
    let texts = files.iter().map(|path| fs::read_to_string(path).unwrap());
    let text: String = texts.collect();
    let lines = text.lines().map(str::trim);
    let lines = lines.filter(|line| !line.is_empty() && !line.starts_with("```"));
    lines.map(str::to_owned).collect()
}

/// 1行を1つの段落にし、決まった大きさになるまで文書をくり返した本文。
fn body(lines: &[String]) -> String {
    let mut body = String::new();
    for line in lines.iter().cycle() {
        if body.len() >= BODY_BYTES {
            break;
        }
        write!(body, "{line}\n\n").unwrap();
    }
    body
}

/// Markdown の記号を除いた文書を、同じ長さに切った段落。
fn paragraphs(lines: &[String]) -> Vec<String> {
    let chars: Vec<char> = lines
        .iter()
        .flat_map(|line| line.chars())
        .filter(|at| !at.is_whitespace() && (!at.is_ascii_punctuation() || ".,:=\"".contains(*at)))
        .collect();
    let (paragraphs, _) = chars.as_chunks::<PARAGRAPH_CHARS>();
    paragraphs
        .iter()
        .map(|chars| chars.iter().collect())
        .collect()
}

/// 文書に現れる、同じ種類の文字が続く語と、それに次の語をつなげた語。どれも 2〜8 文字で、現れる順。
fn words(lines: &[String]) -> Vec<String> {
    let kind = |at: char| match at {
        '一'..='龠' | '々' => 1,
        'ァ'..='ヶ' | 'ー' => 2,
        'a'..='z' | 'A'..='Z' => 3,
        'ぁ'..='ん' => 4,
        _ => 0,
    };
    let mut seen = HashSet::new();
    let mut words = Vec::new();
    for line in lines {
        let chars: Vec<char> = line.chars().collect();
        let runs: Vec<_> = chars.chunk_by(|&a, &b| kind(a) == kind(b)).collect();
        for at in 0..runs.len() {
            let next = runs.get(at + 1).filter(|next| kind(next[0]) != 0);
            let joined = next.map(|next| [runs[at], next].concat());
            for word in [Some(runs[at].to_vec()), joined].into_iter().flatten() {
                let word: String = word.iter().collect();
                let fits = (2..=8).contains(&word.chars().count());
                if matches!(kind(runs[at][0]), 1..=3) && fits && seen.insert(word.clone()) {
                    words.push(word);
                }
            }
        }
    }
    words
}

fn rules(words: &[String], mix: Mix) -> String {
    let mut rules = String::new();
    let word = |at: usize| words[at * 7 % words.len()].as_str();

    assert!(words.len() >= TEXTS, "語が {} 個しかない", words.len());
    for at in 0..TEXTS {
        let word = &words[at * words.len() / TEXTS];
        let fold = if word.ends_with('ー') {
            "fold=long-vowel"
        } else if word.is_ascii() {
            "fold=case"
        } else {
            ""
        };
        writeln!(rules, "語.{at} : \"{word}\" {fold} : 分類=\"{}\"", at % 10).unwrap();
    }

    for (at, pattern) in WIDE_REGEXES.iter().enumerate() {
        writeln!(
            rules,
            "広い.正規表現.{at} : {pattern} boundary=none : nobreak"
        )
        .unwrap();
    }
    for at in 0..REGEXES - WIDE_REGEXES.len() {
        let (a, b, n) = (word(at), word(at + 1_000), at % 7 + 2);
        let pattern = match at % 12 {
            0 => format!("{a}[ぁ-ん]{{1,{n}}}"),
            1 => format!(r"[0-9]+(\.[0-9]+)*{a}"),
            2 => format!("({a}|{b})(の|を|に)"),
            3 => format!(r"\p{{Han}}{{1,{n}}}{a}"),
            4 => format!("{a}[^、。]{{0,{n}}}{b}"),
            5 => format!("[ァ-ヶー]+{a}"),
            6 => format!("{a}(する|した|して|され)"),
            7 => format!("(新|旧|再|未)?{a}(化|的|性)?"),
            8 => format!("[A-Z][a-z]{{{n},}}"),
            9 => format!("第?[0-9〇一二三四五六七八九十]{{1,{n}}}(章|節|個|行|回)"),
            10 => format!(r"\p{{Han}}{{{n},}}(する|した)"),
            _ => format!("[ァ-ヶー]{{{n},}}(の|を|に)"),
        };
        writeln!(rules, "式.{at} : /{pattern}/ : 種類=\"{}\"", at % 5).unwrap();
    }

    for (at, pattern) in WIDE_COMBINATIONS.iter().enumerate() {
        writeln!(rules, "広い.組.{at} : {pattern} boundary=none : nobreak").unwrap();
    }
    for at in 0..COMBINATIONS - WIDE_COMBINATIONS.len() {
        let name = |step: usize| format!("語.{}", (at * 5 + step * 301) % TEXTS);
        let (a, b, c) = (name(0), name(1), name(2));
        let regex = format!("式.{}", at % (REGEXES - WIDE_REGEXES.len()));
        let class = at % 10;
        let (pattern, content) = if at < mix.labelled {
            match at % 3 {
                0 => (
                    format!("({a} | {b} | {c})$p (\"の\" | \"を\")$q"),
                    "class$p=\"head\"",
                ),
                1 => (format!("digit{{1,}}$p ({a} | \"個\" | \"行\")$q"), "tcy$p"),
                _ => (
                    format!("({a} | {b})$p any{{0,10}} {c}$q"),
                    "class$q=\"near\"",
                ),
            }
        } else if at < mix.labelled + mix.nested {
            match at % 2 {
                0 => (
                    format!("(({a} | {b} | katakana{{1,}}) \"・\"{{0,1}}){{1,}}"),
                    "",
                ),
                _ => (format!("(kanji{{1,}} (\"の\" | \"と\")){{1,3}} {a}"), ""),
            }
        } else {
            let pattern = match at % 12 {
                0 => format!("{a} | {b} | {c} | {}", name(3)),
                1 => format!("({a} | {b} | {c}) (\"の\" | \"を\" | \"は\")"),
                2 => format!("({a} | {b}) any{{0,10}} {c}"),
                3 => format!("{a} | {b} in=bracket"),
                4 => format!("{regex} not-in=bracket"),
                5 => format!("kanji{{2,}} has={a} length=2..8"),
                6 => format!("({a} | {b}) not-followed-by=kanji not-preceded-by=kanji"),
                7 => format!("{a}[分類=\"{class}\"] | {b}"),
                8 => format!("({a} | {b} | {c}) start=sentence"),
                9 => format!("digit{{1,}} ({a} | \"個\" | \"行\" | \"文字\")"),
                10 => format!("({regex} | {a}) before={b}"),
                _ => format!("katakana{{2,}} \"の\" (kanji{{1,}} | {a})"),
            };
            (pattern, "nobreak")
        };
        writeln!(rules, "組.{at} : {pattern} : {content}").unwrap();
    }
    rules
}
