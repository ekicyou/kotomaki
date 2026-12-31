# Design Document: rule-matching

## Overview

**Purpose**: 注釈の定義を本文の1つのブロックに当てはめ、情報と指示の付いた領域を返す。領域からは、作った定義と書かれた場所をたどれる。
**Users**: `rule-effects` は領域を受け取って最終的な値を決める。`rule-context` は段落をまたぐ条件を足す。`match-snapshot` と `incremental-engine` は、ブロックごとの結果を使う。
**Impact**: `kotomaki-rules` に、正規化、組み込みの定義の中身、照合の3つのモジュールを足す。読み取り、重ね合わせ、書き出しの動きは変えない。CLI からはまだ呼ばない。

### Goals
- 一致を「最も左で最も長い」ものに決め、部品をどう組み合わせても同じ規則にする。
- 1つのブロックの結果を、ブロック、それを入れているブロック、属する見出し、メタデータ、定義の一覧だけで決める。
- 固定の文字列 1,500 個、正規表現 200 個、参照の組み合わせ 300 個を、2,000 文字の段落に 10ms 以内（本文の全体を1回評価した後）、600KB の本文に 3 秒以内で当てはめる。
- `rule-effects` と `rule-context` が、別々のファイルに処理と組み込みの定義を足せるようにする。

### Non-Goals
- 値がぶつかったときの選び方、指示が使う情報の参照、`body.attr`・`body.word`・禁則の中身、`check` への登録（`rule-effects`）
- 段落をまたぐ条件、引用＋文脈、`start=bunsetsu`、`dialogue` の中身（`rule-context`）
- `fold=variant` の評価、落ちた一致の報告、結果をファイルに書き出す形式

## Boundary Commitments

### This Spec Owns
- 正規化の表、1文字の単位、論理テキストの位置への対応
- 1つのブロックの中の照合と条件の評価、評価の順、未評価の定義の判定
- 領域の型と、定義が自分で書いた属性・引き継いだ属性を領域に結び付ける処理
- 組み込みの定義の文（21 個の名前すべて）と、`sentence_end`・`bracket`・文字クラス9個・`body.block` の中身
- `doc/言巻_注釈ルール文法.md` の、照合の意味と組み込みの定義の説明

### Out of Boundary
- 領域どうしの値の比較とまとめ。同じ範囲の領域も、そのまま返す。
- 2つ以上のブロックを見て決まる結果
- 報告（`Report`）を作ること。未評価の定義と、英数字の条件で落ちた一致は、値として返すだけにする。
- `crates/kotomaki/`、`crates/kotomaki-core/` と、`kotomaki-rules` の既存のモジュール（`lib.rs` のモジュールの宣言を除く）の変更

### Allowed Dependencies
- `kotomaki-core` の `model`（`Document`、`Block`、`LogicalText`、`Metadata`）と `report::ProjectPath`
- `kotomaki-rules` の `model`、`overlay`、`syntax::parse_file`。照合は `overlay` の結果を読むだけで、名前の解決と継承をやり直さない。
- 外部の crate：`aho-corasick`、`regex-automata`、`regex-syntax`、`unicode-normalization`
- モジュールの依存の向きは `model → syntax → overlay → normalize → builtin → matching` とする。右から左だけを参照する。

### Revalidation Triggers
- `matching` の公開の型（`BlockMatches`、`Region`、`Attribute`、`Unevaluated`）の変更：`rule-effects`、`rule-context`、`match-snapshot`、`incremental-engine`
- `builtin::Native` の引数と返り値の変更：`rule-effects`、`rule-context`
- 1つのブロックの結果を決める入力が増えること：`incremental-engine`
- `Definition::references` の並び、`Entry` と `Target` の意味、論理テキストの作り方の変更：この spec の照合を確かめ直す
- 正規化の表か、正規表現の大きさの数え方の変更：利用者の注釈の結果が変わる

## Architecture

### Existing Architecture Analysis
- `RuleSet::definitions` は、本文のファイルに効く `DefinitionList` を返す。同じ継承の列には同じ `Arc` が返る。照合の準備は、この `Arc` ごとに1回にする。
- `Entry::references` は `Definition::references` と同じ順に並ぶ。この順は「マッチの部品 → 条件の値 → 引き継ぎ」である。パターンを変換するときに同じ順でたどり、参照と指す先を結ぶ。
- `DefinitionList::order` には、定義し直される前の定義と、文の区切りによる見えない依存が入っていない。評価の順は、この spec で作り直す。
- 組み込みの層を渡すと、そこにない組み込みの名前の自己参照がエラーになる。`overlay` は直さず、21 個すべてを組み込みの定義に書いて避ける。

### Architecture Pattern & Boundary Map

準備と評価を分ける。`Matcher::new` が定義の一覧を照合の形に変え、`Matcher::match_block` が1つのブロックを評価する。

```mermaid
graph TB
    List[overlay DefinitionList] --> Plan[matching plan]
    subgraph Builtin
        RulesText[rules files] --> RuleFile[rule_file]
        Native[native functions]
    end
    RuleFile --> List
    Plan --> Compile[matching pattern literals regex]
    Compile --> Matcher[matching Matcher]
    Doc[core Document] --> Units[normalize UnitText]
    Units --> Eval[matching evaluate]
    Matcher --> Eval
    Native --> Eval
    Eval --> Search[matching search]
    Eval --> Cond[matching conditions]
    Eval --> Matches[BlockMatches]
    Matches --> Effects[rule effects]
    Matches --> Context[rule context]
```

**Architecture Integration**:
- **選んだ形**：固定の文字列は `aho-corasick`、正規表現は `regex-automata` で部品の一致を集め、並び・選択・繰り返し・参照は、位置の集合を使う1つの処理でつなぐ。
- **位置の単位**：照合の内側では、ブロックの頭から数えた「1文字」の番号を位置に使う。文字の途中に範囲が来ることがなく、`length` と `any{0,N}` も同じ数で計算できる。結果を返すときに、論理テキストのバイトの位置に戻す。
- **守る規約**：`//!` と `pub` の項目の1行目は日本語で書く。コードとテストの名前に spec の番号を書かない。`unsafe` は使わない。

### Technology Stack

| 種類 | 選んだもの | 使い道 | 補足 |
|---|---|---|---|
| 言語 | Rust edition 2024 | 全体 | 新しい crate は作らない |
| 固定の文字列 | `aho-corasick` 1（`default-features = false`、`std`・`perf-literal`） | すべての定義の文字列を、流れごとに1回の走査で探す | 新規。`MatchKind::Standard` の重なりを許す探索を使う。`Unlicense OR MIT` |
| 正規表現 | `regex-automata` 0.4.19（`default-features = false`、`std`・`syntax`・`hybrid`・`nfa-thompson`） | 一致しうる始まりと終わりをすべて得る | 新規。`MatchKind::All` を使う。`MIT OR Apache-2.0` |
| 正規表現の構文木 | `regex-syntax` 0.8（既存） | 文字クラスを正規化して `Hir` を作る | 機能は今のまま |
| 文字の合成 | `unicode-normalization` 0.1.26（既存） | 濁点の合成と、結合文字の判定 | `char::compose`、`char::is_combining_mark` |

