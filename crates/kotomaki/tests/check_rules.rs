//! 検査のコマンドを通した、注釈の検査のテスト。

mod common;

use std::path::Path;
use std::process::Command;

use common::project;

const NO_PROBLEMS: &str = "エラー 0 件、警告 0 件\n";

fn check(root: &Path, format: &str) -> (String, Option<i32>) {
    check_target(root, ".", format)
}

fn check_target(root: &Path, target: &str, format: &str) -> (String, Option<i32>) {
    let output = Command::new(env!("CARGO_BIN_EXE_kotomaki"))
        .current_dir(root)
        .args(["check", target, "--format", format])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
    (
        String::from_utf8(output.stdout).unwrap(),
        output.status.code(),
    )
}

/// 報告ごとに、`パス:行:列 種別` と、関係する場所の `パス:行` を並べたもの。
#[track_caller]
fn assert_found(files: &[(&str, &str)], expected: &[(&str, &[&str])]) {
    assert_found_in(".", files, expected);
}

#[track_caller]
fn assert_found_in(target: &str, files: &[(&str, &str)], expected: &[(&str, &[&str])]) {
    let (_temp, root) = project(files);
    let (stdout, code) = check_target(&root, target, "json");
    let output: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    let place = |value: &serde_json::Value| {
        let path = value["path"].as_str().unwrap();
        match value["range"]["start"]["line"].as_u64() {
            Some(line) => format!("{path}:{line}"),
            None => path.to_owned(),
        }
    };
    let found: Vec<(String, Vec<String>)> = output["reports"]
        .as_array()
        .unwrap()
        .iter()
        .map(|report| {
            let related = report["related"].as_array().into_iter().flatten();
            (
                format!("{} {}", place(report), report["code"].as_str().unwrap()),
                related.map(place).collect(),
            )
        })
        .collect();
    let expected: Vec<(String, Vec<String>)> = expected
        .iter()
        .map(|(report, related)| {
            let related = related.iter().map(|place| (*place).to_owned());
            ((*report).to_owned(), related.collect())
        })
        .collect();
    assert_eq!(found, expected);
    assert_eq!(
        code,
        Some(stdout.contains("\"severity\": \"error\"").into())
    );
}

const TROUBLED: &[(&str, &str)] = &[
    ("kotomaki.toml", ""),
    ("010.md", ""),
    ("020.md", ""),
    (
        "_kotomaki.rules",
        "台詞 \"「\" :\n甲 : 乙 :\n乙 : 甲 :\n丙 : 丁 :\n\
         @include \"ない.rules\"\n@include \"人物.rules\"\n",
    ),
    (
        "人物.rules",
        "@no-inherit\n@include \"_kotomaki.rules\"\n戊 : 戊 :\n\
         己 : \"あ\"$n : class$n=\"人名\"\n己 : \"い\" : 己\n",
    ),
];

