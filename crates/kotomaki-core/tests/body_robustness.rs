//! 記法の断片を決まった種の乱数で組み合わせた入力で、読み込みが必ず終わり、位置の対応の性質が保たれることを確かめる。

#[path = "body/properties.rs"]
mod properties;

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use kotomaki_core::markdown::{BodyProfile, FileInput, ReadOptions, read_file};

const SEEDS: u64 = 20_000;
const MAX_FRAGMENTS: usize = 14;
/// 1つの入力を読み終わるまで待つ長さ。ふつうは 1 ミリ秒もかからない。
const TIME_LIMIT: Duration = Duration::from_secs(60);

const FRAGMENTS: &[&str] = &[
    "\n",
    "\n",
    "\n",
    "\n\n",
    "\r\n",
    "\r\n",
    "\r",
    "\r",
    "\r\r",
    " ",
    "  ",
    "    ",
    "\t",
    "\u{3000}",
    "\u{FEFF}",
    "a",
    "あ",
    "語。",
    "b c",
    "#",
    "# ",
    "## 題",
    ">",
    "> ",
    "> ",
    "- ",
    "- ",
    "1. ",
    "* ",
    "- [x] ",
    "-",
    "--",
    "---",
    "---\n",
    "===",
    "k: 1\n",
    "---\nk: 1\n---\n",
    "\n|a|b|\n|-|-|\n|",
    "\n\n> [!NOTE]\n> ",
    "`",
    "`x`",
    "```",
    "~~~",
    "*",
    "**",
    "~~",
    "_",
    "\\",
    "&amp;",
    "&#12354;",
    "[",
    "]",
    "(",
    ")",
    "https://a.b/]",
    "[a](u)",
    "[a](#b)",
    "[](#b)",
    "[a][b]",
    "[a]: u",
    "<https://a.b>",
    "https://a.b/",
    "!",
    "![a](b.png)",
    "\n![a](b.png)\n",
    "  \n![a](b.png){#a}\n",
    "**「",
    "」**",
    "~~「",
    "[^",
    "[^a]",
    "[^a]: ",
    "[!NOTE]",
    "[!X]",
    "{",
    "}",
    "{#",
    "{#a}",
    "{.c}",
    "{x=1}",
    "{@ x=\"1 2\"}",
    "[語]",
    "[語]{x=1 ",
    "[語]{@ x＝1",
    "[語]{x＝1}",
    "＝",
    "|",
    "|a|b|",
    "|-|-|",
    "<b>",
    "<div>",
    "<!--",
    "-->",
    "<br>",
];
/// 途中で切れた UTF-8。
const BROKEN: &[u8] = "あ".as_bytes().split_at(2).0;

/// 同じ種からいつも同じ数の列を作る（SplitMix64）。
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }
}

fn input(seed: u64) -> Vec<u8> {
    let mut random = Random(seed);
    let count = 1 + random.below(MAX_FRAGMENTS);
    // 1つでもあるとファイルの全体を読まないので、まれに入れる。
    let broken = (random.below(32) == 0).then(|| random.below(count));
    let mut bytes = Vec::new();
    for index in 0..count {
        bytes.extend_from_slice(FRAGMENTS[random.below(FRAGMENTS.len())].as_bytes());
        if broken == Some(index) {
            bytes.extend_from_slice(BROKEN);
        }
    }
    bytes
}

fn check(bytes: &[u8]) -> Result<(), String> {
    for profile in [BodyProfile::Technical, BodyProfile::Novel] {
        let input = FileInput {
            path: "a.md",
            bytes,
        };
        let file = read_file(input, &ReadOptions { profile });
        properties::check(file).map_err(|problem| format!("{profile:?}: {problem}"))?;
    }
    Ok(())
}

#[test]
fn any_combination_of_fragments_is_read_with_correct_positions() {
    let (sender, results) = mpsc::channel();
    thread::spawn(move || {
        for seed in 0..SEEDS {
            if sender.send(check(&input(seed))).is_err() {
                break;
            }
        }
    });
    for seed in 0..SEEDS {
        let problem = match results.recv_timeout(TIME_LIMIT) {
            Ok(Ok(())) => continue,
            Ok(Err(problem)) => problem,
            Err(_) => "読み込みか確認が、途中で panic したか、時間内に終わらない".to_owned(),
        };
        panic!(
            "種 {seed}: {problem}\n入力：{:?}",
            String::from_utf8_lossy(&input(seed))
        );
    }
}