## File Structure Plan

### Directory Structure
```
crates/kotomaki-rules/
├── src/
│   ├── normalize/
│   │   ├── mod.rs          # 1文字ごとの正規化の表、fold=case・kana の変換
│   │   ├── units.rs        # UnitText：論理テキストを1文字の並びに分け、バイトの位置と対応させる
│   │   └── stream.rs       # 照合に渡す文字列（1文字の符号化、語末の長音をまとめた形）と、位置の対応
│   ├── builtin/
│   │   ├── mod.rs          # rule_file()、Native の型、名前から Rust の処理を引く入口
│   │   ├── matching.rules  # この spec の12個の定義
│   │   ├── bracket.rs      # 括弧の組を求める処理と body.block
│   │   ├── effects.rules   # rule-effects の8個。今は仮の中身だけ
│   │   ├── effects.rs      # rule-effects の Native。今は何も返さない
│   │   ├── context.rules   # rule-context の1個（dialogue）。今は仮の中身だけ
│   │   └── context.rs      # rule-context の Native。今は何も返さない
│   └── matching/
│       ├── mod.rs          # Matcher、match_document、公開の型の再公開
│       ├── region.rs       # BlockMatches、Region、LabelledPart、BoundaryDrop
│       ├── plan.rs         # 評価の順、未評価の定義と原因
│       ├── pattern.rs      # 構文木から照合の木（Node）への変換
│       ├── literals.rs     # 固定の文字列の索引と走査
│       ├── regex.rs        # 文字クラスの正規化、大きさの上限、始まりと終わりの走査
│       ├── positions.rs    # PositionSet（位置の集合）と、文字クラスの連なりの計算
│       ├── search.rs       # 始まりの候補、終わりの集合、ラベルの分け方、範囲の重なる領域
│       ├── conditions.rs   # 位置・長さ・段落と文の条件
│       ├── sentences.rs    # 文の区切り
│       ├── place.rs        # block・level・anchor・meta の条件
│       ├── attributes.rs   # 引き継ぎを含む属性の一覧と、属性の条件
│       ├── evaluate.rs     # 1つのブロックの評価（始める、定義を順に評価する、結果にまとめる）
│       └── testing.rs      # 単体テストが使う、定義の一覧と文書を作る関数（cfg(test)）
└── tests/
    └── matching/
        ├── main.rs         # テストの入口と、共通の準備
        ├── golden.rs       # ゴールデンテスト
        ├── golden/         # technical と novel の .md・.rules・.snap
        ├── oracle.rs       # 無作為の本文と定義で、すべての候補を調べた答えと比べる
        └── speed.rs        # 手で動かす計測（#[ignore]）
```

### Modified Files
- `crates/kotomaki-rules/src/lib.rs` — `pub mod builtin;`、`pub mod matching;`、`mod normalize;` を足す。
- `crates/kotomaki-rules/Cargo.toml`、`Cargo.lock` — `aho-corasick` と `regex-automata` を足す。
- `doc/言巻_注釈ルール文法.md` — 「仕様書の変更」の節のとおりに直す。

### 次のウェーブの2つの spec が触るファイル

| ファイル | `rule-effects` | `rule-context` |
|---|---|---|
| `src/builtin/effects.rules`、`src/builtin/effects.rs` | 中身を書く | 触らない |
| `src/builtin/context.rules`、`src/builtin/context.rs` | 触らない | 中身を書く |
| `src/effects/`（新規） | 作る | 触らない |
| `src/context/`（新規） | 触らない | 作る |
| `src/matching/` の `mod.rs`・`plan.rs`・`pattern.rs`・`conditions.rs`・`evaluate.rs` | 触らない | 条件と引用＋文脈の評価を足す |
| `tests/matching/golden/*.snap` | 中身を書いて領域が増えたら、書き直す | 中身を書いて領域が増えたら、書き直す |
| `src/lib.rs` | 1行足す | 1行足す |
| `src/codes.rs` | 報告の種別を足す | 報告の種別を足す見込み |
| `doc/言巻_注釈ルール文法.md` | 受け持つ節を直す | 受け持つ節を直す |

`src/builtin/mod.rs` は、どちらも触らない。2つの spec のファイルを、この spec で先につないでおくためである。両方が触るコードは、`lib.rs` と `codes.rs` に行を足す所だけになる。`.snap` は手で直さず、`KOTOMAKI_UPDATE_GOLDEN` で書き直す。どれも、後から `main` に入る側が合わせる。

## System Flows

### 1つのブロックの評価

```mermaid
flowchart TB
    A[ブロックを1文字の並びに分ける] --> B[固定の文字列をまとめて探す]
    B --> C{評価の順に次の定義}
    C --> D[block level anchor meta を調べる]
    D -->|満たさない| C
    D --> E{定義の種類}
    E -->|文字クラス| F[位置の集合を作る]
    E -->|Rust の処理| G[処理が返した範囲を使う]
    E -->|参照1つだけ| H[参照先の領域を絞る]
    E -->|そのほか| I[始まりの候補を求め 左から最も長い一致を採る]
    H --> J[残りの条件を調べる]
    I --> J
    J --> K[英数字の前後を調べる]
    K --> C
    F --> C
    G --> C
    C -->|終わり| L[領域を並べて返す]
```

- `block`・`level`・`anchor`・`meta` は、ブロックの中のどの一致でも同じ結果になる。先に調べ、満たさなければ照合を省く。
- 条件で落ちた一致も本文を使ったことにする。次の一致は、落ちた一致の終わりから探す（5.12）。
- 英数字の前後は最後に調べる。ここで落ちた一致だけを、落ちた一致の一覧に入れる（9.14）。

## 照合の決まり

### 1文字の単位と正規化

論理テキストを、先頭から次の規則で「1文字」に分ける。

1. 1つの文字と、続く結合文字（一般カテゴリが Mark の文字。異体字セレクタを含む）を1文字とする。
2. 半角カナの後ろに半角の `ﾞ`・`ﾟ` があり、合成した文字があるときは、その2つを1文字とする。

1文字の先頭の文字を、次の表で置き換える。結合文字の先頭が U+3099 か U+309A で、合成した文字があるときは、合成して1つの文字にする。

| 元の文字 | 置き換えた後 |
|---|---|
| `０`〜`９`、`Ａ`〜`Ｚ`、`ａ`〜`ｚ` | 半角の英数字 |
| 半角カナ（U+FF66〜U+FF9D。`ｰ` を含む） | 全角カナ（`ー` を含む） |
| そのほか | そのまま |

- `fold=case` は `A`〜`Z` を `a`〜`z` にする。`fold=kana` は U+30A1〜U+30F6 と `ヽ`・`ヾ` をひらがなにする。対応するひらがなが1文字でない `ヷ` などは変えない。
- 合成した文字がない `ｱﾞ` の `ﾞ` と、単独の `ﾞ` は、それだけで1文字とし、ほかの文字と同じとみなさない。
- 合成できない結合文字の付いた文字は「印付きの文字」と呼ぶ。同じ結合文字の並びを持つものどうしだけが等しい。`葛` と `葛󠄀` は違う文字になる。