#[test]
fn every_kind_of_problem_is_shown_in_the_text_format() {
    let (_temp, root) = project(TROUBLED);
    let (stdout, code) = check(&root, "text");
    assert_eq!(
        stdout,
        r#"_kotomaki.rules:1:9: エラー: 欄の区切りの `:` が1つ足りません。`定義名 : マッチ : 注釈内容` のように、注釈内容が空でも、ちょうど2つ書いてください [rules/syntax]
_kotomaki.rules:2:1: エラー: 「甲」の参照が循環しています（甲 → 乙 → 甲）。循環する定義のどれか1つから、次の定義名を消してください [rules/reference-cycle]
  _kotomaki.rules:2:1: 循環する定義「甲」
  _kotomaki.rules:3:1: 循環する定義「乙」
  010.md: この誤りが起きる最初の本文のファイル
_kotomaki.rules:3:1: エラー: 「乙」の参照が循環しています（乙 → 甲 → 乙）。循環する定義のどれか1つから、次の定義名を消してください [rules/reference-cycle]
  _kotomaki.rules:3:1: 循環する定義「乙」
  _kotomaki.rules:2:1: 循環する定義「甲」
  010.md: この誤りが起きる最初の本文のファイル
_kotomaki.rules:4:5: エラー: 「丁」という名前の定義がありません。綴りを確かめるか、`丁 : "…" :` のような定義を、同じ本文に効く注釈ファイルに書いてください [rules/undefined-name]
  010.md: この誤りが起きる最初の本文のファイル
_kotomaki.rules:5:1: エラー: 取り込むファイル「ない.rules」がありません。取り込む側のファイルのフォルダからの相対パスと、大文字と小文字の違いを確かめてください [rules/include-missing]
人物.rules:1:1: 警告: この `@no-inherit` は効きません。上のフォルダの注釈を受け継がないようにするには、そのフォルダの `_kotomaki.rules` に直接書いてください [rules/no-inherit-ineffective]
人物.rules:2:1: エラー: 取り込みが循環するので、「_kotomaki.rules」を取り込みません。循環する取り込みの行を、どれか1つ消してください [rules/include-cycle]
  _kotomaki.rules:6:1: 循環する取り込みの行
  人物.rules:2:1: 循環する取り込みの行
人物.rules:3:5: エラー: 「戊」の1つ前の定義がありません。定義の中に書いた自分の定義名は、1つ前の同じ名前の定義を指します。この行より前に「戊」を定義するか、この行から自分の定義名を消してください [rules/self-reference-without-previous]
  010.md: この誤りが起きる最初の本文のファイル
人物.rules:5:11: エラー: 引き継いだ属性「class」が指すラベル「n」が、この行のマッチにありません。マッチの部品に `人物$n` のように付けるか、属性「class」をこの行に書き直してください [rules/label-unknown]
  010.md: この誤りが起きる最初の本文のファイル
エラー 8 件、警告 1 件
"#
    );
    assert_eq!(code, Some(1));
}

#[test]
fn every_kind_of_problem_is_in_the_json() {
    assert_found(
        TROUBLED,
        &[
            ("_kotomaki.rules:1 rules/syntax", &[]),
            (
                "_kotomaki.rules:2 rules/reference-cycle",
                &["_kotomaki.rules:2", "_kotomaki.rules:3", "010.md"],
            ),
            (
                "_kotomaki.rules:3 rules/reference-cycle",
                &["_kotomaki.rules:3", "_kotomaki.rules:2", "010.md"],
            ),
            ("_kotomaki.rules:4 rules/undefined-name", &["010.md"]),
            ("_kotomaki.rules:5 rules/include-missing", &[]),
            ("人物.rules:1 rules/no-inherit-ineffective", &[]),
            (
                "人物.rules:2 rules/include-cycle",
                &["_kotomaki.rules:6", "人物.rules:2"],
            ),
            (
                "人物.rules:3 rules/self-reference-without-previous",
                &["010.md"],
            ),
            ("人物.rules:5 rules/label-unknown", &["010.md"]),
        ],
    );
}

#[test]
fn json_names_the_first_text_file_of_an_undefined_name() {
    let (_temp, root) = project(&[
        ("kotomaki.toml", ""),
        ("010.md", ""),
        ("_kotomaki.rules", "甲 : 乙 :\n"),
    ]);
    let (stdout, code) = check(&root, "json");
    assert_eq!(
        stdout,
        r#"{
  "version": 1,
  "reports": [
    {
      "code": "rules/undefined-name",
      "severity": "error",
      "message": "「乙」という名前の定義がありません。綴りを確かめるか、`乙 : \"…\" :` のような定義を、同じ本文に効く注釈ファイルに書いてください",
      "path": "_kotomaki.rules",
      "range": {
        "start": {
          "offset": 6,
          "line": 1,
          "column": 5
        },
        "end": {
          "offset": 9,
          "line": 1,
          "column": 6
        }
      },
      "related": [
        {
          "path": "010.md",
          "message": "この誤りが起きる最初の本文のファイル"
        }
      ]
    }
  ]
}
"#
    );
    assert_eq!(code, Some(1));
}

