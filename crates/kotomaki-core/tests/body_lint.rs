//! 本文のリンターの確認：報告の種類の表、種類ごとの報告、並び順。

use std::collections::BTreeSet;

use kotomaki_core::lint::{
    AssetLookup, AssetStatus, FsAssetLookup, RULES, UNREADABLE_FILE, lint_document, lint_file,
};
use kotomaki_core::markdown::{FileInput, ReadOptions, read_file};
use kotomaki_core::model::{Document, ParsedFile};
use kotomaki_core::report::{LineIndex, ProjectPath, Report, Severity, TextRange};
use serde_json::json;

/// 決めたパスの画像だけがある、メモリの上の AssetLookup。
struct MemoryAssets(BTreeSet<&'static str>);

impl MemoryAssets {
    fn new(paths: &[&'static str]) -> Self {
        Self(paths.iter().copied().collect())
    }
}

impl AssetLookup for MemoryAssets {
    fn lookup(&self, path: &str) -> AssetStatus {
        if self.0.contains(path) {
            AssetStatus::Found
        } else {
            AssetStatus::Missing
        }
    }
}

fn read(path: &str, bytes: &[u8]) -> ParsedFile {
    read_file(FileInput { path, bytes }, &ReadOptions::default())
}

fn lint_one(path: &str, bytes: &[u8]) -> Vec<Report> {
    lint_file(&read(path, bytes), &MemoryAssets::new(&[]))
}

fn lint_all(files: &[(&str, &[u8])]) -> Vec<Report> {
    let files = files.iter().map(|(path, bytes)| read(path, bytes));
    let document = Document::assemble(files.collect());
    lint_document(&document, &MemoryAssets::new(&[]))
}

fn places(reports: &[Report]) -> Vec<(&str, &str)> {
    reports
        .iter()
        .map(|report| (report.path.as_str(), report.code.as_str()))
        .collect()
}

#[test]
fn every_rule_has_a_fixed_name_and_severity() {
    use Severity::{Error, Warning};
    let rules: Vec<_> = RULES
        .iter()
        .map(|rule| (rule.code.as_str(), rule.severity))
        .collect();
    assert_eq!(
        rules,
        [
            ("body/invalid-utf8", Error),
            ("body/unreadable-file", Error),
            ("body/front-matter-invalid", Error),
            ("body/format-emphasis", Warning),
            ("body/format-class", Warning),
            ("body/format-html", Warning),
            ("body/format-instruction", Warning),
            ("body/attribute-malformed", Warning),
            ("body/setext-heading", Warning),
            ("body/indented-code", Warning),
            ("body/trailing-space-break", Warning),
            ("body/unknown-alert", Warning),
            ("body/undefined-link-reference", Warning),
            ("body/image-not-found", Error),
            ("body/image-absolute-path", Warning),
            ("body/footnote-undefined", Error),
            ("body/footnote-unused", Warning),
            ("body/duplicate-id", Error),
            ("body/unresolved-reference", Error),
            ("body/attribute-conflict", Error),
        ]
    );
}

#[test]
fn a_rule_makes_a_report_outside_the_linter() {
    let report = UNREADABLE_FILE.report(ProjectPath::new("本文/010.md"), "説明");
    assert_eq!(
        serde_json::to_value(report).unwrap(),
        json!({
            "code": "body/unreadable-file",
            "severity": "error",
            "message": "説明",
            "path": "本文/010.md",
        })
    );
}

#[test]
fn reports_where_a_file_stops_being_utf8_without_a_range() {
    for (bytes, offset, message) in [
        (
            &b"\xFF"[..],
            0,
            "先頭から 1 バイト目から UTF-8 として読めません",
        ),
        (
            b"\xEF\xBB\xBFa\n\xE3\x81",
            5,
            "先頭から 6 バイト目から UTF-8 として読めません",
        ),
    ] {
        assert_eq!(
            serde_json::to_value(lint_one("本文/010.md", bytes)).unwrap(),
            json!([{
                "code": "body/invalid-utf8",
                "severity": "error",
                "message": message,
                "path": "本文/010.md",
                "data": { "offset": offset },
            }])
        );
    }
}

#[test]
fn reports_an_unreadable_front_matter_with_its_position() {
    let source = "\u{feff}---\r\n題: a\r\n題: b\r\n---\r\n本文\r\n";
    let reports = lint_one("010.md", source.as_bytes());
    assert_eq!(places(&reports), [("010.md", "body/front-matter-invalid")]);
    let report = &reports[0];
    assert_eq!(report.severity, Severity::Error);
    assert_eq!(
        report.message,
        "front matter を読めません。同じキーが2回あります"
    );
    let second = source.rfind('題').unwrap();
    let expected = LineIndex::new(source).range(second..second + '題'.len_utf8());
    assert_eq!((expected.start.line, expected.start.column), (3, 1));
    assert_eq!(report.range, Some(expected));
    assert!(report.data.is_empty());
}

#[test]
fn a_yaml_syntax_error_is_explained_in_our_own_words() {
    let reports = lint_one("010.md", "---\na: [\n---\n".as_bytes());
    assert_eq!(reports.len(), 1);
    assert_eq!(
        reports[0].message,
        "front matter を読めません。YAML の書き方が正しくありません"
    );
}

#[test]
fn a_sound_file_has_no_reports() {
    for source in ["", "\n\n", "\u{feff}---\n題: a\n---\n# 題\n\n本文\n"] {
        assert_eq!(lint_one("010.md", source.as_bytes()), [], "{source:?}");
    }
}

#[test]
fn file_names_are_not_checked() {
    let files: [(&str, &[u8]); 3] = [("2_a.md", b"a"), ("10_b.md", b"b"), ("A.MD", b"c")];
    assert_eq!(lint_all(&files), []);
}

#[test]
fn reports_follow_the_order_of_the_files_in_the_document() {
    let invalid_yaml = "---\na\n---\n".as_bytes();
    let files: [(&str, &[u8]); 4] = [
        ("c.md", invalid_yaml),
        ("b.md", "本文".as_bytes()),
        ("a.md", b"\xFF"),
        ("b/a.md", invalid_yaml),
    ];
    let reports = lint_all(&files);
    assert_eq!(
        places(&reports),
        [
            ("c.md", "body/front-matter-invalid"),
            ("a.md", "body/invalid-utf8"),
            ("b/a.md", "body/front-matter-invalid"),
        ]
    );
    assert_eq!(reports, lint_all(&files));
    let each: Vec<Report> = files
        .iter()
        .flat_map(|(path, bytes)| lint_one(path, bytes))
        .collect();
    assert_eq!(reports, each);
}

/// 報告の種類・ソースの切り出し・説明の列。重さが種類の表と違えば panic する。
fn found_in(source: &str) -> Vec<(&'static str, String, String)> {
    lint_one("010.md", source.as_bytes())
        .into_iter()
        .map(|report| {
            let rule = RULES.iter().find(|rule| rule.code == report.code).unwrap();
            assert_eq!(report.severity, rule.severity);
            let range = report.range.unwrap();
            let written = source[range.start.offset..range.end.offset].to_owned();
            (rule.code.as_str(), written, report.message)
        })
        .collect()
}

#[track_caller]
fn assert_found(source: &str, expected: &[(&str, &str)]) {
    let found = found_in(source);
    let found: Vec<_> = found
        .iter()
        .map(|(code, written, _)| (*code, written.as_str()))
        .collect();
    assert_eq!(found, expected, "{source:?}");
}

#[track_caller]
fn assert_messages(source: &str, expected: &[&str]) {
    let found = found_in(source);
    let messages: Vec<_> = found
        .iter()
        .map(|(_, _, message)| message.as_str())
        .collect();
    assert_eq!(messages, expected, "{source:?}");
}

#[test]
fn reports_every_mark_of_emphasis() {
    let code = "body/format-emphasis";
    assert_found(
        "*甲* と **乙** と ~~丙~~\n",
        &[(code, "*甲*"), (code, "**乙**"), (code, "~~丙~~")],
    );
    assert_found("**甲*乙***\n", &[(code, "**甲*乙***"), (code, "*乙*")]);
    assert_found("![*甲*](https://a.b/c)\n", &[(code, "*甲*")]);
    assert_found("\\*甲\\* と 2 * 3 * 4 と `*乙*`\n", &[]);
    assert_messages(
        "*甲* **乙** ~~丙~~\n",
        &[
            "強調は、書式の指定です。本文に書かず、注釈に書いてください",
            "太字は、書式の指定です。本文に書かず、注釈に書いてください",
            "打ち消し線は、書式の指定です。本文に書かず、注釈に書いてください",
        ],
    );
}

#[test]
fn reports_marks_that_stay_in_the_text() {
    let code = "body/format-emphasis";
    assert_found(
        "これは**「重要」**です。~~「古い」~~です。\n",
        &[(code, "**「重要」**"), (code, "~~「古い」~~")],
    );
    assert_found("と**[語]{読み=y}**\n", &[(code, "**[語]{読み=y}**")]);
    assert_found("`甲**「乙」**丙` と 2 ** 3 ** 4\n", &[]);
    assert_messages(
        "これは**「重要」**です。~~「古い」~~です。\n",
        &[
            "「**」を太字の記号として読めないので、文字のまま本文に残ります。前後の「**」を消してください",
            "「~~」を打ち消し線の記号として読めないので、文字のまま本文に残ります。前後の「~~」を消してください",
        ],
    );
}

#[test]
fn reports_every_class() {
    let code = "body/format-class";
    assert_found(
        "[語]{.a #b .c}\n\n段落{.d}\n",
        &[(code, ".a"), (code, ".c"), (code, ".d")],
    );
    assert_found("[語]{#a} と \\{.b} と `{.c}` と {...}\n", &[]);
    assert_messages(
        "[語]{.a}\n",
        &["クラスは、書式の指定です。本文に書かず、注釈に書いてください"],
    );
}

#[test]
fn reports_an_html_block_once_and_every_inline_tag() {
    let code = "body/format-html";
    assert_found(
        "<div>\n<b>甲</b>\n</div>\n\n乙<br>丙<i>丁</i>\n",
        &[
            (code, "<div>\n<b>甲</b>\n</div>"),
            (code, "<br>"),
            (code, "<i>"),
            (code, "</i>"),
        ],
    );
    assert_found("\\<b> と `<b>` と <https://a.b> と 1 < 2 > 1\n", &[]);
    assert_found("```html\n<b>\n```\n", &[]);
    assert_messages(
        "<div>\n\n<b>\n\n![<i>](https://a.b/c)\n",
        &[
            "HTML は、書式の指定です。本文に書かず、注釈に書いてください",
            "HTML は、書式の指定です。本文に書かず、注釈に書いてください",
            "代替テキストの中の HTML は、書式の指定です。本文に書かず、注釈に書いてください",
        ],
    );
}

#[test]
fn an_html_comment_has_its_own_message_wherever_it_is_written() {
    let comment = "HTML のコメントです。本文には書かないでください";
    let tag = "HTML は、書式の指定です。本文に書かず、注釈に書いてください";
    for (source, message) in [
        ("<!-- 甲\n\n乙 -->\n", comment),
        ("  <!-- 甲 --> <!-- 乙 -->\n", comment),
        ("<!-- 閉じない\n", comment),
        ("甲<!-- 乙 -->\n", comment),
        ("![甲<!-- 乙 -->](https://a.b/c)\n", comment),
        ("<!-- 甲 --><b>乙</b>\n", tag),
        ("<b><!-- 甲 --></b>乙\n\n", tag),
        ("<?甲?>\n", tag),
    ] {
        let found = found_in(source);
        assert_eq!(found[0].0, "body/format-html", "{source:?}");
        assert_eq!(found[0].2, message, "{source:?}");
    }
}

#[test]
fn reports_html_in_the_alternative_text_of_images_and_figures() {
    let code = "body/format-html";
    for source in [
        "![甲<b>乙</b>](https://a.b/c)\n",
        "丙![甲<b>乙</b>](https://a.b/c)丁\n",
        "![丙![甲<b>乙</b>](https://a.b/d)](https://a.b/c)\n",
    ] {
        assert_found(source, &[(code, "<b>"), (code, "</b>")]);
    }
    assert_found("![甲 1 < 2 \\<b>](https://a.b/c)\n", &[]);
}

#[test]
fn reports_an_attribute_that_is_an_instruction() {
    let code = "body/format-instruction";
    assert_found(
        "[語]{読み=ご ruby=1}と[語]{@ class=a}\n",
        &[(code, "ruby=1"), (code, "class=a")],
    );
    assert_found("[語]{読み=ご 分類=名詞}\n", &[]);
    assert_messages(
        "[語]{ruby=1}\n",
        &["属性「ruby」は、書式の指定です。本文に書かず、注釈に書いてください"],
    );
}

#[test]
fn reports_malformed_attributes_with_words_that_fit_every_cause() {
    let code = "body/attribute-malformed";
    let message = "波括弧の指定を読めません。書き方が正しくないか、同じ名前の属性が重なっているか、1つの図に固定ID が2つ以上あります";
    for (source, written) in [
        ("[語]{読み= }\n", "{読み= }"),
        ("[語]{読み=a 読み=b}\n", "読み=b"),
        ("[語]{読み＝a}\n", "{読み＝a}"),
        (
            "[岡本]{読み=x は、[東京]{読み=y}へ\n",
            "{読み=x は、[東京]{読み=y}へ",
        ),
        ("![図](https://a.b/c){#a}{#b}\n", "{#b}"),
    ] {
        assert_found(source, &[(code, written)]);
        assert_messages(source, &[message]);
    }
    assert_found("[語]{読み=a 分類=b} と {name} と {a=b}\n", &[]);
    assert_found(
        "[語]{ruby=1 ruby=2}\n",
        &[
            ("body/format-instruction", "ruby=1"),
            (code, "ruby=2"),
            ("body/format-instruction", "ruby=2"),
        ],
    );
}

#[test]
fn reports_ways_of_writing_that_are_hard_to_see() {
    for (source, expected, message) in [
        (
            "題\n===\n",
            ("body/setext-heading", "題\n==="),
            "「=」の下線で書いた見出しです。下線を消し、行の頭に「# 」を付けてください",
        ),
        (
            "> 題\n> --- \n",
            ("body/setext-heading", "題\n> --- "),
            "「-」の下線で書いた見出しです。下線を消し、行の頭に「## 」を付けてください",
        ),
        (
            "甲\n\n    乙\n",
            ("body/indented-code", "乙"),
            "字下げだけで書いたコードブロックです。「```」の行で囲んでください",
        ),
        (
            "甲  \n乙\n",
            ("body/trailing-space-break", "  "),
            "行末の空白で書いた改行です。空白の代わりに「\\」を行末に書いてください",
        ),
    ] {
        assert_found(source, &[expected]);
        assert_messages(source, &[message]);
    }
    for source in ["# 題\n", "```\n乙\n```\n", "甲\\\n乙\n", "甲 \n乙  \n"] {
        assert_found(source, &[]);
    }
}

#[test]
fn reports_an_alert_that_was_not_read_even_when_its_name_is_known() {
    let code = "body/unknown-alert";
    for (source, name) in [
        ("> [!MEMO]\n> 甲\n", "MEMO"),
        (">  [!TIP]\n> 甲\n", "TIP"),
        (">\n> [!NOTE]\n> 甲\n", "NOTE"),
    ] {
        assert_found(source, &[(code, &format!("[!{name}]"))]);
        assert_messages(
            source,
            &[&format!(
                "「[!{name}]」を注記として読めません。引用の最初の行に「> [!NOTE]」の形で書き、種類は NOTE・TIP・IMPORTANT・WARNING・CAUTION から選んでください"
            )],
        );
    }
    assert_found("> [!NOTE]\n> 甲\n\n> 乙\n", &[]);
}

#[test]
fn reports_a_link_reference_without_a_definition() {
    let code = "body/undefined-link-reference";
    assert_found(
        "[甲][無い]と[乙][]\n",
        &[(code, "[甲][無い]"), (code, "[乙][]")],
    );
    assert_found("[甲][有る]と[乙]\n\n[有る]: a.md\n", &[]);
    assert_messages("[甲][無い]\n", &["参照リンクの定義「無い」がありません"]);
}

#[test]
fn reports_each_reference_to_a_footnote_without_a_body() {
    let code = "body/footnote-undefined";
    assert_found("甲[^a]乙[^a]\n", &[(code, "[^a]"), (code, "[^a]")]);
    assert_found("甲[^a]\n\n[^a]: 乙[^b]\n", &[(code, "[^b]")]);
    assert_found("甲[^a]乙[^A]\n\n[^a]: 丙\n", &[]);
    assert_messages("甲[^a]\n", &["脚注「a」の本文が、このファイルにありません"]);
}

#[test]
fn reports_each_footnote_that_no_reference_points_to() {
    let code = "body/footnote-unused";
    assert_found("甲\n\n[^a]: 乙\n", &[(code, "[^a]: 乙")]);
    assert_found("甲[^a]\n\n[^a]: 乙\n\n[^a]: 丙\n", &[(code, "[^a]: 丙")]);
    assert_found(
        "[^a]: 乙\n\n[^a]: 丙\n",
        &[(code, "[^a]: 乙"), (code, "[^a]: 丙")],
    );
    assert_messages(
        "甲\n\n[^a]: 乙\n",
        &[
            "脚注「a」のこの本文を指す参照が、このファイルにありません。同じ名前の本文が2つ以上あるときは、最初のものだけを使います",
        ],
    );
}

#[test]
fn a_reference_inside_a_footnote_counts_as_a_reference() {
    assert_found("甲[^a]\n\n[^a]: 乙[^b]\n\n[^b]: 丙\n", &[]);
    assert_found("[^a]: 甲[^a]\n", &[]);
}

#[test]
fn footnotes_of_different_files_do_not_meet() {
    let files: [(&str, &[u8]); 2] = [
        ("010.md", "甲[^a]\n".as_bytes()),
        ("020.md", "[^a]: 乙\n".as_bytes()),
    ];
    assert_eq!(
        places(&lint_all(&files)),
        [
            ("010.md", "body/footnote-undefined"),
            ("020.md", "body/footnote-unused"),
        ]
    );
}

const NOT_FOUND: &str = "body/image-not-found";

/// `本文/010.md` の報告の種類・ソースの切り出し・`searched-path` の列。
fn images_in(source: &str, assets: &dyn AssetLookup) -> Vec<(String, String, Option<String>)> {
    lint_file(&read("本文/010.md", source.as_bytes()), assets)
        .into_iter()
        .map(|report| {
            let range = report.range.unwrap();
            let searched = report.data.get("searched-path");
            (
                report.code.as_str().to_owned(),
                source[range.start.offset..range.end.offset].to_owned(),
                searched.map(|path| path.as_str().unwrap().to_owned()),
            )
        })
        .collect()
}

/// 見つからない画像の、ソースの切り出しと探したパスだけが返ることを確かめる。
#[track_caller]
fn assert_not_found(source: &str, expected: &[(&str, &str)]) {
    let expected: Vec<_> = expected
        .iter()
        .map(|(written, searched)| {
            (
                NOT_FOUND.to_owned(),
                (*written).to_owned(),
                Some((*searched).to_owned()),
            )
        })
        .collect();
    let assets = MemoryAssets::new(&["本文/a.png", "共通/a b.png"]);
    assert_eq!(images_in(source, &assets), expected, "{source:?}");
}

#[test]
fn reports_a_missing_image_with_the_searched_path() {
    let source = "甲![図](../img/x%20y.png)\n";
    let file = read("本文/010.md", source.as_bytes());
    let reports = lint_file(&file, &MemoryAssets::new(&["img/x%20y.png"]));
    let start = "甲".len();
    let range = LineIndex::new(source).range(start..source.len() - 1);
    assert_eq!(
        serde_json::to_value(reports).unwrap(),
        json!([{
            "code": "body/image-not-found",
            "severity": "error",
            "message": "画像のファイルがありません。探したパスは「img/x y.png」です。大文字と小文字も、実際の名前と同じに書いてください",
            "path": "本文/010.md",
            "range": serde_json::to_value(range).unwrap(),
            "data": { "searched-path": "img/x y.png" },
        }])
    );
}

#[test]
fn an_image_that_exists_has_no_report() {
    assert_not_found(
        "![図](a.png)\n\n甲![図](../共通/a%20b.png)![図](./a.png)\n",
        &[],
    );
    assert_not_found("甲![図](a.PNG)\n", &[("![図](a.PNG)", "本文/a.PNG")]);
}

#[test]
fn the_range_of_a_figure_is_the_line_of_the_image() {
    for (source, written) in [
        ("![図](x.png)\n", "![図](x.png)"),
        ("![図](x.png){#a} \n説明)\n", "![図](x.png){#a}"),
        ("![図](x.png)\\\n[説明]\n", "![図](x.png)"),
        ("> ![図\n> の題](x.png)\n> > 説明\n", "![図\n> の題](x.png)"),
        ("- ![図](x.png)\r\n  説明\r\n", "![図](x.png)"),
    ] {
        assert_not_found(source, &[(written, "本文/x.png")]);
    }
}

#[test]
fn reports_every_place_where_a_missing_image_is_written() {
    let image = ("![図](x.png)", "本文/x.png");
    for source in [
        "甲![図](x.png)乙\n",
        "# ![図](x.png)\n",
        "[![図](x.png)](b.md)\n",
        "> - 甲![図](x.png)\n",
        "![図](a.png)\n説明![図](x.png)\n",
        "|甲|\n|---|\n|![図](x.png)|\n",
        "甲[^a]\n\n[^a]: 乙![図](x.png)\n",
    ] {
        assert_not_found(source, &[image]);
    }
    assert_not_found(
        "![図](x.png)\n説明![図](x.png)と![図](x.png)\n",
        &[image, image, image],
    );
    assert_not_found("甲![図][x]\n\n[x]: x.png\n", &[("![図][x]", "本文/x.png")]);
}

#[test]
fn text_that_is_not_an_image_element_is_not_checked() {
    for source in [
        "`![図](x.png)`\n",
        "```\n![図](x.png)\n```\n",
        "\\![図](x.png)\n",
        "[図](x.png)\n",
    ] {
        assert_not_found(source, &[]);
    }
    assert_not_found(
        "![外![中](x.png)](y.png)\n",
        &[("![外![中](x.png)](y.png)", "本文/y.png")],
    );
}

#[test]
fn the_searched_path_shows_where_an_odd_path_leads() {
    for (destination, searched) in [
        ("", "本文"),
        ("..", "."),
        ("../../x.png", "../x.png"),
        ("../c%3A/x.png", "c:/x.png"),
        ("a.png?b#c", "本文/a.png?b#c"),
    ] {
        let image = format!("![図]({destination})");
        assert_not_found(&format!("甲{image}\n"), &[(&image, searched)]);
    }
}

#[test]
fn an_absolute_path_is_only_warned_about() {
    let source = "![図](/a.png)\n説明![図](C:/a.png)\n";
    let code = "body/image-absolute-path";
    assert_found(
        source,
        &[(code, "![図](/a.png)"), (code, "![図](C:/a.png)")],
    );
    let message = "画像のパスが絶対パスです。本文のファイルからの相対パスで書いてください";
    assert_messages(source, &[message, message]);
    let assets = MemoryAssets::new(&["/a.png", "C:/a.png"]);
    assert_eq!(images_in(source, &assets).len(), 2);
}

#[test]
fn an_image_at_a_url_is_not_checked() {
    assert_found(
        "![図](https://a.b/c.png)\n\n甲![図](HTTP://a.b/c)![図](data:image/png;base64,AA)\n",
        &[],
    );
}

#[test]
fn a_document_reports_missing_images_of_every_file() {
    let source = "甲![図](x.png)\n".as_bytes();
    let files = [("b.md", source), ("a/b.md", source)];
    let reports = lint_all(&files);
    assert_eq!(
        places(&reports),
        [("b.md", NOT_FOUND), ("a/b.md", NOT_FOUND)]
    );
    assert_eq!(reports[0].data["searched-path"], "x.png");
    assert_eq!(reports[1].data["searched-path"], "a/x.png");
}

#[test]
fn a_name_in_a_real_folder_has_to_match_in_case() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::create_dir(temp.path().join("本文")).unwrap();
    std::fs::write(temp.path().join("本文/a.png"), "").unwrap();
    let assets = FsAssetLookup::new(temp.path());
    assert_eq!(
        images_in("![図](a.png)\n\n![図](a.PNG)\n", &assets),
        [(
            NOT_FOUND.to_owned(),
            "![図](a.PNG)".to_owned(),
            Some("本文/a.PNG".to_owned())
        )]
    );
}

const DUPLICATE: &str = "body/duplicate-id";
const UNRESOLVED: &str = "body/unresolved-reference";
const CONFLICT: &str = "body/attribute-conflict";

fn lint_texts(files: &[(&str, &str)]) -> Vec<Report> {
    let files: Vec<_> = files
        .iter()
        .map(|(path, source)| (*path, source.as_bytes()))
        .collect();
    lint_all(&files)
}

/// 報告の種類と、`パス:行 ソースの切り出し` の形の場所と、関係する場所の列。
fn places_of(files: &[(&str, &str)]) -> Vec<(&'static str, String, Vec<String>)> {
    let place = |path: &ProjectPath, range: Option<TextRange>| {
        let (_, source) = files
            .iter()
            .find(|(name, _)| *name == path.as_str())
            .unwrap();
        let range = range.unwrap();
        assert_eq!(
            range,
            LineIndex::new(source).range(range.start.offset..range.end.offset)
        );
        let written = &source[range.start.offset..range.end.offset];
        format!("{}:{} {written}", path.as_str(), range.start.line)
    };
    lint_texts(files)
        .iter()
        .map(|report| {
            let rule = RULES.iter().find(|rule| rule.code == report.code).unwrap();
            assert_eq!(report.severity, rule.severity);
            let related = report.related.iter();
            (
                rule.code.as_str(),
                place(&report.path, report.range),
                related
                    .map(|related| place(&related.path, related.range))
                    .collect(),
            )
        })
        .collect()
}

#[track_caller]
fn assert_places(files: &[(&str, &str)], expected: &[(&str, &str, &[&str])]) {
    let found = places_of(files);
    let found: Vec<_> = found
        .iter()
        .map(|(code, place, related)| {
            let related: Vec<_> = related.iter().map(String::as_str).collect();
            (*code, place.as_str(), related)
        })
        .collect();
    let expected: Vec<_> = expected
        .iter()
        .map(|(code, place, related)| (*code, *place, related.to_vec()))
        .collect();
    assert_eq!(found, expected, "{files:?}");
}

fn suggestions(reports: &[Report]) -> Vec<Option<&str>> {
    reports
        .iter()
        .map(|report| report.data.get("suggestion")?.as_str())
        .collect()
}

#[test]
fn reports_every_place_of_a_duplicated_id_with_the_other_places() {
    let files = [
        ("b.md", "# 題 {#a}\n\n[語]{#a}と[](#a)\n"),
        ("a.md", "前\n\n![図](https://a.b/c){#a}\n\n段落{#b}\n"),
    ];
    let (first, second, third) = ("b.md:1 a", "b.md:3 {#a}", "a.md:3 a");
    assert_places(
        &files,
        &[
            (DUPLICATE, first, &[second, third]),
            (DUPLICATE, second, &[first, third]),
            (DUPLICATE, third, &[first, second]),
        ],
    );
    let reports = lint_texts(&files);
    assert_eq!(suggestions(&reports), [None, Some("a-2"), Some("a-3")]);
    let messages: Vec<_> = reports.iter().map(|report| &report.message).collect();
    assert_eq!(
        messages,
        [
            "固定ID「a」が、文書の中で重なっています",
            "固定ID「a」が、文書の中で重なっています。代わりに「a-2」を使えます",
            "固定ID「a」が、文書の中で重なっています。代わりに「a-3」を使えます",
        ]
    );
    assert_eq!(
        serde_json::to_value(&reports[1].related[1]).unwrap()["message"],
        "同じ固定ID を書いた箇所"
    );
}

#[test]
fn suggested_ids_are_unused_and_differ_from_each_other() {
    let source = "{#a}\n\n{#a}\n\n{#a-2}\n\n{#a}\n\n{#a-2}\n\n{#a-4}\n\n{#A}\n";
    assert_eq!(
        suggestions(&lint_texts(&[("a.md", source)])),
        [None, Some("a-3"), None, Some("a-5"), Some("a-2-2")]
    );
}

#[test]
fn ids_that_differ_are_not_duplicates() {
    assert_places(&[("a.md", "{#a}\n\n{#A}\n"), ("b.md", "{#a-2}\n")], &[]);
}

#[test]
fn reports_a_reference_to_an_id_that_no_file_has() {
    let files = [
        ("a.md", "[甲](#b)と[](#無い)\n"),
        ("b.md", "# 題 {#b}\n\n[乙](#B)と[丙](#)と`[](#x)`\n"),
    ];
    assert_places(
        &files,
        &[
            (UNRESOLVED, "a.md:1 [](#無い)", &[]),
            (UNRESOLVED, "b.md:3 [乙](#B)", &[]),
        ],
    );
    let reports = lint_texts(&files);
    assert_eq!(
        reports[0].message,
        "参照が指す固定ID「無い」が、文書の中にありません"
    );
    assert!(reports[0].data.is_empty());
}

#[test]
fn reports_every_declaration_of_a_word_whose_values_differ() {
    let files = [
        (
            "b.md",
            "[岡本]{@ 読み=おかもと 分類=人物}と[岡本]{@ 読み=おかほん}\n",
        ),
        (
            "a.md",
            "> [岡本]{@ 読み=おかもと}\n\n[岡本]{@ 分類=人物}と[岡本]{読み=x}と[岡田]{@ 読み=y}\n",
        ),
    ];
    let first = "b.md:1 [岡本]{@ 読み=おかもと 分類=人物}";
    let second = "b.md:1 [岡本]{@ 読み=おかほん}";
    let third = "a.md:1 [岡本]{@ 読み=おかもと}";
    assert_places(
        &files,
        &[
            (CONFLICT, first, &[second, third]),
            (CONFLICT, second, &[first, third]),
            (CONFLICT, third, &[first, second]),
        ],
    );
    let reports = lint_texts(&files);
    for report in &reports {
        assert_eq!(
            report.message,
            "語「岡本」の属性「読み」の値が、宣言によって違います"
        );
        assert_eq!(report.related[0].message, "同じ語の宣言");
        assert!(report.data.is_empty());
    }
}

#[test]
fn a_declaration_with_two_conflicting_attributes_has_one_report() {
    let files = [(
        "a.md",
        "[語]{@ 分類=a 読み=b}\n\n[語]{@ 読み=c}\n\n[語]{@ 読み=b 分類=d}\n",
    )];
    let first = "a.md:1 [語]{@ 分類=a 読み=b}";
    let second = "a.md:3 [語]{@ 読み=c}";
    let third = "a.md:5 [語]{@ 読み=b 分類=d}";
    assert_places(
        &files,
        &[
            (CONFLICT, first, &[second, third]),
            (CONFLICT, second, &[first, third]),
            (CONFLICT, third, &[first, second]),
        ],
    );
    let reports = lint_texts(&files);
    let messages: Vec<_> = reports.iter().map(|report| &report.message).collect();
    assert_eq!(
        messages,
        [
            "語「語」の属性「分類」「読み」の値が、宣言によって違います",
            "語「語」の属性「読み」の値が、宣言によって違います",
            "語「語」の属性「読み」「分類」の値が、宣言によって違います",
        ]
    );
}

#[test]
fn declarations_that_do_not_contradict_have_no_report() {
    for source in [
        "[語]{@ 読み=a}と[語]{@ 読み=a}\n",
        "[語]{@ 読み=a}と[語]{@ 分類=b}\n",
        "[語]{読み=a}と[語]{読み=b}と[語]{@ 読み=c}\n",
        "[甲乙]{@ 読み=a}と[乙甲]{@ 読み=b}と[甲]{@ 読み=c}\n",
        "[]{@ 読み=a}と[]{@ 読み=b}\n",
        "[`a`]{@ 読み=a}と[`b`]{@ 読み=b}\n",
        "[甲`a`乙]{@ 読み=a}と[甲`b`乙]{@ 読み=b}\n",
    ] {
        assert_places(&[("a.md", source)], &[]);
    }
}

#[test]
fn a_code_beside_a_word_does_not_hide_a_conflict() {
    assert_places(
        &[("a.md", "`a`[語]{@ 読み=a}`b`\n\n[語]{@ 読み=b}`c`\n")],
        &[
            (
                CONFLICT,
                "a.md:1 [語]{@ 読み=a}",
                &["a.md:3 [語]{@ 読み=b}"],
            ),
            (
                CONFLICT,
                "a.md:3 [語]{@ 読み=b}",
                &["a.md:1 [語]{@ 読み=a}"],
            ),
        ],
    );
}

#[test]
fn a_long_word_is_cut_in_the_message() {
    let twenty = "𠮟る".repeat(10);
    for (word, shown) in [
        (twenty.clone(), twenty.clone()),
        (format!("{twenty}x"), format!("{twenty}…")),
        ("甲\\\n乙".to_owned(), "甲 乙".to_owned()),
    ] {
        let source = format!("[{word}]{{@ 読み=a}}\n\n[{word}]{{@ 読み=b}}\n");
        let reports = lint_texts(&[("a.md", &source)]);
        let message = format!("語「{shown}」の属性「読み」の値が、宣言によって違います");
        assert_eq!(reports.len(), 2, "{source:?}");
        assert_eq!(reports[0].message, message);
        assert_eq!(reports[1].message, message);
    }
}

#[test]
fn related_places_are_the_first_twenty_others_in_the_order_of_the_document() {
    let ids = "{#a}\n\n".repeat(22);
    let words: String = (0..22)
        .map(|n| format!("[語]{{@ 読み={n} 分類={n}}}\n\n"))
        .collect();
    for source in [ids, words] {
        let reports = lint_texts(&[("a.md", &source)]);
        assert_eq!(reports.len(), 22);
        for (at, report) in reports.iter().enumerate() {
            let lines: Vec<_> = report
                .related
                .iter()
                .map(|related| related.range.unwrap().start.line)
                .collect();
            let others = (0..22).filter(|other| *other != at).take(20);
            let expected: Vec<_> = others.map(|other| 2 * other + 1).collect();
            assert_eq!(lines, expected);
        }
    }
}

#[test]
fn a_single_file_is_not_checked_for_problems_of_the_document() {
    let source = "{#a}\n\n{#a}\n\n[](#x)\n\n[語]{@ 読み=a}と[語]{@ 読み=b}\n";
    assert_eq!(lint_one("a.md", source.as_bytes()), []);
    let reports = lint_texts(&[("a.md", source)]);
    let codes: Vec<_> = reports.iter().map(|report| report.code.as_str()).collect();
    assert_eq!(
        codes,
        [DUPLICATE, DUPLICATE, UNRESOLVED, CONFLICT, CONFLICT]
    );
    assert_eq!(reports, lint_texts(&[("a.md", source)]));
}

#[test]
fn handles_many_duplicated_ids() {
    let count = 5_000;
    let reports = lint_texts(&[("a.md", &"{#a}\n\n".repeat(count))]);
    assert_eq!(reports.len(), count);
    let last = format!("a-{count}");
    assert_eq!(suggestions(&reports).last().unwrap(), &Some(last.as_str()));
}

/// 同じ長さの長い語が、段落ごとに深さの数だけ入れ子になる。
#[test]
fn handles_deeply_nested_words_of_equal_length() {
    let depth = 20_000;
    let nested = |value: &str| {
        let close = format!("x]{{@ a={value}}}\n");
        let (open, filler) = ("[".repeat(depth), "x".repeat(12 * depth));
        format!("{open}{filler}{}\n", close.repeat(depth))
    };
    let source = nested("b") + &nested("c");
    let reports = lint_texts(&[("a.md", &source)]);
    assert_eq!(reports.len(), 2 * depth);
    for report in &reports {
        assert_eq!(report.code.as_str(), CONFLICT);
        assert_eq!(report.related.len(), 1);
        assert!(report.message.len() < 200);
    }
}