### 照合に渡す文字列

使われている `fold` の組み合わせごとに、正規化した文字列（流れ）を作る。`case` と `kana` の有無で多くて4つ、`long-vowel` を使う定義があればその分を足す。

- 印のない1文字は、正規化した文字1つで表す。
- 印付きの文字のうち、定義の文字列か正規表現に現れるものには、`Matcher::new` のときに面16の私用領域から1つずつ番号を割り当て、その文字1つで表す。
- 定義に現れない印付きの文字は、U+10FFFF と先頭の文字の2つで表す。
- 本文に面16の文字があるときは、印付きの文字と同じ扱いにする。割り当てた番号とぶつからない。

この表し方では、定義に書いた印付きの文字がいつも1つの文字になる。`葛󠄀+` の繰り返しも、`regex-syntax` の普通の文字として読める。正規表現の文字クラスの外では、構文木にする前の文字列を置き換える。文字クラスの中は、元の文字列の構文木をもとに変える（「正規表現」の節）。`.` や `\d` のような正規表現の記号の後ろにある結合文字は、記号とまとめない。

**語末の長音**（3.4）：`fold=long-vowel` の固定の文字列は、そのままの形と、文字列の中のカタカナの並びごとに終わりの `ー` を1つ取った形の両方で探す。`サーバー管理` は `サーバ管理` にも一致する。前にカタカナのない `ー` は取らない。後者は、カタカナの並びの終わりの `ー` を1つだけ前の文字にまとめた流れの上で探す。元の文字列が `ー` で終わっていたときは、一致の終わりの次がカタカナか `ー` でないことを確かめる。このため `サーバー` は `サーバン` の `サーバ` に一致しない。`fold=kana` も書いてあるときは、カタカナの代わりに、ひらがなとカタカナの並びで判定する。ただし、カタカナの後ろにひらがなが来た所でも並びを区切る。`サーバー` は `サーバの` の `サーバ` に一致し、`さーばの` の `さーば` には一致しない。

### 正規表現

`regex_scope` が確かめた構文木（`Ast`）を、流れの文字に合わせた `Hir` に変える。文字クラスは、次の2つに分けて正規化する。

| 項目 | 印のない文字 | 印付きの文字 |
|---|---|---|
| 文字、範囲（`あ`、`Ａ-Ｚ`） | 1文字ずつ正規化した集合 | 一致しない。同じ印付きの文字を書いたときだけ一致する |
| 種類（`\p{Han}`、`\d`、`\s`、`\w`） | 1文字ずつ正規化した集合 | 先頭の文字で判定する |
| `.` | すべて | すべて |
| 否定（`[^…]`、`\P{…}`、`\D`） | 正規化した集合の補集合 | 否定する前の判定を逆にする |

- 範囲は、書いた両端のあいだの文字を1文字ずつ正規化した集合とする。端の文字だけを置き換えない。文字クラスの中の文字か範囲の後ろに、結合文字か半角の濁点が続くときは、範囲の端の文字と合わせた1文字（合成した文字か印付きの文字）を集合に足し、端の文字も集合に残す。`[ｱ-ﾊﾟ]` は `ア`〜`ハ` と `パ`、`[一-葛󠄀]` は `一`〜`葛` と `葛󠄀` になる。範囲でない `[葛󠄀]` は `葛󠄀` だけになる。
- 否定は、正規化した後に取る。`[^Ａ]` は `A` に一致しない。
- `.` と否定は、強制改行と U+FFFC にも一致する（2.10）。そのほかの文字、範囲、種類（`\p{So}` など）は、U+FFFC に一致させない。固定の文字列に U+FFFC が書いてあるときは、その文字列をどこにも一致させない。
- 終わりの集合は、始まりの位置に固定した前向きの走査（`try_search_overlapping_fwd`）で得る。始まりの候補は、逆向きに作ったオートマトンで段落を1回走査して得る（`try_search_overlapping_rev`）。始まりか終わりが1文字の途中（U+10FFFF と次の文字のあいだ）に当たるものは捨てる。

**大きさの上限**（10.10）：正規表現の繰り返しを書き並べた形に開き、文字と文字クラスを1つずつ数える。`{n,m}` は m 倍、`{n,}`・`+`・`*` は n（0 なら 1）倍、選択は枝の合計とする。1,000 を超えるものは未評価にする。`a{1,1000}` は 1,000 なので評価し、`(a{1,1000}){1,1000}` は評価しない。この数は構文木だけから計算し、メモリの量やポインタの大きさを見ないので、環境によって変わらない。オートマトンを作るときの上限は設けず、この数だけで決める。

### 部品の組み合わせ

パターンを次の木に変える。余分な括弧（1つの部品だけを囲み、繰り返しのないもの）は外す。

```rust
enum Node {
    /// 固定の文字列か参照だけの選択。始まりと終わりの組の一覧で扱う。枝が1つのときも使う。
    Spans(Vec<Leaf>),
    Regex(RegexId),
    /// 組み込みの文字クラスと、その繰り返し。
    Class { class: EntryId, repeat: Repeat },
    Sequence(Vec<Node>),
    Choice(Vec<Node>),
    /// 回数は `model::Repeat` で持つ。中に `Repeat` か `Regex` があれば `nested` が真になる。
    Repeat { node: Box<Node>, repeat: Repeat, nested: bool },
    Labelled { label: Name, node: Box<Node> },
}
enum Leaf { Text(TextId), Reference(ReferenceId) }
```

評価は2段で行う。

1. **始まりの候補**：後ろの部品から逆にたどり、全体の一致の始まりになりうる位置の集合を求める。位置の集合は `PositionSet`（ビットの並び）で表す。正規表現と、グループの入れ子の繰り返しでは、余分な位置が入ってもよい。余分な位置は次の段で落ちる。
2. **最も長い終わり**：候補を左から順に取り、その位置から一致しうる終わりをすべて求める。最も後ろのものを一致の終わりとする。終わりがなければ次の候補に進む。

- 前向きの段では、終わりの位置を昇順の並び（`Vec<u32>`）で持つ。一致の長さに比例する時間で済み、すべての文字に領域を作る定義でも、段落の長さの2乗にならない。試作でこの違いを測った（`research.md` 10.3）。
- 1つの部品も一致しえない定義は、候補を求める前に飛ばす。出現の数、領域の数、集合が空かだけを見る。
- 繰り返しは、新しい位置が増えなくなるか、集合が空になるか、最大の回数になったら止める。空の範囲に一致しうる部品の繰り返しでは、最小の回数を 0 とみなす。
- 中に繰り返しか正規表現を含む繰り返し（`nested`）では、段落の後ろの位置から順に、始まりごとの終わりの集合（`search.rs` の `Ends`）を求めて覚える。`Ends` は、始まりから最も後ろの終わりまでのビットだけを持つ。上限のない繰り返しでは、集合にもう入っている位置の先を足し直さない。試作では、覚えないと入れ子が1段増えるごとに計算が約2倍になり、括弧の上限の 250 段では終わらない。覚えると、124 段の入れ子と 2,000 文字で約 2 秒になった（11.4）。後ろから順に求めるのは、段落の長さだけ深い再帰を避けるためである。
- `(/a+/){1000,1000}` は、`a` が 2,000 個続く本文でも約 80ms で終わる。終わるが遅いのは、上限いっぱいの正規表現（`\w{1,1000}`）、条件の値に書いた回数の大きい繰り返し、ラベルを付けた最小の回数の大きい繰り返し、本文のほとんどを占める1つの引用の中の見出しを指す `anchor` である。速くする処理は作らず、文法の文書の「残る制約」に書く。