#[test]
fn same_problem_is_reported_once_with_the_first_text_file_where_it_occurs() {
    assert_found(
        &[
            (
                "kotomaki.toml",
                "[[edition]]\nname = \"文庫\"\nrules = \"文庫.rules\"\n\
                 [[edition]]\nname = \"四六\"\nrules = \"_kotomaki.rules\"\n\
                 [[edition]]\nname = \"無地\"\n",
            ),
            ("_kotomaki.rules", "甲 : 乙 :\n台詞\n"),
            ("文庫.rules", "丙 : 丁 :\n"),
            ("010_章/_kotomaki.rules", "乙 : \"あ\" :\n"),
            ("010_章/010.md", ""),
            ("020_章/010.md", ""),
            ("020_章/020.md", ""),
            ("020_章/_kotomaki.rules", ""),
            ("030.md", ""),
        ],
        &[
            ("_kotomaki.rules:1 rules/undefined-name", &["020_章/010.md"]),
            ("_kotomaki.rules:2 rules/syntax", &[]),
            ("文庫.rules:1 rules/undefined-name", &["010_章/010.md"]),
        ],
    );
}

#[test]
fn text_files_are_compared_before_editions() {
    let config = "[[edition]]\nname = \"文庫\"\nrules = \"文庫.rules\"\n";
    let root = "甲 : 乙 :\n乙 : \"あ\" :\n";
    let cycle = "乙 : 甲 :\n";
    let edition_first: &[(&str, &[&str])] = &[
        (
            "020_章/_kotomaki.rules:1 rules/reference-cycle",
            &[
                "020_章/_kotomaki.rules:1",
                "_kotomaki.rules:1",
                "020_章/010.md",
            ],
        ),
        (
            "_kotomaki.rules:1 rules/reference-cycle",
            &["_kotomaki.rules:1", "文庫.rules:1", "010_章/010.md"],
        ),
        (
            "文庫.rules:1 rules/reference-cycle",
            &["文庫.rules:1", "_kotomaki.rules:1", "010_章/010.md"],
        ),
    ];
    let files = [
        ("kotomaki.toml", config),
        ("_kotomaki.rules", root),
        ("文庫.rules", cycle),
        ("010_章/010.md", ""),
        ("020_章/010.md", ""),
        ("020_章/_kotomaki.rules", cycle),
    ];
    assert_found(&files, edition_first);

    let without_edition_first: &[(&str, &[&str])] = &[
        (
            "_kotomaki.rules:1 rules/reference-cycle",
            &["_kotomaki.rules:1", "_kotomaki.rules:2", "010.md"],
        ),
        (
            "_kotomaki.rules:2 rules/reference-cycle",
            &["_kotomaki.rules:2", "_kotomaki.rules:1", "010.md"],
        ),
        (
            "文庫.rules:1 rules/reference-cycle",
            &["文庫.rules:1", "_kotomaki.rules:1", "010.md"],
        ),
    ];
    let files = [
        ("kotomaki.toml", config),
        ("_kotomaki.rules", "甲 : 乙 :\n乙 : 甲 :\n"),
        ("文庫.rules", cycle),
        ("010.md", ""),
    ];
    assert_found(&files, without_edition_first);
}

#[test]
fn stopped_inheritance_hides_the_definitions_above() {
    assert_found(
        &[
            ("kotomaki.toml", ""),
            ("_kotomaki.rules", "甲 : \"あ\" :\n"),
            ("010_章/_kotomaki.rules", "乙 : 甲 :\n"),
            ("010_章/010.md", ""),
            ("外伝/_kotomaki.rules", "@no-inherit\n丙 : 甲 :\n"),
            ("外伝/010.md", ""),
        ],
        &[(
            "外伝/_kotomaki.rules:2 rules/undefined-name",
            &["外伝/010.md"],
        )],
    );
}

#[test]
fn files_of_every_edition_and_outside_the_root_are_checked() {
    assert_found(
        &[
            (
                "kotomaki.toml",
                "[[edition]]\nname = \"文庫\"\nrules = \"判型/文庫.rules\"\n\
                 [[edition]]\nname = \"四六\"\nrules = \"../共通/四六.rules\"\n",
            ),
            ("010.md", ""),
            ("判型/文庫.rules", "@include \"../../共通/用語.rules\"\n"),
            ("../共通/用語.rules", "甲 : 乙 :\n"),
            ("../共通/四六.rules", "@no-inherit\n丙\n丁 : 戊 :\n"),
        ],
        &[
            ("../共通/四六.rules:1 rules/no-inherit-ineffective", &[]),
            ("../共通/四六.rules:2 rules/syntax", &[]),
            ("../共通/四六.rules:3 rules/undefined-name", &["010.md"]),
            ("../共通/用語.rules:1 rules/undefined-name", &["010.md"]),
        ],
    );
}