**参照1つだけの定義**（2.11）：余分な括弧を外したマッチが、繰り返しのない参照1つなら、上の2段を使わない。参照先の領域を属性の条件で絞り、すべてを一致とする。ラベルは付いていてもよい。

**ラベルの分け方**（4.12）：ラベルのある定義だけで求める。一致の始まりと終わりを決めた後、前の部品から順に、残りの部品が一致の終わりに届くもののうち最も長い終わりを選ぶ。選択では、選んだ範囲に一致する最初の枝を採る。

**範囲の等しい領域**：一致の全体を1つの参照だけで覆う分け方を、すべての枝から集める。並びでは、ほかの部品が空の範囲に一致できるときに成り立つ。次の3つで使う。

- 英数字の前後を確かめ直さない一致の判定（3.8）。この判定だけは、繰り返しの付いた参照が1回だけ一致した分け方を数えない
- 属性の条件で見る、部品の領域（4.7）
- 空の範囲の一致を採るかの判定（2.8）。文字のある段落には空の領域がないので、採られるのは、文字のないブロックの `body.block` と、それを参照する一致だけになる

選択の枝を書いた順で結果が変わらないように、選ばれなかった枝の領域も含める。

### 条件

| 条件 | 満たす一致 |
|---|---|
| `in` | 値の範囲 `[a,b)` のどれかで `a ≤ 始まり` かつ `終わり ≤ b` |
| `has` | 値の範囲のどれかで `始まり ≤ a` かつ `b ≤ 終わり` |
| `before` | `終わり ≤ a` の値の範囲がある |
| `after` | `b ≤ 始まり` の値の範囲がある |
| `not-preceded-by` | `b = 始まり` の値の範囲がない |
| `not-followed-by` | `a = 終わり` の値の範囲がない |
| `length` | 1文字の数が範囲の中にある |
| `start=paragraph`・`start=sentence` | 段落・文の中で、一致より前にあるのが空白だけである |
| `end=paragraph` | 段落の中で、一致より後ろにあるのが空白だけである |
| `end=sentence` | 文の中で一致より後ろにあるのが空白だけか、一致の終わりが、文を区切る `sentence_end` の並びの直前である |

- `not-in` などの否定は、対応する条件の結果を逆にする。
- 値の範囲は、参照なら属性の条件で絞った領域である。その場の部品なら、一致しうる空でない範囲のすべてから、英数字の前後の条件で落ちるものを除いたものである。
- 値の範囲を1つずつ並べず、始まりごとの最も近い終わりと最も遠い終わり、始まりの集合、終わりの集合に要約する。上の6つはこの要約だけで判定できる。要約は、定義の一致が1つ以上あるときに、条件ごとに1回だけ作る。
- 空白は、組み込みの `space` の範囲（半角と全角の空白、タブ、強制改行）に固定する。`space` を定義し直しても変わらない。
- `body.block` の一致は、字下げのある段落でも先頭から始まる。前にある文字が空白だけかで判定するので、`start=paragraph` を満たす。

**英数字の前後**（3.8）：一致の1文字がすべて `alnum` の範囲（印のない `A`〜`Z`・`a`〜`z`・`0`〜`9`）で、直前か直後の1文字も同じ範囲なら落とす。`boundary=none` があるか、繰り返しの付いていない参照の、範囲の等しい領域があれば確かめない。`digit{1,}` は、`A1` の `1` でも確かめて落とす。

**文の区切り**：有効な `sentence_end` の領域のうち、有効な `bracket` の領域に含まれないものを位置の順に並べる。重なるものと続くものを1つの並びにまとめ、並びの終わりで段落を区切る。無効にした `sentence_end` と `bracket` は、領域がないものとして扱う。

**ブロックの条件**：`block`・`level`・`anchor` は、ブロック自身と、入れているブロックを順に調べる。

- `anchor` は、見出しと図の固定ID、段落に書いたアンカーを見る。さらに、それぞれのブロックが属する見出しの固定ID も見る。最上位では `Document::context` の見出しのうち同じファイルのもの、入れ子の中では同じブロックに直接入っている前の見出しを使う。どちらも、同じか上のレベルの見出しが来た所で範囲が終わる。
- `meta` は、文字列、真偽値（`true`・`false`）、整数（10進）を比べる。小数と、値のない項目は、`[名前="値"]` を満たさない。`[名前]` は満たす。
- **ブロックを指す定義**では、選んだブロック自身の種類、レベル、固定ID だけを調べる（7.8）。ブロックを指す定義は、組み込みの `body.block` と、マッチがブロックを指す定義への参照1つだけの定義である。`body.block` を定義し直した定義も、`章の見出し : body.block block=heading` を参照した定義も含まれる。

### 評価の順と未評価の定義

有効な定義から、マッチと条件の参照をたどって、評価する定義を集める。引き継ぎだけで使う定義は集めない。`start=sentence` か `end=sentence` を使う定義には、有効な `sentence_end` と `bracket` への依存を足す。参照される側から順に並べ、同時に並べられるものは一覧の番号の順にする。

次の順で未評価の定義を決める。

1. 並べ終わらずに残った定義は、文の区切りの循環に入るか、そこに依存している（`Cause::SentenceCycle`）。`origin` は、循環に入る定義では自分、依存するだけの定義では、たどれる循環の中で一覧の番号が最も小さい定義とする。`rule-language` が見つけた循環は、評価できない印が付いているので、ここには来ない。
2. 定義そのものに原因があるもの（`Cause` の残りの種類）。
3. 並べた順に、未評価の定義を参照するもの。最初に見つかった参照先の `origin` と `causes` を受け継ぐ。

- `rule-language` が `evaluable` を偽にした定義は、評価も一覧への追加もしない。誤りは `rule-language` が報告している。文の区切りを使う定義が、評価できない `sentence_end` か `bracket` に依存するときは、`Cause::InvalidDefinition` とする。
- 一覧に入れるのは、有効な定義だけである。定義し直される前の定義は `origin` でたどれる。仮の中身のままの組み込みの定義は、一覧に入れない。

## Requirements Traceability

| Requirement | 内容 | 担当 | 確かめるもの |
|---|---|---|---|
| 1.1, 1.2, 1.3, 1.4, 1.5 | 同じとみなす文字と区別する文字 | normalize | 表のすべての行のテスト |
| 1.6 | `fold` がなければ区別 | normalize, stream | 流れごとのテスト |
| 1.7 | 本文、文字列、正規表現に同じ規則 | stream, regex, literals | 文字クラスの表のテスト |
| 1.8 | 結合文字を合わせて1文字 | units, stream | `葛󠄀`、`e`＋U+0301 |
| 1.9 | 元の位置で返す | units, evaluate | `Region::range` |
| 1.10 | 論理テキスト、属性、名前を変えない | units, attributes, place | 引数はすべて参照で受け取る |
| 1.11 | 生成する文字を対象にしない | units | 入力は `LogicalText::as_str` だけ |
| 2.1 | 固定の文字列 | literals | 単体テスト |
| 2.2 | 正規表現の評価と上限 | regex, plan | `Cause::RegexTooLarge` |
| 2.3, 2.4, 2.7 | 最も左で最も長い一致 | search | 無作為のテスト |
| 2.5 | 次の一致は終わりから | evaluate | 無作為のテスト |
| 2.6 | 違う定義の重なり | literals, evaluate | `岡本` と `岡本太郎` |
| 2.8 | 空の範囲 | search, evaluate | 範囲の等しい領域で判定 |
| 2.9 | 段落とインライン記法 | units | ブロックごとの評価 |
| 2.10 | 強制改行と U+FFFC | regex, literals, builtin | 文字クラスの表 |
| 2.11 | 参照1つだけの定義 | evaluate | 入れ子の括弧 |
| 3.1, 3.2, 3.3 | `case`・`kana`・組み合わせ | normalize, stream | 流れごとのテスト |
| 3.4 | 語末の長音 | stream, literals | `サーバー`・`サーバン`・`サバ` |
| 3.5, 3.6 | `fold=variant` | plan, 仕様書 | `Cause::Condition` |
| 3.7 | `fold` の効く範囲 | pattern | 参照には渡さない |
| 3.8, 3.9 | 英数字の前後 | conditions, search | `MAIL`、`digit{2,2}`、`A1` と `A12` の `digit{1,}` |
| 3.10 | 文字クラスは前後を見ない | builtin | `matching.rules` の `boundary=none` |
| 4.1 | 参照先の領域に一致 | search | `Leaf::Reference` |
| 4.2 | 依存の順 | plan | 行を入れ替えたテスト |
| 4.3, 4.4, 4.5 | 1つ前の定義、無効な定義 | plan, evaluate | `Target` ごとのテスト |
| 4.6, 4.7, 4.8, 4.9 | 属性の条件 | attributes, search | `人物[分類="敵"]` |
| 4.10 | 近接 | search | `any{0,N}` |
| 4.11, 4.12, 4.13 | ラベル | search | `LabelledPart` |
| 5.1, 5.2, 5.3, 5.4, 5.5, 5.6, 5.7 | 位置の条件 | conditions | 条件の表のテスト |
| 5.8, 5.9 | 値の範囲 | conditions, search | 要約と、範囲を並べた答えの比較 |
| 5.10 | 長さ | conditions | 1文字の数 |
| 5.11 | すべてを満たす | evaluate | 条件を並べ替えたテスト |
| 5.12 | 探し直さない | evaluate | `kanji{1,} length=2..4` |
| 6.1, 6.2, 6.3, 6.4 | 段落と文の端 | conditions | 条件の表のテスト |
| 6.5, 6.6, 6.7, 6.8, 6.9 | 文の区切りと空白 | sentences, conditions | `！？`、括弧の中、字下げ |
| 6.10 | 定義し直しに従う | plan, sentences | 有効な定義を使う |
| 6.11 | 循環 | plan | `Cause::SentenceCycle` |
| 7.1, 7.2 | `block`・`level` | place | 入れ子のブロック |
| 7.3 | `anchor` の範囲 | place | 見出しの範囲 |
| 7.4, 7.5, 7.6 | `meta` | place | 値の種類ごと |
| 7.7, 7.8, 7.9 | `body.block` | builtin, place, evaluate | 場面転換、引用 |
| 8.1, 8.7 | `sentence_end`、文字クラス | builtin | `matching.rules` |
| 8.2, 8.3, 8.4, 8.5, 8.6 | `bracket` | builtin bracket | 15 組、入れ子、交差 |
| 8.8 | 文字クラスの表 | builtin, 仕様書 | 表の端の文字 |
| 8.9 | 定義し直せる | builtin | `RuleSet::load` に渡す |
| 8.10 | 誤りがない | builtin | `rule_file` のテスト |
| 8.11 | 中身のない名前 | builtin, plan | 仮の中身、`Cause::BuiltinWithoutBody` |
| 9.1 | 文書全体の入口 | matching mod | `match_document` |
| 9.2, 9.3, 9.4 | 領域と出どころ | region | `Region::entry`、`Document::locate`、`Document::source_range` |
| 9.5, 9.6, 9.7, 9.8, 9.9, 9.10 | 属性 | attributes | `Matcher::attributes` |
| 9.11, 9.12 | まとめない、並び順 | evaluate | 並び順のテスト |
| 9.13 | 文字クラスを一覧に入れない | evaluate | `BlockMatches::regions` |
| 9.14 | 落ちた一致 | conditions, evaluate | `BlockMatches::boundary_drops` |
| 10.1, 10.2, 10.3, 10.4, 10.5, 10.6, 10.9 | 未評価 | plan | `Matcher::unevaluated` |
| 10.7 | `group`・`expect` | plan, evaluate | 絞らずに評価する |
| 10.8 | 後から足せる | evaluate, plan | 「足す場所」の節 |
| 10.10 | 大きさの上限 | regex | 境の値のテスト |
| 11.1, 11.2, 11.3 | 決定性、ブロックの単位 | evaluate, matching mod | 1つずつと全体の比較 |
| 11.4 | 必ず終わる | search, regex | 入れ子 250 段のテスト |
| 11.5, 11.6, 11.7, 11.8, 11.9 | 速さと計測 | tests speed | 「速さ」の節 |
| 12.1, 12.2, 12.3, 12.4 | 仕様書 | 仕様書の変更 | `spec_examples.rs` |
| 12.5 | ゴールデン | tests golden | 技術文書と小説 |
| 12.6 | 無作為のテスト | tests oracle | すべての候補との比較 |

## Components and Interfaces

| Component | 層 | 役割 | Req | 主な依存 |
|---|---|---|---|---|
| normalize | 正規化 | 1文字の並びと、照合に渡す文字列を作る | 1.1–1.11, 3.1–3.4 | `unicode-normalization` (P0) |
| builtin | 組み込みの定義 | 21 個の定義の文と、Rust で評価する処理 | 8.1–8.11, 3.10 | `parse_file` (P0), normalize (P0) |
| plan | 照合の準備 | 評価の順と未評価の定義 | 4.2, 6.11, 10.1–10.9 | `DefinitionList` (P0) |
| pattern・literals・regex | 照合の準備 | 構文木を照合の形にする | 2.1, 2.2, 10.10 | `aho-corasick` (P0), `regex-automata` (P0) |
| search・positions | 照合 | 一致の範囲と、部品の範囲を決める | 2.3–2.8, 4.10–4.13 | pattern (P0) |
| conditions・sentences・place | 照合 | 条件で絞る | 5.1–7.9 | search (P0), `Document` (P0) |
| attributes | 照合 | 属性の一覧と属性の条件 | 4.6–4.9, 9.5–9.10 | `DefinitionList` (P0) |
| evaluate・region・matching mod | 照合 | 1つのブロックと文書の評価、公開の型 | 9.1–9.14, 11.1–11.4 | 上のすべて (P0) |