#[test]
fn folder_without_text_files_is_checked_only_for_syntax_and_includes() {
    assert_found(
        &[
            ("kotomaki.toml", ""),
            ("010.md", ""),
            (
                "資料/_kotomaki.rules",
                "甲 : 乙 :\n台詞\n@include \"ない.rules\"\n",
            ),
        ],
        &[
            ("資料/_kotomaki.rules:2 rules/syntax", &[]),
            ("資料/_kotomaki.rules:3 rules/include-missing", &[]),
        ],
    );
}

#[test]
fn unused_files_and_conditions_about_the_text_are_not_reported() {
    let (_temp, root) = project(&[
        ("kotomaki.toml", ""),
        ("010.md", ""),
        (
            "_kotomaki.rules",
            "甲 : \"あ\" anchor=\"ない\" expect=match scope=chapter :\n",
        ),
        ("控え.rules", "台詞\n甲 : 乙 :\n@include \"ない.rules\"\n"),
        ("_下書き/_kotomaki.rules", "台詞\n"),
    ]);
    assert_eq!(check(&root, "text"), (NO_PROBLEMS.to_owned(), Some(0)));
}

#[test]
fn narrowed_target_keeps_the_files_included_for_it() {
    let files = [
        ("kotomaki.toml", ""),
        ("_kotomaki.rules", "@include \"人物.rules\"\n"),
        ("人物.rules", "台詞\n@include \"../共通/用語.rules\"\n"),
        ("../共通/用語.rules", "台詞\n"),
        ("010_章/_kotomaki.rules", "@include \"章.rules\"\n"),
        ("010_章/章.rules", "台詞\n"),
        ("010_章/010.md", ""),
        ("020_章/_kotomaki.rules", "台詞\n@include \"章.rules\"\n"),
        ("020_章/章.rules", "台詞\n"),
        ("020_章/010.md", ""),
    ];
    for target in ["010_章/010.md", "010_章"] {
        assert_found_in(
            target,
            &files,
            &[
                ("../共通/用語.rules:1 rules/syntax", &[]),
                ("010_章/章.rules:1 rules/syntax", &[]),
                ("人物.rules:1 rules/syntax", &[]),
            ],
        );
    }
}

#[test]
fn narrowed_target_keeps_the_files_of_every_edition() {
    assert_found_in(
        "010.md",
        &[
            (
                "kotomaki.toml",
                "[[edition]]\nname = \"文庫\"\nrules = \"文庫.rules\"\n\
                 [[edition]]\nname = \"四六\"\nrules = \"../共通/四六.rules\"\n",
            ),
            ("010.md", ""),
            ("文庫.rules", "台詞\n"),
            ("../共通/四六.rules", "@include \"用語.rules\"\n台詞\n"),
            ("../共通/用語.rules", "台詞\n"),
        ],
        &[
            ("../共通/四六.rules:2 rules/syntax", &[]),
            ("../共通/用語.rules:1 rules/syntax", &[]),
            ("文庫.rules:1 rules/syntax", &[]),
        ],
    );
}

#[test]
fn narrowed_target_drops_the_files_above_stopped_inheritance() {
    let files = [
        ("kotomaki.toml", ""),
        ("_kotomaki.rules", "@include \"人物.rules\"\n"),
        ("人物.rules", "台詞\n"),
        ("010.md", ""),
        (
            "外伝/_kotomaki.rules",
            "@no-inherit\n@include \"../外伝.rules\"\n",
        ),
        ("外伝.rules", "台詞\n"),
        ("外伝/010.md", ""),
    ];
    assert_found_in("外伝/010.md", &files, &[("外伝.rules:1 rules/syntax", &[])]);
    assert_found_in("010.md", &files, &[("人物.rules:1 rules/syntax", &[])]);
}