### 正規化の層

#### normalize

```rust
/// 同じとみなす文字の違い。`long-vowel` は固定の文字列だけに効くので、流れを作るときに別に渡す。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(crate) struct Folds { pub case: bool, pub kana: bool }

/// 論理テキストを1文字ごとに分けたもの。
pub(crate) struct UnitText<'a> { /* 元の文字列、1文字ごとの始まりのバイト、正規化した先頭の文字、結合文字 */ }

impl<'a> UnitText<'a> {
    pub fn new(text: &'a str) -> Self;
    /// 1文字の数。
    pub fn len(&self) -> usize;
    /// 1文字の範囲に対応するバイトの範囲。
    pub fn span(&self, range: Range<u32>) -> TextSpan;
    /// バイトの範囲を含む最も狭い、1文字の範囲。
    pub fn cover(&self, span: TextSpan) -> Range<u32>;
    /// 結合文字のない1文字なら、正規化した文字。
    pub fn plain(&self, at: usize) -> Option<char>;
}
```

- 不変条件：1文字ごとのバイトの範囲は、文字列の全体をすき間なく覆う。
- `Stream` は、流れの文字列と、流れのバイトの位置から1文字の番号を引く表を持つ。1文字の境でない位置では `None` を返す。

### 組み込みの定義の層

#### builtin

```rust
/// 組み込みの定義を読んだ結果。`RuleSet::load` の `builtin` に渡す。
pub fn rule_file() -> RuleFile;

/// Rust で評価する組み込みの定義の処理。空の範囲を返せるのは、文字のないブロックだけである。
pub(crate) type Native = fn(&Document, BlockRef, &UnitText<'_>) -> Vec<NativeMatch>;

/// Rust の処理が見つけた範囲と、その範囲だけに付く情報。
pub(crate) struct NativeMatch {
    pub range: TextSpan,
    pub info: Vec<(AttributeName, String)>,
}

/// 名前に対応する処理。`effects::native` と `context::native` も引く。
pub(crate) fn native(name: &str) -> Option<Native>;

/// Rust で評価する定義と、まだ中身のない定義に書く、何にも一致しない仮の正規表現。
pub(crate) const PLACEHOLDER: &str = r"[^\s\S]";
```

- `rule_file` は、3つの `.rules` を `include_str!` で取り込み、つなげて `parse_file` で読む。
- 組み込みの層にあり、マッチが `PLACEHOLDER` だけの定義は、`native` に処理があればそれで評価する。なければ「中身のない名前」として扱う。`rule-effects` が `effects.rules` の行を普通のマッチに書き換えると、ほかを直さずに評価されるようになる。
- 利用者の層に同じ正規表現を書いても、特別な扱いはしない。
- `Native` の範囲が1文字の途中に当たるときは、評価の側が `UnitText::cover` で広げる。
- `Native` で評価する定義では、`block`・`level`・`anchor`・`meta` のほかの条件を調べない。

`matching.rules` の中身は次のとおりとする。`bracket` と `body.block` は `bracket.rs` の処理で評価する。

```text
sentence_end : "。" | "！" | "？" :
bracket : /[^\s\S]/ boundary=none :
kanji : /\p{Han}/ boundary=none :
hiragana : /\p{Hiragana}/ boundary=none :
katakana : /[\p{Katakana}ー]/ boundary=none :
alpha : /[A-Za-z]/ boundary=none :
digit : /[0-9]/ boundary=none :
alnum : /[0-9A-Za-z]/ boundary=none :
punct : /[\p{P}～]/ boundary=none :
space : " " | "　" | "\t" | "\n" boundary=none :
any : /./ boundary=none :
body.block : /[^\s\S]/ boundary=none :
```

- 組み込みの層の文字クラス9個は、`Matcher::new` のときに1文字の集合に変え、ブロックごとに `PositionSet` を1つ作る。1文字ごとの `Region` は、ラベルの部品として返すときだけ作る。
- 利用者が文字クラスを定義し直したときは、普通の定義として評価し、領域を結果の一覧に入れる。
- `bracket` は、開きの括弧を積み、閉じの括弧が来たら、積んだ中で最も後ろの同じ組の開きと結ぶ。そのあいだに積まれた開きは捨てる。同じ組の開きがない閉じは読み飛ばす。組ごとに積んである数を持ち、段落の長さに比例する時間で終える。

### 照合の層

#### 公開する型と入口（matching mod、region、plan）

```rust
/// 1つの定義の一覧から作った、照合の準備。
pub struct Matcher { /* 定義の一覧、評価の順、変換した定義、正規表現の作業領域 */ }

impl Matcher {
    pub fn new(list: Arc<DefinitionList>) -> Self;
    /// もとの定義の一覧。`Region::entry` は、この `entries` の番号である。
    pub fn list(&self) -> &Arc<DefinitionList>;
    /// 未評価の定義。一覧の番号の順。
    pub fn unevaluated(&self) -> &[Unevaluated];
    /// 1つのブロックを評価する。文書全体を評価したときの、そのブロックの結果と等しい。
    pub fn match_block(&self, document: &Document, at: BlockRef) -> BlockMatches;
    /// 領域に付く情報と指示。範囲を持たないラベルの属性は含まない。
    pub fn attributes<'a>(&'a self, region: &'a Region) -> impl Iterator<Item = Attribute<'a>>;
}

/// 文書全体を評価する。`lists` は、本文のファイルの順に、そのファイルに効く一覧を並べる。
pub fn match_document(document: &Document, lists: &[Arc<DefinitionList>]) -> DocumentMatches;

/// 文書全体の結果。
pub struct DocumentMatches {
    /// ファイルごとの照合の準備。同じ一覧のファイルは、同じ `Arc` を持つ。
    pub matchers: Vec<Arc<Matcher>>,
    /// すべてのブロックの結果。文書の順。
    pub blocks: Vec<BlockMatches>,
}

/// 1つのブロックの結果。
pub struct BlockMatches {
    pub block: BlockRef,
    /// 有効な定義の一致のうち、英数字の前後の条件だけで落ちたもの。
    pub boundary_drops: Vec<BoundaryDrop>,
    /* 領域の並び。前半が結果の一覧、後半が部品としてだけ使われた領域 */
}

impl BlockMatches {
    /// 有効な定義が作った領域。始まりの昇順、終わりの降順、定義の番号の順。
    pub fn regions(&self) -> &[Region];
    /// 番号の領域。結果の一覧にない、部品としてだけ使われた領域も引ける。
    pub fn region(&self, id: RegionId) -> &Region;
}

/// ブロックの結果の中の領域の番号。ほかのブロックの結果では使えない。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct RegionId(pub u32);

/// 領域：条件をすべて満たした一致。
pub struct Region {
    pub entry: EntryId,
    /// ブロックの論理テキストの中の範囲。
    pub range: TextSpan,
    /// 範囲を持つラベル。書いた順。
    pub labels: Vec<LabelledPart>,
    /// 部品として使った、範囲のぴったり重なる領域。組み込みの文字クラスの領域は入れない。
    pub same_range: Vec<RegionId>,
    /// 組み込みの処理がこの領域だけに付けた情報（`bracket` の `kind` など）。
    pub info: Vec<(AttributeName, String)>,
}

/// ラベルを付けた部品。
pub struct LabelledPart {
    pub label: Name,
    pub range: TextSpan,
    /// 部品の中の参照が一致した領域。前から順。選択では、選んだ枝のものだけを入れる。
    pub regions: Vec<RegionId>,
}

/// 英数字の前後の条件だけで落ちた一致。
pub struct BoundaryDrop { pub entry: EntryId, pub range: TextSpan }

/// 領域に付く属性。
pub struct Attribute<'a> {
    pub value: AttributeValue<'a>,
    /// 属性に書かれたラベル。なければ、一致の全体に付く属性である。
    pub label: Option<&'a Name>,
    pub range: TextSpan,
    /// この属性が書かれている定義。引き継いだ属性では、前の定義になる。
    pub written_in: EntryId,
}

/// 属性の中身。指示の値の `None` は、値を省いたことを表す。
pub enum AttributeValue<'a> {
    Instruction(&'a Instruction),
    Info { name: &'a AttributeName, value: &'a str },
}

/// 未評価の定義。
pub struct Unevaluated {
    pub entry: EntryId,
    /// もとの原因を持つ定義。自分のこともある。
    pub origin: EntryId,
    pub causes: Vec<Cause>,
}

/// 評価できない原因。
pub enum Cause {
    /// まだ評価できない条件。`fold=variant`、`start=bunsetsu`、`scope` など。
    Condition(Condition),
    /// 引用＋文脈。
    Quote,
    /// 中身のない組み込みの名前への参照。
    BuiltinWithoutBody(Name),
    /// 文の区切りを使う定義の循環。
    SentenceCycle,
    /// 大きさの上限を超える正規表現。
    RegexTooLarge(String),
    /// 文の区切りに使う定義に、誤りがある。
    InvalidDefinition,
}
```

- **前提**：`lists` の数は `document.files()` の数と等しい。違うときは panic する。`at` は `document` の中の番号である。
- **結果の決まり**：同じ引数からは同じ結果を返す。`match_document` は、すべてのブロックで `match_block` を呼んだ結果と等しい。
- **出どころ**：`matcher.list().entries[region.entry]` が、ファイル、行、取り込みの並び、層、優先度、条件（`group`、`expect`）を持つ。ソースの位置は `Document::locate(matches.block, region.range)` で得る。文字のないブロックでは `locate` が空を返すので、`Document::source_range(at.file, block.source)` を使う。
- **比較**：`DocumentMatches` のほかの結果の公開の型は、`Debug`、`Clone`、`PartialEq` を持つ。文書の結果は `blocks` どうしを比べる。`DocumentMatches` は `Matcher` を含むので、`PartialEq` を持たない。
- **共有**：`Matcher` は `Send + Sync` とする。正規表現の作業領域は `Mutex` に入れる。作業領域に前の結果が残っていても、照合の結果は変わらない。
- **属性の並び**：書いた行の属性、引き継いだ属性、`Region::info` の順に返す。同じ名前の属性は、定義し直した行のものだけを返す。`priority` は属性として返さない。

#### evaluate：後から足す場所

```rust
/// 1つのブロックの評価の途中の状態。定義ごとの領域を持つ。
pub(crate) struct BlockState<'a> { /* UnitText、出現、定義ごとの領域、落ちた一致 */ }

impl Matcher {
    pub(crate) fn begin<'a>(&self, document: &'a Document, at: BlockRef) -> BlockState<'a>;
    /// 評価の順に並んだ定義を評価し、領域を状態に足す。
    pub(crate) fn run(&self, state: &mut BlockState<'_>, entries: &[EntryId]);
    pub(crate) fn finish(&self, state: BlockState<'_>) -> BlockMatches;
}
```

`match_block` は、`begin`、すべての定義の `run`、`finish` を続けて呼ぶ。`rule-context` は、段落をまたぐ条件を持つ定義の所で `run` を区切り、すべてのブロックの領域を絞ってから、続きの定義を評価できる。`finish` は、`BlockState` にある有効な定義の領域をすべて結果の一覧に入れるので、`rule-context` は、絞って落とした領域を `BlockState` から除く処理を足す。段落の中で決まる条件（`start=bunsetsu`）は `conditions.rs` に、評価できるようになった条件の判定は `plan.rs` に足す。1つの定義の結果は、ブロックと参照先の領域だけで決まるので、評価できる定義の結果は変わらない（10.8）。

この spec は、段階を分ける処理も、そのための設定も作らない。

## Data Models

状態を保存しない。`Matcher` と `BlockMatches` はメモリの上だけにある。

- `RegionId` は、`BlockMatches` の中の並びの位置である。結果の一覧を先に、部品としてだけ使われた領域を後ろに置く。後ろに入れるのは、`labels` と `same_range` からたどれるものだけにする。
- 属性は領域ごとに複製せず、一覧も持たない。`Matcher::attributes` が、呼ぶたびに `Entry::previous` をたどり、範囲を結び付けて返す。

**属性の条件**（4.6、4.7）は次の順で判定する。指示は見ない。組み込みの文字クラスは情報を持たないので、条件を付けて参照すると何にも一致しない。

1. 領域の `info` か、定義の属性の一覧（引き継ぎを含む）に、一致の全体に付くその名前の情報があれば、その値だけを見る。
2. なければ、`same_range` の領域を同じ規則で調べ、どれか1つが満たせば満たす。

## Error Handling

- 照合は `Result` を返さない。評価できない定義は `Unevaluated` として返し、ほかの定義の評価を続ける。
- 正規表現の作業領域は、必要なら作り直しながら走査を続ける設定にし、途中であきらめる上限を設けない。走査が失敗を返すのは設定の誤りだけなので、`expect` で止める。
- 引数の前提を破ったときは、`Document` の既存の関数と同じく panic する。関数の説明に書く。

## Testing Strategy

### 単体テスト
- `normalize`：表の端の文字（`０`・`９`・`ｦ`・`ﾝ`・`ｰ`・`｡`・`･`）、`ｶﾞ`・`ｱﾞ`・`か`＋U+3099・`葛󠄀`・`e`＋U+0301 の1文字の分け方と、バイトの位置への戻し方。
- `regex`：`[Ａ-Ｚ]`、`[^Ａ]`、`[^葛󠄀]`、`葛󠄀+`、`[ｱ-ﾊﾟ]`、`[ｰ-ﾝ]`、`[ｦ-ﾝ]`、`[一-葛󠄀]`、`\p{So}` と U+FFFC、`\P{Hiragana}` と `fold=kana` の組、`.` と強制改行、大きさ 1,000 と 1,001 の境。
- `literals`：`サーバー管理` と `サーバ管理` が互いに一致すること、`サーバー` が `サーバン` に一致しないこと、`あー` の `ー` を取らないこと。
- `search`：`/a+/ "ab"` と `aab`、枝を並べ替えたときの範囲、繰り返しに付けたラベル、`人物[分類="敵"]`、入れ子 250 段の繰り返しが終わること。
- `plan`：行を並べ替えても同じ結果になること、1つ前の定義、`scope` を使う前の定義から属性だけを引き継ぐ定義、`sentence_end : sentence_end start=sentence :` の循環、`Cause` の種類ごとの原因。
- `conditions`：条件ごとに満たす例と満たさない例。`digit{1,}` が `A1` にも `A12` にも一致せず、定義し直した `digit` の `digit{4,4}` が `2024` に一致すること。値の範囲の要約と、すべての範囲を並べた判定が等しいこと。
- `sentences`・`place`：要件の例（`「明日は雨だ。」と彼は言った。`、かぎ括弧のない `犯人は岡本。`、字下げ、第1章の範囲、引用の中の段落、場面転換、メタデータの値の種類）。
- `builtin`：`rule_file` の報告が空で、21 個の名前がすべてあり、すべて `evaluable` であること。名前ごとに、仮の中身を利用者が定義し直しても誤りにならないこと。

### 結合テスト（`tests/matching/`）
- **ゴールデン**：技術文書と小説の `.md` と `.rules` を読み、ブロックごとに、範囲の文字列、定義名、属性、ソースの行、未評価の定義、落ちた一致を `.snap` と比べる。書き直しは既存の `KOTOMAKI_UPDATE_GOLDEN` を使う。
- **無作為のテスト**：全角と半角、濁点を分けた文字を混ぜた短い本文と、文字列・文字クラス・並び・選択・繰り返しの小さなパターンを作る。答えは、テストの中のパターンの木をすべての範囲に当てて求め、照合の処理も `regex-syntax` も使わない。乱数の種は固定し、失敗したときに本文と定義を印字する。
- **ブロックの単位**：ゴールデンの文書で、`match_document` の結果と、ブロックを逆の順に1つずつ評価した結果が等しいことを確かめる。

### 速さ
`tests/matching/speed.rs` に `#[ignore]` のテストを置き、`cargo test --release --locked -p kotomaki-rules --test matching -- --ignored --nocapture speed` で動かす。要件 11 の 8 の内訳で、600KB の時間（準備と初回の評価を含む）、準備の直後の段落1つの時間、本文の全体を1回評価した後の段落1つの時間を印字する。時間で合否を決めない。測った環境と結果は `research.md` に記録する。

## Performance & Scalability

設計の作り方を試作で測った結果は、このクラウドの環境（4 vCPU、リリースビルド）で、段落1つが 3.8ms（初回は 9.2ms）、600KB が 1.7 秒である。すべての文字に領域を作る定義 10 個を含む。試作には、正規化、文の区切り、属性、領域を返す形への変換が入っていない。余裕は、段落1つが約 2.6 倍、600KB が約 1.8 倍なので、実装の後に測り直す。初回が遅いのは、正規表現の状態を最初の走査で作るためである。省いた処理を足すと、初回は 11ms 以上になる見込みで、10ms の目標には含めない。

- 正規表現を、必ず含む文字列で絞る処理は、設計では作らないとしていた。実装の計測で段落1つが目標を超えたので、足した（`research.md` の 11.3）。
- 定義の数が多い辞書は、`Spans` の1つの一覧で扱う。枝ごとに集合を作らない。

## 仕様書の変更

`doc/言巻_注釈ルール文法.md` を次のとおりに直す。`rules` の例は、すべて `tests/spec_examples.rs` で読める形にし、一致の結果は表か `text` のコードブロックで示す。

| 場所 | 直すこと |
|---|---|
| 冒頭の「今の言巻は…」 | 照合の処理はあるが、`kotomaki` のコマンドからはまだ使えないことを書く |
| 「文字の比べ方」 | `fold=long-vowel` は語末の `ー` だけに効くこと、`fold=variant` はまだ使えないこと、英数字の前後を一致の全体で確かめること |
| 「位置と長さ」「ブロックと文書」 | 段落と文の端、`end=sentence` の2つの位置、`anchor` の範囲、`body.block` での意味 |
| 「組み込みの定義の名前」 | 12 個の中身、文字クラスの表、括弧の 15 組。残る9個は未評価であること |
| 新しい章「照合」（「意味」の章の後） | 正規化の表、1文字の単位、最も左で最も長い一致、参照1つだけの定義、部品の分け方、値の範囲、属性の条件で見る情報、未評価の条件、正規表現の大きさの上限と数え方 |
| 「未決定の事項」と「残る制約」 | 決まった項目を外す。落ちた一致の短い候補を調べないこと、正規表現の上限、照合が遅い書き方（「部品の組み合わせ」の節の4つ）を足す |

## 設計ディスカッションで決めたこと

2026-12-31 に、開発者が次の6件を推奨案どおりに承認した。

| 議題 | 決めたこと | 理由 |
|---|---|---|
| 1 速さの目標と初回の評価 | 段落1つの 10ms は、本文の全体を1回評価した後に求める。初回の時間も測って記録する。600KB の3秒には初回を含める | エディタで段落を編集するのは、全体を評価した後である |
| 2 英数字の前後と繰り返し | 繰り返しの付いた部品は、1回だけ一致したときも前後を確かめる | `digit{1,}` の結果が、数字の桁数で変わらない |
| 3 属性の条件で見る部品の領域 | 同じ範囲に一致したすべての枝の領域を見る。要件 4 の 12 の「先に書いた枝を採る」は、ラベルの範囲だけに使う | 枝を書いた順で結果が変わらない |
| 4 正規表現の大きさ | 文字と文字クラスを数えて 1,000 まで。`\w{1,1000}` は 50MB ほどのメモリを使う見込みだが、認める | 環境によらず同じ判定になる |
| 5 次のウェーブの分け方 | `rule-context` は `matching/` の5つのファイルを直してよく、`rule-effects` は直さない | 並行して作っても、ぶつかるのは行を足す所と文書だけになる |
| 6 細かい決まり | 段落の先頭の空白を含む一致も `start=paragraph` を満たす。小数は `[名前="1.5"]` を満たさない。`long-vowel` と `kana` の両方があれば `さーばー` にも効く。`\p{Han}`・`kanji`・`.` は `葛󠄀` に一致し、`[葛]` は一致しない。定義し直した文字クラスの領域は結果の一覧に入る | 要件の文に合い、結果が1つに決まる |

## 規模の見積もり

26 タスクと見る。内訳は、依存と組み込みの定義の骨組みが 1、正規化と流れが 3、固定の文字列と正規表現が 4、パターンの変換・探索・ラベルが 4、評価の順と属性が 2、条件が 4、`bracket` と `body.block` が 1、1つのブロックと文書の評価が 2、ゴールデン・無作為・計測が 3、仕様書が 2 である。
