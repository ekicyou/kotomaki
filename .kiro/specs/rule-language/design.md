# Design Document: rule-language

## Overview

**Purpose**: 注釈ファイルの文法と意味を1つの仕様書に定め、注釈ファイルを読む・重ねる・書き出す処理を `kotomaki-rules` に作る。`rule-matching` と `rule-context` は、この spec が返す定義の一覧と構文木を受け取って照合する。

**Users**: 注釈ファイルを書き出す道具の開発者（`aozora-import`、`lsp-server`）、照合の開発者（`rule-matching`、`rule-context`）、`kotomaki check` と `kotomaki list` を使う原稿の書き手。

**Impact**: `kotomaki-rules` は見出しの説明だけの crate から、注釈の文法を受け持つ crate になる。`kotomaki check` は注釈ファイルを検査し、`kotomaki list` は継承を止める指定と include を一覧に反映する。`kotomaki-core` には、公開の項目を5つ足す。

文法は、要件の Introduction にある大原則（diff を優先したテキストの表記、手での書きやすさにこだわらない、書きやすさより読み取りの正確さ）で決めた。この文書の「文法」の節が、仕様書 `doc/言巻_注釈ルール文法.md` に書く内容の元になる。入力からは決められなかった点は、設計ディスカッション（2026-12-30）で決め、末尾の「設計ディスカッションで決めたこと」に挙げた。

### Goals

- 1つの行の読み方が1通りで、1つの記号が1つの役だけを持つ文法を定める
- 注釈ファイルを読み、誤りのある行だけを落として、残りを構文木として返す
- 本文のファイルごとに、include・継承を止める指定・層・定義し直しを解決した定義の一覧を返す。どの定義も、ファイル・行・欄までたどれる
- 同じ定義からいつも同じ行を書き出し、既存のファイルには1行だけを足す・差し替える
- 注釈の誤りを `kotomaki check` で報告し、効く注釈ファイルを `kotomaki list` で確かめられるようにする

### Non-Goals

- 定義を本文に当てはめる照合、領域を作る処理、値がぶつかったときの判定（`rule-matching`）
- 組み込みの定義の中身（`rule-matching`）。この spec は名前の一覧だけを決める
- 範囲の中で何回目か、会話文、文節の境界、引用＋文脈による上書きの評価（`rule-context`）
- `when` と話者の条件の書き方と評価。語を予約するだけにする
- 本文か CSS を読まないと判定できない報告（一致しない定義、未定義のクラス、孤立した上書き、アンカーID があるか）
- 注釈ファイルの全体を整形し直すコマンドと、ファイルへの書き込み。書き出しは文字列を返すところまでとする

## Boundary Commitments

### This Spec Owns

- 仕様書 `doc/言巻_注釈ルール文法.md`：文法の定義（EBNF）、意味、正規化の規則、既存のルール言語との比較、未決定の事項
- `crates/kotomaki-rules/` の全体：構文木の型、1行と1ファイルの読み取り、正規表現の範囲の確認、include の解決、継承を止める指定の集合、層の重ね合わせ、名前の解決、依存の順、書き出し、`rules/…` の報告の種別
- 組み込みの定義の名前の一覧、予約語の一覧、条件のキーと値の一覧
- `crates/kotomaki/src/` のうち、注釈の検査（`check/rules.rs`）、一覧に指定と include を反映する部分（`rules.rs`、`list.rs`、`output.rs`）、対象を絞ったときに注釈の報告を残す部分（`target.rs`）
- `kotomaki-core` に足す5つの公開の項目（「CoreAdditions」）。既存の動きは変えない
- `doc/プロジェクトの構成とCLI.md`、`README.md`、`.kiro/steering/structure.md`、`.kiro/steering/tech.md` のうち、注釈ファイルを読まない前提で書かれた箇所の更新

### Out of Boundary

- 構文木の評価。この spec は、条件の値が文法に合うかだけを確かめる
- 組み込みの定義の中身と、正規化プロファイル
- 継承の列を作る規則（`project-layout` の `Project::inheritance`）。この spec は `stops` を渡すだけである
- 本文の読み込みと `Document`。検査は本文を読まない
- 一致結果のスナップショットと、注釈ファイルのハッシュ（`match-snapshot`）
- どの行を足す・差し替えるかの判断（`aozora-import`、`lsp-server`）

### Allowed Dependencies

- `kotomaki-rules` → `kotomaki-core` の `report`（`Report`・`Code`・`Severity`・`Related`・`ProjectPath`・`LineIndex`・`TextRange`・`sort_reports`）、`project`（`Project`・`Layer`・`LayerOrigin`・`EditionLayers`）、`model`（`INSTRUCTIONS`・`BlockKind::NAMES` だけ）
- `kotomaki-rules` → `regex-syntax` 0.8、`unicode-ident` 1（名前の文字の判定）、`unicode-normalization`（NFC の確認。`kotomaki-core` が使っている版）。外部の依存はこの3つだけ
- `kotomaki` → `kotomaki-rules`、`kotomaki-core`
- 禁止：`kotomaki-core` → `kotomaki-rules`。`kotomaki-rules` が `kotomaki-core` の `markdown`・`lint` と `Document` を使うこと。`kotomaki-rules` が `kotomaki` を使うこと

### Revalidation Triggers

- 記号の割り当て、EBNF、条件のキーと値、指示の値の形、正規化の規則の変更（利用者のファイルと、後のすべての spec に響く）
- `Definition`・`DefinitionList`・`Entry` の公開の型の変更（`rule-matching`・`rule-context`・`lsp-server`）
- `format_definition`・`append_line`・`replace_line` の引数と結果の変更（`aozora-import`・`lsp-server`）
- `rules/…` の種別の名前と重さの変更、一覧の JSON の項目の変更（JSON を読む道具）
- `kotomaki-core` の `BlockKind` に種類が足されたとき（`BlockKind::NAMES` に足せば、マッチに書けるようになる）
- 組み込みの名前の一覧の変更（`rule-matching`）

## Architecture

### Existing Architecture Analysis

- 依存の向きは `kotomaki` → `kotomaki-core` である。`kotomaki-rules` は空で、どこからも使われていない
- 報告・位置・パス・継承の列・検査の登録・2つの形式での出力は、そのまま使える（`research.md` 2.1）
- `kotomaki` の `scoped` は報告をパスで絞る。取り込まれたファイル（`人物.rules`）と根の外のファイルの報告は、対象を絞ると消える
- `Project` は、プロジェクトの中のすべての `_kotomaki.rules` を返す公開の関数を持たない。出力の設定のパスの調べ方（`find_file`・`is_absolute`）と、指示の名前の表（`INSTRUCTIONS`）は非公開である
- 本文の拡張の記法は、パーサーの crate を使わず手で書いている。この spec も同じ作り方にする

### Architecture Pattern & Boundary Map

```mermaid
graph TB
    subgraph Cli[kotomaki]
        CheckRules[check rules]
        ListCmd[list]
        Scope[target scoped]
        CliRules[rules helper]
    end
    subgraph Rules[kotomaki-rules]
        Syntax[syntax]
        RegexScope[regex scope]
        Model[model]
        Render[render]
        Writer[writer]
        Source[source]
        RuleSet[ruleset]
        Overlay[overlay]
        Codes[codes]
    end
    subgraph Core[kotomaki-core]
        Report[report]
        Project[project]
        CoreModel[model names]
    end
    RegexSyntax[regex-syntax]
    CheckRules --> CliRules
    ListCmd --> CliRules
    Scope --> CliRules
    CliRules --> RuleSet
    RuleSet --> Overlay
    RuleSet --> Source
    RuleSet --> Syntax
    Overlay --> Model
    Syntax --> Model
    Syntax --> Render
    Writer --> Render
    Render --> Model
    Syntax --> RegexScope
    Writer --> Syntax
    Writer --> Model
    RegexScope --> RegexSyntax
    Syntax --> Codes
    Overlay --> Codes
    Codes --> Report
    Source --> Project
    Syntax --> CoreModel
```

**Architecture Integration**:

- **選んだ形**：1つの crate の中を、モデル → 読み取り → 書き出し、読み込み元 → ファイルの集まり → 重ね合わせ、の向きに分ける。`research.md` の案 A である
- **依存の向き**：`codes` → `model` → `render` → `regex_scope` → `syntax` → `writer` → `source` → `overlay` → `ruleset`。右の層は左の層だけを使う。逆向きの参照は誤りとして扱う
- **境界**：`syntax` と `writer` は文字列だけを扱い、ファイルを読まない。ファイルを読むのは `source` だけである。`overlay` は、読み取った結果と継承の列だけから定義の一覧を作る
- **残す既存の形**：`Check = fn(&Project) -> Vec<Report>`、`CHECKS` への1行の登録、`sort_reports` の順、`//!` と公開の項目の1行目を日本語で書く決まり
- **新しい部品の理由**：`RuleSource` は、ファイルを読む処理を差し替える口である。テストはメモリの上の実装を使い、`lsp-server` は保存前の文字列を渡す
- **steering との整合**：独自の記法に決めたので、`tech.md` の「まだ決まっていない技術」から1行の書式を外す。正規表現の照合の実装は決めない（`rule-matching`）

### Technology Stack

| Layer | Choice / Version | Role in Feature | Notes |
|-------|------------------|-----------------|-------|
| CLI | `kotomaki`（既存）、`clap` 4.6 | 注釈の検査と一覧 | 依存に `kotomaki-rules` を足す |
| エンジン | `kotomaki-rules`（Rust edition 2024） | 読み取り・重ね合わせ・書き出し | 字句解析と再帰下降を手で書く |
| 正規表現の解析 | `regex-syntax` 0.8（`default-features = false`、`std`・`unicode-gencat`・`unicode-script`・`unicode-perl`） | 構文木を作り、範囲の外の構文を見つける | 必須の依存はない。照合には使わない |
| 名前の判定 | `unicode-ident` 1、`unicode-normalization`（workspace の版） | 名前に使える文字と NFC を確かめる | どちらも必須の依存が少なく、表を持つだけである |
| 共通の型 | `kotomaki-core`（既存） | 報告、位置、パス、継承の列 | 公開の項目を5つ足す |
| 仕様書 | Markdown、W3C の EBNF | 文法の定義と例 | 例はテストで読む |

`[workspace.dependencies]` に `kotomaki-rules = { path = "crates/kotomaki-rules", version = "0.0.3" }` を足す。`regex-syntax` を選んだ理由と、確かめた内容は `research.md` 11.3 にある。

## 文法

仕様書に書く文法の決定を、ここにまとめる。仕様書は、この節の内容に例と比較表を足したものになる。

### 記号の割り当て

| 記号 | 役（1つだけ） |
|---|---|
| `#` | コメントの行の始まり。行の最初の空白でない文字のときだけ |
| `@` | 指定の行の始まり。行の最初の空白でない文字のときだけ |
| `:` | 欄の区切り。定義の行に、ちょうど2つ |
| `"` | 文字列の始まりと終わり |
| `\` | 文字列と正規表現の中のエスケープ |
| `/` | 正規表現の始まりと終わり |
| `\|` | どれか1つを選ぶ |
| `(` `)` | 部品をまとめる |
| `{` `}` `,` | 繰り返しの回数 `{最小,最大}` |
| `$` | ラベル。マッチでは部品に付け、注釈内容では属性の付け先を指す |
| `[` `]` | 属性の名前と値の条件 |
| `=` | 名前（条件のキー、属性の名前）と値を結ぶ |
| `<` `>` | 引用＋文脈 |
| `.` `_` `-` | 語の文字。語の外には書けない。`.` と `_` は名前に、`-` はキーと値の語（`not-in`、`long-vowel`）と負の数に使う。数の範囲の `..` も語の中の文字として読む |

`! % & ' * + ; ? ^ ~` とバッククォートは、文字列と正規表現の外に書くとエラーにする。後から足す記法のために空けておく。空白は、ASCII の空白とタブだけとする。全角の空白などを文字列の外に書くとエラーにする。

要件文書の例と違う所は、次のとおりである。`#1`（何回目か）は `nth=1`、`:n`（ラベル）は `$n`、`p.ruby` は `ruby$p`、`[数字]` は組み込みの定義の参照 `digit`、`A - B`（差）は `A not-in=B`、`!before` は `not-preceded-by`、`@start` は `start=bunsetsu`、`scope=章` は `scope=chapter`、`分類=人物` は `分類="人物"`、`読み=` は `reading=` と書く。組み込みの定義の名前は英語にする。

### 字句

- **語**：ASCII の英字・数字・`.`・`_`・`-` と、ASCII でない文字の並び。字句は ASCII の文字だけで切れるので、切り方は Unicode の表によらない
- **名前**：Rust の識別子の規則（UAX #31）に `.` を足した語。先頭は `XID_Start` の文字か `_`、2文字目からは `XID_Continue` の文字か `.` である。`-` は使えない。NFC でない名前はエラーにする。定義名、ラベル、属性の名前に使う。書いたとおりの文字の並びで比べる（全角の `Ａ` と半角の `A` は別の名前である）。判定は `unicode-ident` の表で行う。`XID_Start` と `XID_Continue` は、一度入った文字が外れないと Unicode が保証しているので、読めていた名前が後の版で読めなくなることはない
- **整数**：`0` か、先頭が `0` でない数字の並び。負の数は `-` を前に付ける。`+` と先頭の `0` はエラーにする
- **文字列**：`"…"`。エスケープは `\"`・`\\`・`\n`・`\r`・`\t`・`\u{16進の1〜6桁}` だけである。ほかの `\` と、制御文字をそのまま書いたものはエラーにする
- **正規表現**：`/…/`。中の `\` は次の1文字とひと組で読み、組になっていない `/` で終わる。中身は、変えずに正規表現の解析に渡す。`/` は `\/` と書く

### 文法の定義（EBNF）

```ebnf
file       ::= BOM? ( line EOL )* line?
line       ::= blank | comment | directive | definition
blank      ::= WS*
comment    ::= WS* '#' [^EOL]*
directive  ::= WS* ( '@include' WS+ STRING | '@no-inherit' ) WS*
definition ::= NAME ':' match? ':' content?
match      ::= ( pattern | quote ) condition*
pattern    ::= sequence ( '|' sequence )*
sequence   ::= item+
item       ::= atom repeat? label?
atom       ::= STRING | REGEX | reference | '(' pattern ')'
reference  ::= NAME filter?
filter     ::= '[' attrtest+ ']'
attrtest   ::= attrname ( '=' STRING )?
attrname   ::= NAME | STRING
quote      ::= '<' STRING STRING STRING '>'
repeat     ::= '{' UINT ',' UINT? '}'
label      ::= '$' NAME
condition  ::= partkey '=' atom
             | wordkey '=' KEYWORD
             | rangekey '=' RANGE
             | nthkey '=' NTH
             | 'level' '=' UINT
             | 'anchor' '=' STRING
             | 'meta' '=' filter
             | namekey '=' NAME
partkey    ::= 'in' | 'not-in' | 'has' | 'not-has' | 'before' | 'not-before'
             | 'after' | 'not-after' | 'not-preceded-by' | 'not-followed-by'
wordkey    ::= 'fold' | 'boundary' | 'start' | 'end' | 'block' | 'scope' | 'group' | 'expect'
rangekey   ::= 'length' | 'count' | 'interval'
nthkey     ::= 'nth' | 'block-nth'
namekey    ::= 'force' | 'suppress'
content    ::= ( inherit | attribute )*
inherit    ::= NAME
attribute  ::= attrname label? ( '=' ( STRING | INT ) )?
RANGE      ::= UINT '..' UINT? | '..' UINT
NTH        ::= UINT '..'? | 'last'
INT        ::= '-'? UINT
UINT       ::= '0' | [1-9] [0-9]*
KEYWORD    ::= [a-z] [a-z0-9-]*
EOL        ::= #xA | #xD #xA | #xD
WS         ::= #x20 | #x9
```

`definition` より下の規則は、字句の並びで書いている。字句のあいだと、定義の行の前後には、`WS` をいくつ置いてもよい。語が2つ続くときだけ、`WS` が要る。

- 字句の切り方は1通りである。語は、語の文字が続くかぎり長く切る。マッチの欄では、語の次の字句が `=` ならその語をキーとして読み、値はキーごとに上の規則の形で読む。そうでなければ、語を定義名の参照として読む
- `KEYWORD`・`RANGE`・`NTH`・`UINT`・`INT` は、語の形を確かめた結果である（`2..4` と `-1` は、1つの語として切ってから形を確かめる）。数字は ASCII の `0`〜`9` だけで、全角の数字やローマ数字は数として読まない
- `quote` は、マッチのただ1つの部品としてだけ書ける。繰り返し、ラベル、並び、選択、条件の値には書けない
- 条件の値に書く部品（`partkey` の値）の中には、ラベルを書けない。書くとエラーにする
- `inherit` は、その定義の定義名と同じ名前だけである

- 定義の行は、最初の空白でない文字が `#` でも `@` でもない行である。定義でも指定でもない行、後ろにコメントのある行は、文法に合わない行としてエラーにする
- マッチでは、語の次が `=` なら条件、そうでなければ定義名の参照として読む。条件が1つ出たら、その後ろに部品は書けない。条件は、定義の一致の全体に付く
- 条件の値をどう読むかは、キーで決まる（次の表）。表にないキーはエラーにする
- 注釈内容の裸の名前は、定義名と同じなら「1つ前の定義の属性を引き継ぐ」、値を省ける指示の名前ならその指示として読む。どちらでもなければエラーにする
- `attrname` を文字列で書けるのは、名前の形に合わないとき（空白や記号を含む本文の属性の名前）だけである。名前の形に合うものを文字列で書くとエラーにする

### マッチの部品

| 部品 | 書き方 | 意味 |
|---|---|---|
| 固定の文字列 | `"勇者岡本"` | その文字列に一致する。空の文字列はエラー |
| 正規表現 | `/[0-9]{2,4}/` | 「正規表現の範囲」に従う |
| 定義名の参照 | `人物`、`人物[分類="敵"]`、`人物[reading]` | その定義の領域。`[…]` は、属性の値が等しい・属性がある、で絞る。複数書くと、すべてを満たすものに絞る |
| 並び | `人物 敬称` | 続けて一致する |
| 選択 | `"勇者岡本" \| "岡本"` | どれか1つ。書いた順を保つ |
| まとめ | `("ー" \| "ッ")` | 並びや選択を1つの部品にする |
| 繰り返し | `digit{2,4}`、`digit{1,}` | 最小と最大の回数。最大を省くと上限なし。最小が最大より大きいとエラー |
| ラベル | `digit{4,4}$n "年"` | 部品の範囲に名前を付ける。繰り返しに付けたラベルは、繰り返しの全体の範囲を指す |
| 引用＋文脈 | `<"勇者" "岡本" "様は">` | 前の文字列・引用する文字列・後の文字列。文書の中の1か所を指す。前と後は空でもよい。パターンのただ1つの部品としてだけ書ける |

- 和文の文字クラスの略記は、組み込みの定義の参照として書く（`kanji`、`digit`）。数字の桁数とその範囲は、繰り返しで書く（`digit{4,4}`）
- 近接（あいだが N 文字以内）は、`any{0,N}` をあいだに置いて書く
- 本文の属性は、組み込みの定義 `body.attr`（その箇所だけの属性の付いた範囲）と `body.word`（語の宣言で宣言された語）の参照に、属性の条件を付けて書く（`body.word[分類="人物"]`）
- ブロックの全体は、組み込みの定義 `body.block` で書く（`body.block block=heading level=2`）
- 括弧の入れ子は 250 段までとする。超えた行は `rules/syntax` のエラーにする（正規表現の入れ子の上限と同じ値。どんな入力でも読み取りが止まらないようにするため）
- 同じラベルを2回付けるとエラーにする。繰り返しの中の部品にラベルを付けるとエラーにする（どの回の範囲かが決まらない）。選択の枝の中のラベルは、その枝が一致したときだけ範囲を持つ
- 一致の後ろに何が続くかを条件にする記法は持たない。並びに書き、効果を付ける部品にラベルを付ける

### 条件

条件はすべて `キー=値` の形で書く。キーと値の語は ASCII の英語の1通りだけである。

| キー | 値 | 意味 | 評価する spec |
|---|---|---|---|
| `fold` | `case`・`kana`・`long-vowel`・`variant` | 英字の大文字と小文字、ひらがなとカタカナ、長音の揺れ、異体字を同じとみなす。値を変えて複数書ける | `rule-matching` |
| `boundary` | `none` | 英数字だけの文字列を、前後が英数字でも一致させる。書かなければ、前後が英数字でないときに限る | `rule-matching` |
| `in`・`not-in` | 部品 | その部品の一致の中にある・ない。差は `not-in` で書く | `rule-matching` |
| `has`・`not-has` | 部品 | その部品の一致を含む・含まない | `rule-matching` |
| `before`・`not-before` | 部品 | 同じブロックの中で、その部品の一致より前にある・前にない | `rule-matching` |
| `after`・`not-after` | 部品 | 同じブロックの中で、その部品の一致より後にある・後にない | `rule-matching` |
| `not-preceded-by` | 部品 | すぐ前にその部品の一致があれば除く | `rule-matching` |
| `not-followed-by` | 部品 | すぐ後にその部品の一致があれば除く | `rule-matching` |
| `start` | `paragraph`・`sentence`・`bunsetsu` | 一致の始まりが、段落の先頭・文の先頭・文節の境界にある | `rule-matching`（`bunsetsu` は `rule-context`） |
| `end` | `paragraph`・`sentence` | 一致の終わりが、段落の末尾・文の末尾にある | `rule-matching` |
| `length` | 数の範囲 | 一致の長さ（文字数） | `rule-matching` |
| `block` | `BlockKind::NAMES` の名前 | そのブロックの種類の中にある | `rule-matching` |
| `level` | 1〜6 の整数 | 見出しのレベル。`block=heading` と一緒に書く | `rule-matching` |
| `anchor` | 文字列 | その固定ID を持つブロックの中にある | `rule-matching` |
| `meta` | `[名前="値"]` | 文書のメタデータの値が等しい。値が並びなら、要素のどれかと等しい。値が表なら一致しない。`[名前]` は、その名前がある | `rule-matching` |
| `scope` | `document`・`part`・`chapter`・`section`・`scene` | 数える範囲 | `rule-context` |
| `nth` | `N`・`N..`・`last` | 範囲の中で N 回目・N 回目以降・最後 | `rule-context` |
| `count` | 数の範囲 | 範囲の中での出現数 | `rule-context` |
| `interval` | 数の範囲 | 1つ前の出現からの間隔（文字数） | `rule-context` |
| `block-nth` | `N`・`N..`・`last` | 一致のあるブロックが、範囲の中で何番目か | `rule-context` |
| `group` | `term` | この定義の一致を、1つの用語としてまとめて数える | `rule-context` |
| `expect` | `match` | 一致が1つもないときに報告させる | `rule-context` |
| `force`・`suppress` | 定義名 | 引用＋文脈で選んだ1か所で、その定義を一致したものとして扱う・一致しなかったものとして扱う | `rule-context` |
| `when`・`speaker` | − | 予約。書くとエラーにする | 後の段階 |

- `nth` と `block-nth` は 1 から数え、`0` と `0..` はエラーにする。空の固定ID（`anchor=""`）もエラーにする
- 数の範囲は `A..B`・`A..`・`..B` の3つの形で書く。1つの数だけは書けない（`2..2` と書く）
- 括弧の内側と外側は `in=bracket`・`not-in=bracket`、括弧の種類は `in=bracket[kind="「」"]`、会話文は `in=dialogue`・`not-in=dialogue` と書く
- `nth`・`count`・`interval`・`block-nth` は `scope` と一緒に書く。`level` は `block=heading` と、`force`・`suppress` は引用＋文脈のパターンと一緒に書く。そろっていなければエラーにする
- `fold`・`in`・`not-in`・`has`・`not-has`・`before`・`not-before`・`after`・`not-after`・`not-preceded-by`・`not-followed-by`・`force`・`suppress` は、値を変えて複数書ける。ほかのキーは1回だけ書ける。同じキーと同じ値の組を2回書くとエラーにする
- 既定と同じ意味になる値（`boundary` の「限る」）を書く語は持たない
- この spec は、キーと値が表に合うかを確かめ、構文木として返す。評価しない

### 注釈内容

| 名前 | 種類 | 値の形 |
|---|---|---|
| `class` | 指示 | 必ず書く。クラスの名前を、ASCII の空白1つで区切った文字列（`class="tcy 人名"`）。名前は空でなく、空白と制御文字を含まない |
| `ruby` | 指示 | 省ける（領域の情報 `reading` を使う）。書くときは空でない文字列。`\|` で区切ると、グループごとの読みになる（`ruby="ゆう\|しゃ"`）。区切った1つ1つは空にできない |
| `index` | 指示 | 省ける（領域の情報 `reading` を使う）。書くときは空でない文字列 |
| `abbr` | 指示 | 省ける（領域の情報 `formal_name` を使う）。書くときは空でない文字列 |
| `kenten`・`tcy`・`nobreak` | 指示 | 値を書けない |
| `priority` | 優先度 | 0 でない整数（`priority=10`、`priority=-1`）。書かなければ 0 |
| そのほかの名前 | 情報 | 必ず文字列を書く（`reading="ゆうしゃおかもと"`）。空の文字列でもよい |
| 定義名と同じ名前（値なし） | 引き継ぎ | 1つ前の定義の属性を引き継ぐ。同じ名前の属性をこの定義にも書いたときは、この定義の値を使う |

- 指示の名前は `kotomaki_core::model::INSTRUCTIONS` の7つである。本文で警告する名前と同じ表を使う
- 属性に `$ラベル` を付けると、その属性はラベルの範囲に付き、指示はラベルの部品の領域の情報を使う（`人物$p 敬称 : ruby$p`）。ラベルがなければ、一致の全体に付く。マッチにないラベルはエラーにする。`priority` と引き継ぎにラベルは付けられない
- 引き継いだ属性がラベルを指していて、この定義のマッチにそのラベルがないときは、重ね合わせで `rules/label-unknown` にする
- `ruby` の読みの中に `|` は書けない（区切りとして読む）
- 同じ名前の属性を2回書くとエラーにする。ラベルが違っても、名前が同じならエラーにする
- マッチと注釈内容の両方が空の定義は、その名前の定義を無効にする。マッチだけが空ならエラーにする。注釈内容だけが空の定義は、部品だけの定義である

### 指定の行

- `@include "相対パス"`：区切りは `/` で、取り込む側のファイルのあるフォルダからの相対パスを書く。`.rules` で終わるパスだけを書ける
- `@no-inherit`：このフォルダより上の `_kotomaki.rules` を受け継がない
- 指定の行の後ろには、何も書けない。`@` の後ろがこの2つでなければエラーにする

### 正規表現の範囲

使えるのは、文字、エスケープした記号、`.`、文字クラス（`[…]`・否定・範囲）、`\d`・`\s`・`\w` とその否定、`\p{…}`・`\P{…}`（一般カテゴリとスクリプト）、選択 `|`、グループ `(…)`、繰り返し `?`・`*`・`+`・`{n}`・`{n,}`・`{n,m}` である。

次のものはエラーにする。先読み・後読み・後方参照（`regex-syntax` が誤りとして返す）、アンカーと境界（`^`・`$`・`\A`・`\z`・`\b`・`\B`）、フラグ（`(?i)` など）、最短一致（`*?` など）、名前つきのグループと `(?:…)`、文字クラスの集合演算（`&&`・`--`・`~~`）、空の文字列に一致しうる正規表現。先頭と末尾は `start`・`end`、語の境界は `boundary`、大文字と小文字は `fold=case` で書く。

残るのは文字・文字クラス・並び・選択・繰り返しだけなので、評価は必ず止まり、最も左で最も長い一致が実装によらず1つに決まる。

### 予約語と組み込みの名前

- **予約語**：`when`、`speaker`、指示の7つの名前（`class`・`ruby`・`kenten`・`tcy`・`nobreak`・`index`・`abbr`）、`priority`。定義名に使うとエラーにする。`when` と `speaker` は、書き方を後から決められるようにするために予約する。指示の名前と `priority` は、注釈内容の裸の名前の読み方を1通りにするために予約する（定義名と同じなら引き継ぎ、そうでなければ指示）。条件はいつも `キー=値` の形なので、条件のキーを定義名に使っても読み方は変わらない
- **組み込みの定義の名前**（中身は `rule-matching` が入れる）。文法が決める名前なので、ASCII の英語にする：
  - 文と括弧：`sentence_end`、`bracket`（属性 `kind` に、開きと閉じの組を持つ。例：`bracket[kind="「」"]`）、`dialogue`
  - 文字クラスの略記：`kanji`、`hiragana`、`katakana`、`alpha`、`digit`、`alnum`、`punct`、`space`、`any`
  - 禁則の文字の集合：`line_start_prohibited`、`line_end_prohibited`、`inseparable`
  - 禁則の定義：`kinsoku.line_start`、`kinsoku.line_end`、`kinsoku.inseparable`
  - 本文：`body.block`、`body.attr`、`body.word`
- **指示が既定で読む情報の名前**：`reading`（`ruby` と `index`）、`formal_name`（`abbr`）。利用者が付けるほかの情報の名前（`分類`、`説明` など）は自由である
- 組み込みの定義が付けるクラスの名前も、ASCII の語彙にする。中身を入れる `rule-matching` が、この決まりに従う
- 組み込みの名前は定義名なので、利用者は同じ名前で定義し直せる。名前を後から足しても、利用者の同じ名前の定義が優先するので、読めていたファイルの意味は変わらない

### 正規化した書き出しの規則

- 行は `定義名 :`、マッチがあれば空白1つとマッチ、` :`、注釈内容があれば空白1つと注釈内容、の順に書く（`人物 : :`、`部品 : "a" :`）。行の前後に空白を置かない
- 部品・条件・属性のあいだは空白1つ。`|` の両側は空白1つ。`=`・`$`・`[`・`{` の前後と、`(`・`<`・`[` の内側の端には空白を置かない。`[…]` の中の条件どうしと、`<…>` の中の3つの文字列のあいだは空白1つ。`{最小,最大}` の中にも置かない
- 部品、選択の枝、条件、属性の並びは、渡された順のままにする。括弧も、渡された構文木のとおりに書く
- 文字列は、`"` を `\"`、`\` を `\\`、LF・CR・タブを `\n`・`\r`・`\t`、ほかの制御文字（U+0000〜U+001F、U+007F〜U+009F）と U+2028・U+2029 を `\u{…}`（小文字の16進、先頭の 0 なし）で書く。ほかの文字はそのまま書く
- 正規表現は、渡された中身をそのまま `/…/` で囲む
- 指定の行は `@include "パス"` と `@no-inherit` の形で書く

読み取りは、定義ごとに、行がこの規則で書いた結果と1文字も違わないかを返す。違っていても報告にはしない。

### 例

```rules
# 情報を与える定義と、それをまとめる定義
人物.勇者岡本 : "勇者岡本" | "岡本" group=term : reading="ゆうしゃおかもと" 分類="人物"
人物.賢者ミナ : "賢者ミナ" | "ミナ" group=term : reading="けんじゃみな" 分類="人物"
人物 : 人物.勇者岡本 : 分類="人物"
# 章の初出にだけルビを出す。読みは領域の情報から取る
ルビ.人物初出 : 人物 scope=chapter nth=1 : ruby
# ラベルを付けた部品にだけ効果を付ける
年号 : digit{4,4}$n "年" : class$n="tcy"
# 上の層の定義に足す、絞る、無効にする
人物 : 人物 | 人物.賢者ミナ : 人物
line_start_prohibited : line_start_prohibited not-in=("ー" | "ッ") :
索引.人物 : :
# 1か所だけ抑止する
上書き.0001 : <"" "岡本" "太郎"> suppress=ルビ.人物初出 :
@include "人物.rules"
```

## File Structure Plan

### Directory Structure

```
crates/kotomaki-rules/
├── Cargo.toml                 # 依存の3つの crate と kotomaki-core、テスト用の tempfile を足す
├── src/
│   ├── lib.rs                 # 公開の入口
│   ├── codes.rs               # rules/… の種別と重さの表、報告を作る関数
│   ├── model/
│   │   ├── mod.rs             # Definition、Name、AttributeName
│   │   ├── pattern.rs         # Pattern、Item、Atom、Repeat、AttributeTest
│   │   ├── condition.rs       # Condition と値の型、キーの表
│   │   ├── content.rs         # Content、Instruction、Info
│   │   └── names.rs           # 予約語と、組み込みの定義の名前の一覧
│   ├── render.rs              # 構文木を正規化した1行に組み立てる（確かめない。非公開）
│   ├── regex_scope.rs         # 正規表現の範囲の確認
│   ├── syntax/
│   │   ├── mod.rs             # parse_file、parse_line、RuleFile、ParsedLine
│   │   ├── lexer.rs           # 1行を字句に分ける
│   │   ├── matching.rs        # マッチの欄を読む
│   │   ├── cursor.rs          # 欄の字句を順に読む。整数と属性の条件も読む
│   │   ├── content.rs         # 注釈内容の欄を読む
│   │   └── directive.rs       # 指定の行を読む
│   ├── writer.rs              # format_definition、format_directive、append_line、replace_line
│   ├── source.rs              # RuleSource、FsRuleSource
│   ├── ruleset.rs             # RuleSet：ファイルの読み込み、include の展開、stops
│   └── overlay/
│       ├── mod.rs             # DefinitionList、Entry、LayerFile、IncludeSite、層を重ねる処理
│       ├── resolve.rs         # 名前の解決、無効化、自分の名前の参照
│       └── order.rs           # 依存の順、循環、評価できない定義の印
└── tests/
    ├── spec_examples.rs       # 仕様書のコードブロックを読む
    ├── golden.rs              # 注釈ファイルと、構文木・報告のスナップショット
    ├── golden/                # *.rules と *.snap
    ├── roundtrip.rs           # 読み取りと書き出しの往復
    └── overlay.rs             # 層・include・定義し直し（メモリの上の RuleSource）

crates/kotomaki/src/
├── rules.rs                   # RuleSet を開く、効く注釈ファイルの集合、一覧の列を作る
└── check/rules.rs             # 注釈の検査

doc/言巻_注釈ルール文法.md      # 仕様書
```

### Modified Files

- `Cargo.toml` — `[workspace.dependencies]` に `kotomaki-rules` を足す。`Cargo.lock` も変わる
- `crates/kotomaki/Cargo.toml` — 依存に `kotomaki-rules` を足す
- `crates/kotomaki/src/main.rs` — `mod rules;` を足す
- `crates/kotomaki/src/check/mod.rs` — `CHECKS` に `rules::check` を1行足す。`scoped` に、効く注釈ファイルの集合を渡す
- `crates/kotomaki/src/target.rs` — `scoped` と `in_scope` に引数 `keep` を足す
- `crates/kotomaki/src/list.rs` — `stops` と include を反映する。一覧に要る報告を足す
- `crates/kotomaki/src/output.rs` — `FileEntry.rules` の要素を `RulesEntry` にし、取り込みの表示を足す
- `crates/kotomaki/tests/` — `check_rules.rs`（新規）、`list.rs`・`promises.rs`（ケースを足す）
- `crates/kotomaki-core/src/model/mod.rs`・`markdown/extensions.rs` — `INSTRUCTIONS` を `model` に移して公開する
- `crates/kotomaki-core/src/model/block.rs` — `BlockKind::NAMES` を足す
- `crates/kotomaki-core/src/project/mod.rs`・`edition_layers.rs` — `Project::inherited_rules` と `Project::resolve_file` を足す。`find_file` と `is_absolute` を、起点のフォルダを受け取る形に広げる
- `doc/プロジェクトの構成とCLI.md`、`README.md`、`.kiro/steering/structure.md`、`.kiro/steering/tech.md` — 「UserDocs」を参照

## System Flows

### 定義の一覧を作る

```mermaid
sequenceDiagram
    participant Caller as 利用する側
    participant RS as RuleSet
    participant Src as RuleSource
    participant Syn as syntax
    participant Ov as overlay
    participant Prj as Project
    Caller->>RS: load
    RS->>Prj: inherited_rules
    loop 入口のファイルと取り込み先
        RS->>Src: read
        RS->>Syn: parse_file
        RS->>Src: resolve include
    end
    Caller->>RS: stops
    Caller->>Prj: inheritance file edition stops
    Caller->>RS: definitions chain
    RS->>Ov: layers and files
    Ov-->>RS: DefinitionList
    RS-->>Caller: DefinitionList
```

- 1つのファイルは、1回の `load` で1度だけ読む。パスで引いて使い回す
- include の展開は、入口のファイル（継承の列の要素）ごとに1度だけ行う。同じ層の中で2回目に出たファイルは取り込まない。取り込みの途中にあるファイルをもう一度取り込む行は、循環としてエラーにし、取り込まない
- `definitions` の結果は、継承の列ごとに1度だけ作る。同じ列の本文のファイルは、同じ一覧を受け取る

### 重ね合わせの手順

```mermaid
flowchart TB
    A[層を並べる 組み込み フォルダ 出力の設定] --> B[層ごとに include を展開して定義を並べる]
    B --> C[同じ名前の定義を前後につなぐ]
    C --> D[最後の定義を有効にする 両方が空なら無効]
    D --> E[参照を解決する]
    E --> F{未定義 か 前のない自分の名前}
    F -->|はい| G[エラーを報告し 評価できない印を付ける]
    F -->|いいえ| H[依存のグラフを作る]
    G --> H
    H --> I{循環}
    I -->|はい| J[循環に入る定義を報告し 印を付ける]
    I -->|いいえ| K[依存の順に並べる]
    J --> K
    K --> L[印の付いた定義を参照する定義にも印を付ける]
```

- 参照の解決：ほかの定義の名前は、その名前の最後の定義を指す。自分の名前は、1つ前の定義を指す。指す先が無効な定義なら「何にも一致しない」として解決する。組み込みの名前の一覧にあり、中身が渡されていない名前は「中身のない定義」として解決する
- グラフの節点は、定義の1つ1つ（同じ名前でも、定義し直すたびに別の節点）である。自分の名前の参照は前の節点への辺になるので、循環にならない
- `force` と `suppress` の定義名は、その名前があるかだけを確かめる。依存の順には入れない
- 依存のない定義どうしは、重ねた順（層の番号、層の中の並び）に並べる

## Requirements Traceability

| Requirement | Summary | Components | Interfaces | Flows |
|-------------|---------|------------|------------|-------|
| 1.1, 1.2, 1.3 | 文法・意味・文脈の条件を仕様書に示す | SpecDocument | 「文法」の節 | − |
| 1.4, 1.5 | 既存のルール言語との比較、独自の記法の理由 | SpecDocument | `research.md` 11.2・12 を移す | − |
| 1.6 | 正規化の規則 | SpecDocument、Writer | 「正規化した書き出しの規則」 | − |
| 1.7 | 未決定の事項とトレードオフ | SpecDocument | 「設計ディスカッションで決めたこと」の選ばなかった案と、残る制約 | − |
| 1.8 | 例をテストで読む | SpecDocument | `tests/spec_examples.rs` | − |
| 1.9 | 組み込みの名前の一覧 | Model | `model::names::BUILTIN_NAMES` | − |
| 2.1, 2.2, 2.4, 2.5, 2.6 | 1行に1つの定義、3つの欄、空の行とコメント、複数行とブロックを持たない | Syntax | `parse_file`、EBNF の `line`・`definition` | − |
| 2.3, 2.13, 2.14 | ASCII の記号、読み方は1通り、省略形と別名を持たない | Syntax、SpecDocument | 「記号の割り当て」 | − |
| 2.7, 2.11 | LF と CRLF、BOM | Syntax | `parse_file`（`LineIndex` と同じ改行） | − |
| 2.8, 2.9 | 空白の数、文字列のエスケープ | Syntax | `lexer` | − |
| 2.10 | UTF-8 として読めないファイル | Syntax | `rules/invalid-utf8` | − |
| 2.12 | 行の後ろのコメント | Syntax | `rules/syntax` | − |
| 3.1, 3.2, 3.3, 3.4, 3.5 | 定義名の文字、`.` の扱い、比べ方、使えない文字、予約語 | Model、Syntax | `Name::new`、`rules/name-invalid`、`rules/name-reserved` | − |
| 4.1, 4.5, 4.6 | 固定の文字列、引用＋文脈、アンカーID | Syntax、Model | `Atom::Text`・`Atom::Quote`、`Condition::Anchor` | − |
| 4.2, 4.3 | 正規表現とその範囲 | RegexScope | `regex_scope::check`、`rules/regex-syntax`・`rules/regex-unsupported` | − |
| 4.4 | 文字クラスの略記、数字の桁数と範囲 | Model、Syntax | 組み込みの名前の参照と `Repeat` | − |
| 4.7, 4.14 | ブロックの種類、知らない種類 | Syntax、CoreAdditions | `Condition::Block`、`BlockKind::NAMES`、`rules/unknown-block` | − |
| 4.8 | メタデータの条件 | Syntax、Model | `Condition::Meta` | − |
| 4.9, 4.10 | 大文字と小文字、表記ゆれ | Syntax、Model | `Condition::Fold` | − |
| 4.11, 4.12, 4.13 | 前後の肯定の条件を持たない、2通りに書けない、英語の1通り | Syntax、SpecDocument | 条件の表、「マッチの部品」 | − |
| 5.1, 5.2, 5.6 | 定義名の参照、並び・選択・繰り返し、属性の条件 | Syntax、Model | `Atom::Reference`、`Pattern`、`Repeat`、`AttributeTest` | − |
| 5.3 | 近接 | SpecDocument、Model | `any{0,N}` | − |
| 5.4, 5.5, 5.8 | 差、含む・中にある・前後にあるとその否定、前後の除外 | Syntax、Model | `Condition::In` ほか | − |
| 5.7, 5.9, 5.10 | ラベル、ないラベル、同じラベル | Syntax | `Item::label`、`rules/label-unknown`、`rules/label-duplicate` | − |
| 6.1, 6.2, 6.3, 6.4 | 範囲と何回目か、間隔・出現数・ブロックの何番目か、用語グループ、未一致の検出 | Syntax、Model | `Condition::Scope`・`Nth`・`Count`・`Interval`・`BlockNth`・`Group`・`Expect` | − |
| 6.5, 6.6, 6.7 | 括弧と会話文、文節の境界、先頭と末尾と長さ | Syntax、Model | `in=bracket`、`Condition::Start`・`End`・`Length` | − |
| 6.8 | 強制と抑止 | Syntax、Model | `Condition::Force`・`Suppress` | − |
| 6.9, 6.10 | 構文木として返す、知らない条件 | Syntax | `rules/unknown-condition`、`rules/condition-value` | − |
| 6.11, 6.12 | 後から足す条件、条件の形 | Syntax、Model | `キー=値` の形、`RESERVED` | − |
| 7.1, 7.2, 7.3, 7.6, 7.10 | 属性の並び、値のない属性、引用符、情報、部品だけの定義 | Syntax、Model | `Content`、`ContentItem` | − |
| 7.4, 7.5 | 指示と情報に分ける、指示の名前の表 | Model、CoreAdditions | `Content::instructions`・`info`、`INSTRUCTIONS` | − |
| 7.7, 7.8, 7.9 | 指示の値の形、形の誤り、同じ名前の属性 | Syntax | `rules/attribute-value`、`rules/attribute-duplicate` | − |
| 7.11, 7.12 | 優先度 | Model、Overlay | `Content::priority`、`Entry::priority` | − |
| 8.1, 8.2, 8.3 | 用語と表記ゆれ、辞書にまとめる、表記ごとの情報 | SpecDocument、Syntax | 選択と参照。表記ごとの属性の記法は持たない | − |
| 8.4 | 英数字の語の境界 | Syntax、Model | `Condition::Boundary` | − |
| 8.5, 8.6, 8.7 | 本文の属性と語の宣言の参照 | Model、SpecDocument | `body.attr`・`body.word` と `AttributeTest` | − |
| 9.1, 9.4, 9.6, 9.9 | 最後の定義が有効、無効化、無効の後の定義、前の定義を残す | Overlay | `Entry::previous`、`EntryState` | 重ね合わせの手順 |
| 9.2, 9.3, 9.5, 9.7, 9.10 | 自分の名前と、ほかの名前の解決 | Overlay | `Target`、`rules/self-reference-without-previous` | 重ね合わせの手順 |
| 9.8 | マッチだけが空 | Syntax | `rules/empty-match` | − |
| 10.1 | 指定の行 | Syntax | `LineKind::Include`・`NoInherit`、`rules/directive-syntax` | − |
| 10.2, 10.3, 10.4, 10.8, 10.9 | include を同じ層に入れる、相対パス、入れ子、2回目、根の外 | RuleSet、Source | `RuleSet::layer_files`、`RuleSource::resolve` | 定義の一覧を作る |
| 10.5, 10.6, 10.7 | 循環、ない取り込み先、絶対パスと `\` | RuleSet、Source | `rules/include-cycle`・`include-missing`・`include-path` | 定義の一覧を作る |
| 10.10, 10.11 | 継承を止める、組み込みと出力の設定は止めない | RuleSet | `RuleSet::stops` と `Project::inheritance` | 定義の一覧を作る |
| 10.12, 10.13 | 効かない指定、2回目の指定 | RuleSet | `rules/no-inherit-ineffective`・`no-inherit-duplicate` | − |
| 11.1, 11.2, 11.3, 11.4 | 層の順、include は同じ層、両方の役は別の層、層の情報 | Overlay | `DefinitionList::layers`、`Entry::layer`・`kind` | 重ね合わせの手順 |
| 11.5 | 出どころ | Overlay | `Entry::origin` | − |
| 11.6, 11.8, 11.9 | 依存の順、循環、自分の名前は循環にしない | Overlay | `DefinitionList::order`、`rules/reference-cycle` | 重ね合わせの手順 |
| 11.7, 11.14 | 未定義の名前、中身のない組み込みの名前 | Overlay | `rules/undefined-name`、`Target::BuiltinWithoutBody` | 重ね合わせの手順 |
| 11.10 | 評価できない定義の印 | Overlay | `Entry::evaluable` | 重ね合わせの手順 |
| 11.11, 11.12 | 同じ入力から同じ結果、同じ列に同じ一覧 | Overlay、RuleSet | `BTreeMap` と重ねた順、列ごとの結果の使い回し | − |
| 11.13 | 判定しない | Overlay | 層と優先度を返すだけ | − |
| 12.1, 12.2, 12.3, 12.4, 12.10 | 正規化した1行、同じ行、往復、表せない定義 | Writer | `format_definition` | − |
| 12.5, 12.8, 12.9 | 末尾に足す、改行を合わせる、改行を補う | Writer | `append_line` | − |
| 12.6, 12.7, 12.11, 12.12 | 1行を差し替える、ほかの行を変えない、見つからない行 | Writer | `replace_line` | − |
| 12.13 | 正規化の形かどうか | Syntax | `DefinitionLine::canonical` | − |
| 13.1, 13.2, 13.3, 13.4 | 行ごとの誤り、読み続ける、位置、説明の文 | Syntax、Codes | `parse_file`、`codes` | − |
| 13.5, 13.6, 13.7, 13.9, 13.10 | 検査の対象、報告する誤り、区分と形式、本文を読まない、使われないファイル | RulesCheck | `check::rules::check` | − |
| 13.8 | 同じ誤りは1回 | RulesCheck | 種別・パス・範囲・説明が同じ報告を1つにする | − |
| 13.11 | 対象を絞ったときの報告 | Scoping | `scoped(…, keep)`、`rules::affecting` | − |
| 14.1, 14.2, 14.3, 14.4 | 一覧に指定と include を反映、JSON の項目 | ListIntegration | `RulesEntry`、`included_from` | − |
| 14.5 | 一覧のコマンドの報告 | ListIntegration | `LIST_CODES` | − |
| 14.6, 14.7 | 利用者向けの文書 | UserDocs | `doc/プロジェクトの構成とCLI.md` ほか | − |

## Components and Interfaces

| Component | Domain/Layer | Intent | Req Coverage | Key Dependencies (P0/P1) | Contracts |
|-----------|--------------|--------|--------------|--------------------------|-----------|
| Codes | kotomaki-rules | `rules/…` の種別と重さの表 | 13.3, 13.4, 13.7 | core report (P0) | Service |
| Model | kotomaki-rules | 構文木の型と、名前の一覧 | 1.9, 3, 5, 6, 7, 8 | core model names (P1) | Service |
| RegexScope | kotomaki-rules | 正規表現の範囲の確認 | 4.2, 4.3 | regex-syntax (P0) | Service |
| Syntax | kotomaki-rules | 1行と1ファイルの読み取り | 2, 3, 4, 5, 6, 7, 8, 9.8, 10.1, 12.13, 13.1〜13.4 | Model, RegexScope, Codes (P0) | Service |
| Writer | kotomaki-rules | 正規化した書き出しと、行の追加・差し替え | 12 | Syntax, Model (P0) | Service |
| Source | kotomaki-rules | ファイルを読む口と、include のパスの解決 | 10.3, 10.6, 10.7, 10.9 | core project (P0) | Service |
| RuleSet | kotomaki-rules | ファイルの読み込み、include の展開、`stops` | 10, 11.2, 11.12 | Source, Syntax (P0) | Service, State |
| Overlay | kotomaki-rules | 層の重ね合わせ、名前の解決、依存の順 | 9, 11 | Model, Codes (P0) | Service |
| CoreAdditions | kotomaki-core | 公開の項目を5つ足す（`ResolveError` を含む） | 4.7, 4.14, 7.5, 10.3, 10.7, 13.5 | − | Service |
| RulesCheck | kotomaki | 注釈の検査 | 13.5〜13.10 | RuleSet (P0) | Batch |
| Scoping | kotomaki | 対象を絞ったときに注釈の報告を残す | 13.11 | RuleSet (P1) | Service |
| ListIntegration | kotomaki | 一覧に指定と include を反映する | 14.1〜14.5 | RuleSet (P0) | API |
| SpecDocument | doc | 文法と意味の仕様書 | 1 | Syntax のテスト (P0) | − |
| UserDocs | doc | 既存の文書の更新 | 14.6, 14.7 | − | − |

### kotomaki-rules

#### Codes

| Field | Detail |
|-------|--------|
| Intent | `rules/…` の種別ごとに重さを固定し、報告を作る |
| Requirements | 13.3, 13.4, 13.7 |

- 種別と重さは「報告の種別」の表のとおりとする。`kotomaki-core` の `lint::Rule` は作る関数が非公開なので、同じ作り方の表を `codes.rs` に書く
- 説明の文は、何が誤りかと、書ける形を含める（例：「`*` は繰り返しに使えません。`{0,}` のように、最小と最大の回数を書いてください」）

```rust
pub struct RuleCode { pub code: Code, pub severity: Severity }
pub const RULE_CODES: &[RuleCode];
```

#### Model

| Field | Detail |
|-------|--------|
| Intent | 定義の構文木。読み取りの結果であり、書き出しの入力である |
| Requirements | 1.9, 3.1, 3.2, 3.3, 5.1, 5.2, 5.6, 5.7, 6.9, 7.4, 7.11, 7.12, 8.7 |

**Responsibilities & Constraints**

- 位置を持たない、値だけの型とする。同じ内容なら `==` で等しい
- `Name` と `AttributeName` は、作るときに文字を確かめる。使えない名前の値は作れない。予約語かどうかは定義名を読むときだけ確かめ、ラベルと `force`・`suppress` の値では確かめない
- 構文木は評価に要る情報をすべて持ち、省略も補完もしない（書かれていない `priority` は 0 として返す）

```rust
pub struct Name(String);
impl Name { pub fn new(text: &str) -> Result<Name, NameError>; pub fn as_str(&self) -> &str; }
pub enum NameError { Empty, InvalidCharacter { at: usize }, InvalidStart, NotNfc }
pub struct AttributeName(String);          // 名前の形でなくてもよい。空は不可

pub struct Definition {
    pub name: Name,
    pub pattern: Option<Pattern>,
    pub conditions: Vec<Condition>,
    pub content: Content,
}
impl Definition { pub fn is_disabling(&self) -> bool; pub fn references(&self) -> Vec<NameUse<'_>>; }
pub struct NameUse<'a> { pub name: &'a Name, pub role: NameRole }
pub enum NameRole { Part, Condition, Existence, InheritContent }

pub struct Pattern { pub branches: Vec<Sequence> }
pub struct Sequence { pub items: Vec<Item> }
pub struct Item { pub atom: Atom, pub repeat: Option<Repeat>, pub label: Option<Name> }
pub enum Atom {
    Text(String),
    Regex(String),
    Reference { name: Name, filter: Vec<AttributeTest> },
    Group(Box<Pattern>),
    Quote { prefix: String, exact: String, suffix: String },
}
pub struct Repeat { pub min: u32, pub max: Option<u32> }
pub struct AttributeTest { pub name: AttributeName, pub value: Option<String> }

pub enum Condition {
    Fold(Fold), Boundary(Boundary),
    In(Atom), NotIn(Atom), Has(Atom), NotHas(Atom),
    Before(Atom), NotBefore(Atom), After(Atom), NotAfter(Atom),
    NotPrecededBy(Atom), NotFollowedBy(Atom),
    Start(StartEdge), End(EndEdge), Length(NumberRange),
    Block(&'static str), Level(u8), Anchor(String), Meta(Vec<AttributeTest>),
    Scope(Scope), Nth(Nth), Count(NumberRange), Interval(NumberRange), BlockNth(Nth),
    Group(GroupKind), Expect(Expectation),
    Force(Name), Suppress(Name),
}
pub enum Fold { Case, Kana, LongVowel, Variant }
pub enum Scope { Document, Part, Chapter, Section, Scene }
pub enum Nth { Exactly(u32), From(u32), Last }
pub struct NumberRange { pub min: Option<u32>, pub max: Option<u32> }

pub struct Content { pub items: Vec<ContentItem> }
pub enum ContentItem {
    Inherit,
    Instruction { instruction: Instruction, target: Option<Name> },
    Info { name: AttributeName, value: String, target: Option<Name> },
    Priority(i32),
}
pub enum Instruction {
    Class(Vec<String>), Ruby(Option<Vec<String>>), Kenten, Tcy, Nobreak,
    Index(Option<String>), Abbr(Option<String>),
}
impl Content {
    pub fn instructions(&self) -> impl Iterator<Item = (&Instruction, Option<&Name>)>;
    pub fn info(&self) -> impl Iterator<Item = (&AttributeName, &str, Option<&Name>)>;
    pub fn priority(&self) -> i32;
    pub fn inherits(&self) -> bool;
}

pub const RESERVED: [&str; 10];           // when、speaker、指示の7つ、priority
pub const BUILTIN_NAMES: &[&str];
```

- `Boundary`・`StartEdge`・`EndEdge`・`GroupKind`・`Expectation` は、条件の表の値をそのまま並べた列挙である
- `Condition::Block` の値は `BlockKind::NAMES` の要素を指す

**Implementation Notes**

- Integration: `rule-matching` と `rule-context` は、この型を読んで評価する。型は `#[non_exhaustive]` にせず、条件を足したときに利用する側のコンパイルが止まるようにする
- Risks: 条件を足すと、利用する側を直す必要がある。Revalidation Triggers に挙げた

#### RegexScope

| Field | Detail |
|-------|--------|
| Intent | 正規表現が「正規表現の範囲」に収まるかを確かめる |
| Requirements | 4.2, 4.3 |

```rust
pub fn check(source: &str) -> Result<(), Vec<RegexProblem>>;
pub struct RegexProblem { pub code: RuleCode, pub range: Range<usize>, pub message: String }
```

- `regex_syntax::ast::parse::Parser` で構文木を作る。誤りの位置（`Span` のバイトの位置）を、正規表現の中の範囲として返す。`UnsupportedLookAround` と `UnsupportedBackreference` は `rules/regex-unsupported`、ほかの誤りは `rules/regex-syntax` にする。`hir` に直すときの誤り（知らない `\p{…}` の名前など）も `rules/regex-syntax` にする
- 構文木をたどり、範囲にない構文を `rules/regex-unsupported` にする。一覧は言巻が持ち、crate の文法の全体を「使える範囲」にはしない
- 空の文字列に一致しうるかは、`regex_syntax::hir` に直して最小の長さで確かめる
- `\/` は `regex-syntax` がそのまま受け取るので、中身を変えずに渡す

#### Syntax

| Field | Detail |
|-------|--------|
| Intent | 注釈ファイルを行ごとに読み、構文木と報告を返す |
| Requirements | 2.1〜2.14, 3.4, 3.5, 4.1〜4.14, 5.1〜5.10, 6.1〜6.12, 7.1〜7.10, 8.1〜8.7, 9.8, 10.1, 12.13, 13.1〜13.4 |

**Responsibilities & Constraints**

- 1行を読む関数は、ほかの行を見ない。誤りのある行は `Invalid` になり、定義として扱わない。足りない部分を補って読まない
- 1行の誤りは、見つけた最初の1つを報告する。欄を区切れた行では、欄ごとに最初の1つを報告する
- 位置は `LineIndex` で作る。改行は LF・CRLF・単独の CR、列は Unicode スカラー値、先頭の BOM は数えない

**Dependencies**

- Outbound: Model、RegexScope、Codes (P0)
- External: `kotomaki_core::report`、`kotomaki_core::model::{INSTRUCTIONS, BlockKind}` (P0)

**Contracts**: Service [x]

##### Service Interface

```rust
pub fn parse_file(path: &ProjectPath, bytes: &[u8]) -> RuleFile;
pub fn parse_line(line: &str) -> Result<LineKind, Vec<LineProblem>>;

pub struct RuleFile {
    pub text: String,                      // 読んだ中身（BOM を含む）。範囲を位置に直すときに使う
    pub lines: Vec<ParsedLine>,
    pub reports: Vec<Report>,
    pub newline: Newline,                  // ファイルの最後の改行。なければ Lf
    pub ends_with_newline: bool,
}
pub struct ParsedLine { pub number: usize, pub range: TextRange, pub kind: LineKind }
pub enum LineKind {
    Blank,
    Comment,
    Include(IncludeLine),
    NoInherit,
    Definition(Arc<DefinitionLine>),
    Invalid,
}
pub struct IncludeLine { pub path: String, pub path_range: Range<usize> }
pub struct DefinitionLine {
    pub definition: Definition,
    pub fields: FieldRanges,               // 定義名・マッチ・注釈内容の、行の中のバイトの範囲
    pub uses: Vec<Range<usize>>,           // 使っている名前の、行の中のバイトの範囲。Definition::references() と同じ順
    pub canonical: bool,
}
pub struct LineProblem { pub code: RuleCode, pub range: Range<usize>, pub message: String }
pub enum Newline { Lf, CrLf, Cr }
```

- `overlay` は、`ParsedLine::range` の始まりに `fields` と `uses` の範囲を足し、`RuleFile::text` の `LineIndex` で `TextRange` に直す。`Definition` は位置を持たないままである
- Preconditions: `parse_line` の `line` は改行を含まない
- Postconditions: `parse_file` は、UTF-8 として読めなければ `text` と `lines` を空にし、`rules/invalid-utf8` を1つ返す。`reports` は `sort_reports` の順である。`canonical` は、`render` の結果（`format_definition` が返す行と同じ）が行と同じときだけ真になる
- Invariants: 同じバイト列からは、同じ結果を返す

**Implementation Notes**

- Integration: `lsp-server` は `parse_line` を1行ずつ呼ぶ。`RuleSet` は `parse_file` を呼ぶ
- Validation: 仕様書の例、ゴールデンテスト、往復のテスト
- Risks: 文法の定義（EBNF）と実装の食い違い。仕様書のコードブロックを読むテストで見つける

#### Writer

| Field | Detail |
|-------|--------|
| Intent | 定義を正規化した1行にし、既存の文字列に1行だけを足す・差し替える |
| Requirements | 12.1〜12.12 |

**Contracts**: Service [x]

```rust
pub fn format_definition(definition: &Definition) -> Result<String, FormatError>;
pub fn format_include(path: &str) -> Result<String, FormatError>;
pub fn append_line(text: &str, line: &str) -> String;
pub fn replace_line(text: &str, target: LineTarget<'_>, line: &str) -> Result<String, EditError>;

pub struct LineTarget<'a> { pub line: usize, pub name: &'a Name }
pub enum FormatError { NotRepresentable(Vec<LineProblem>) }
pub enum EditError { LineNotFound, NotADefinition, NameMismatch }
```

- 行を組み立てる処理は、非公開の `render` に置く。`syntax` は `canonical` を求めるために `render` だけを使い、`writer` を使わない（`syntax` と `writer` が互いに呼び合う形を避ける）
- `format_definition` は、`render` で行を作った後に `parse_line` で読み、渡された定義と等しいかを比べる。読めないか、違う定義になれば `NotRepresentable` を返す（指示の値の形の誤り、範囲の外の正規表現、空の文字列の部品など）
- `append_line` は、`text` の最後の改行と同じ改行で行を足す。`text` に改行が1つもなければ LF を使う。`text` が改行で終わっていなければ、先に改行を補う。空の `text` には、行と LF だけを書く
- `replace_line` は、`target.line` の行が `target.name` の定義であるときだけ、その行の中身を差し替える。その行の改行と、ほかの行のバイトは変えない。そうでなければ `text` を変えずにエラーを返す
- どの関数もファイルを読み書きしない。ファイルに書くのは利用する側である（`kotomaki` のコマンドは、プロジェクトのファイルを変えない約束を保つ）
- `line` に渡す文字列は、`format_definition` か `format_include` の結果とする

#### Source

| Field | Detail |
|-------|--------|
| Intent | 注釈ファイルを読む口と、include のパスの解決 |
| Requirements | 10.3, 10.6, 10.7, 10.9 |

```rust
pub trait RuleSource {
    fn read(&self, path: &ProjectPath) -> io::Result<Vec<u8>>;
    fn resolve(&self, folder: &ProjectPath, relative: &str) -> Result<ProjectPath, ResolveError>;
}
pub struct FsRuleSource<'a> { /* &'a Project */ }
pub use kotomaki_core::project::ResolveError;
```

- `FsRuleSource` は `Project::real_path` で読み、`Project::resolve_file` でパスを解決する。出力の設定のパスと同じ調べ方になる
- 根の外のファイルは、`../` で始まる `ProjectPath` になる。絶対パスは解決の前にエラーになる

#### RuleSet

| Field | Detail |
|-------|--------|
| Intent | プロジェクトの注釈ファイルを1度だけ読み、include を展開し、継承を止める指定の集合を返す |
| Requirements | 10.2〜10.13, 11.2, 11.12 |

**Responsibilities & Constraints**

- 入口のファイルは、プロジェクトの中のすべての `_kotomaki.rules`（`Project::inherited_rules`）と、渡された出力の設定の注釈ファイルである。そこから取り込まれるファイルを、たどれるだけ読む。どこからも取り込まれない `.rules` は読まない
- include の展開は入口のファイルごとに行い、取り込みの行の並び（`IncludeSite` の列）を残す
- `stops` に入るのは、`Project::inherited_rules` にあるファイルに直接書かれた `@no-inherit` だけである。`Project::inherited_rules` にないファイル（取り込まれただけのファイル、出力の設定だけで選ばれたファイル）の `@no-inherit` は `rules/no-inherit-ineffective` にする。1つのファイルの2つ目からは `rules/no-inherit-duplicate` にする

**Contracts**: Service [x] / State [x]

```rust
impl RuleSet {
    pub fn load(project: &Project, source: &dyn RuleSource, editions: &[&EditionLayers], builtin: Option<RuleFile>) -> RuleSet;
    pub fn stops(&self) -> &BTreeSet<ProjectPath>;
    pub fn layer_files(&self, entry: &ProjectPath) -> &[LayerFile];
    pub fn file(&self, path: &ProjectPath) -> Option<&RuleFile>;
    pub fn reports(&self) -> Vec<Report>;
    pub fn definitions(&mut self, chain: &[Layer]) -> Arc<DefinitionList>;
}
```

`LayerFile { path, includes: Vec<IncludeSite> }` と `IncludeSite { file, line, range }` は `overlay` に置く。`ruleset` は `overlay` を使い、逆向きには使わない。

- `layer_files` は、入口のファイル、そこから取り込まれたファイル、の順に並べる。取り込まれたファイルは、取り込みの行の位置の順で、深さを優先して並ぶ。`includes` が空なら入口のファイルである
- `reports` は、読めないファイル、文法の誤り、include の誤り、`@no-inherit` の警告を返す。継承の列によって変わる報告（未定義の名前など）は含まない
- State: `definitions` の結果を、継承の列を鍵にして持つ。`load` の後は、ファイルを読み直さない
- 組み込みの層は、読み取った注釈ファイル（`RuleFile`）として `load` に渡す。`rule-matching` が中身を入れるまでは `None` を渡す。`None` のときも、組み込みの名前の一覧にある名前への参照はエラーにならない
- include の誤り：パスが絶対パスか `\` か制御文字を含むか `.rules` で終わらなければ `rules/include-path`、ファイルがなければ `rules/include-missing`、取り込みの途中のファイルなら `rules/include-cycle`（`related` に、循環するファイルを取り込みの順に並べる）。どれも include の行に付け、その行を取り込まない

#### Overlay

| Field | Detail |
|-------|--------|
| Intent | 継承の列から、重ねた結果の定義の一覧を作る |
| Requirements | 9.1〜9.7, 9.9, 9.10, 11.1〜11.14 |

**Contracts**: Service [x]

```rust
pub struct DefinitionList {
    pub layers: Vec<LayerInfo>,            // 番号 0 は組み込みの層
    pub entries: Vec<Entry>,               // 重ねた順。定義し直される前の定義も含む
    pub order: Vec<EntryId>,               // 有効な定義。参照される側が先
    pub reports: Vec<Report>,
}
pub struct LayerInfo { pub kind: LayerKind, pub files: Vec<LayerFile> }
pub enum LayerKind { Builtin, Folder, Edition }
pub struct EntryId(pub u32);
pub struct Entry {
    pub definition: Arc<DefinitionLine>,
    pub origin: Origin,
    pub layer: u32,
    pub kind: LayerKind,
    pub priority: i32,
    pub previous: Option<EntryId>,
    pub state: EntryState,
    pub evaluable: bool,
    pub references: Vec<Resolved>,
}
pub struct Origin { pub file: Option<ProjectPath>, pub line: usize, pub fields: FieldTextRanges, pub includes: Vec<IncludeSite> }
pub enum EntryState { Effective, Redefined, Disabling }
pub struct Resolved { pub name: Name, pub role: NameRole, pub target: Target }
pub enum Target { Entry(EntryId), Nothing, BuiltinWithoutBody, Undefined }
impl DefinitionList { pub fn effective(&self, name: &str) -> Option<&Entry>; }
```

- 層の順は、組み込み、フォルダの継承（根に近い順）、出力の設定である。継承の列に同じファイルが2回あれば、2つの層になる
- `Origin::file` は、組み込みの層の定義では `None` になる。`FieldTextRanges` は、定義名・マッチ・注釈内容の、ファイルの中の範囲（`TextRange`）である
- `EntryState::Disabling` は、マッチと注釈内容の両方が空の定義である。その名前の最後の定義が `Disabling` なら、その名前への参照は `Target::Nothing` になる
- 自分の名前の参照は `previous` を指す。`previous` が `Disabling` なら `Target::Nothing` になる。`previous` がないときは、その名前が組み込みの名前の一覧にあり、組み込みの層が渡されていなければ `Target::BuiltinWithoutBody`、そうでなければ `rules/self-reference-without-previous` になる（`line_start_prohibited : line_start_prohibited not-in=("ー" | "ッ") :` が、中身が入る前からエラーにならない）
- `evaluable` は、その定義に未定義の名前・前のない自分の名前・循環・引き継いだ属性が指すラベルの欠けのどれかがあるとき、または `evaluable` が偽の定義を参照しているときに偽になる
- 報告：`rules/undefined-name`（参照の位置）、`rules/reference-cycle`（循環に入る定義ごとに1つ。`related` に、循環する定義を参照の順に並べる）、`rules/self-reference-without-previous`、`rules/label-unknown`（引き継いだ属性が指すラベルが、この定義のマッチにないとき。引き継ぎの名前の位置）
- 値がぶつかったときの判定はしない。`layer`・`kind`・`priority` を返すだけである
- 並びはすべて、重ねた順か `BTreeMap` の順で決める。`HashMap` の順に頼らない

### kotomaki-core

#### CoreAdditions

| Field | Detail |
|-------|--------|
| Intent | `kotomaki-rules` が使う項目を公開する。既存の動きは変えない |
| Requirements | 4.7, 4.14, 7.5, 10.3, 10.7, 13.5 |

```rust
// model
pub const INSTRUCTIONS: [&str; 7];                       // markdown/extensions.rs から移す
impl BlockKind { pub const NAMES: &'static [&'static str]; }
// project
impl Project {
    pub fn inherited_rules(&self) -> impl Iterator<Item = &ProjectPath>;
    pub fn resolve_file(&self, folder: &ProjectPath, relative: &str) -> Result<ProjectPath, ResolveError>;
}
pub enum ResolveError { Absolute, Backslash, Missing }
```

- `BlockKind::NAMES` は、`name()` が返す名前のすべてである。テストで、どの種類の `name()` も `NAMES` にあることを確かめる
- `inherited_rules` は、列挙で見つかった `_kotomaki.rules` を、パスの順に返す。本文のファイルがないフォルダのものも含む
- `resolve_file` は、`edition_layers.rs` の `find_file` を、起点のフォルダを受け取る形に広げたものである。フォルダの一覧にある名前だけをつなぐので、リンク、フォルダ、大文字と小文字だけが違う名前は `Missing` になる。出力の設定のパスは、根を起点にして同じ関数を通す（出力の設定では、今までどおり `Absolute` を `layout/edition-path-absolute` に、`Backslash` と `Missing` を `layout/edition-file-missing` にし、報告の文は変えない。絶対パスかを先に調べるので、`\` で始まるパスは `Absolute` になる）

### kotomaki

#### RulesCheck

| Field | Detail |
|-------|--------|
| Intent | プロジェクトの注釈ファイルを検査する |
| Requirements | 13.5, 13.6, 13.7, 13.8, 13.9, 13.10 |

**Contracts**: Batch [x]

- Trigger: `kotomaki check`。`CHECKS` に `rules::check` を足す。型は `fn(&Project) -> Vec<Report>` のままである
- Input: すべての出力の設定の注釈ファイルを入口に足して `RuleSet::load` を呼ぶ。組み込みの層は渡さない（`rule-matching` が入るまで）
- Output: `RuleSet::reports` と、継承の列ごとの `DefinitionList::reports` を合わせる。継承の列は、本文のファイルごとに、出力の設定なしと、出力の設定のそれぞれについて作る。同じ列は1度だけ調べる
- 種別・パス・範囲・説明が同じ報告は1つにする。継承の列によって変わる報告（`rules/undefined-name`・`rules/reference-cycle`・`rules/self-reference-without-previous`・重ね合わせの `rules/label-unknown`）には、その誤りが起きる最初の本文のファイルを `related` に1つ付ける（本文の順、出力の設定なしが先）
- 本文のファイルがないフォルダの `_kotomaki.rules` は、文法と include だけを検査する。重ねる列がないので、名前の解決は調べない
- Idempotency: ファイルを変えない。同じ入力から同じ報告を返す

#### Scoping

| Field | Detail |
|-------|--------|
| Intent | 対象を絞ったときに、対象の本文に効く注釈ファイルの報告を残す |
| Requirements | 13.11 |

```rust
pub(crate) fn scoped(reports: Vec<Report>, target: &ProjectPath, keep: &BTreeSet<ProjectPath>) -> Vec<Report>;
pub(crate) fn affecting(opened: &Opened, editions: &[&EditionLayers]) -> BTreeSet<ProjectPath>;   // rules.rs
```

- `in_scope` に「報告のパスが `keep` にあれば残す」を足す。今までの規則は変えない。検査の関数は対象を受け取らないので、残したファイルの報告には、対象の外の本文でしか起きない誤りも含まれる（見落とすより安全な側として受け入れる）
- `affecting` は、対象の中の本文のファイルの継承の列（渡された出力の設定ごと）に入る注釈ファイルと、そこから取り込まれるファイルの集合を返す。対象が根のときは、空の集合を返す（根ではすべての報告が残る）
- `check` はすべての出力の設定を、`list` は選んだ出力の設定を渡す

#### ListIntegration

| Field | Detail |
|-------|--------|
| Intent | 一覧に、継承を止める指定と include を反映する |
| Requirements | 14.1, 14.2, 14.3, 14.4, 14.5 |

**Contracts**: API [x]

- `list.rs` は `RuleSet::load` を呼び、`stops` を `Project::inheritance` に渡す。列の要素ごとに `layer_files` を引き、取り込まれたファイルを取り込む側の後に並べる。`--edition` を付けないときは、出力の設定の注釈ファイルを読まない

```rust
#[derive(Serialize)]
pub(crate) struct RulesEntry {
    pub(crate) path: ProjectPath,
    pub(crate) origin: LayerOrigin,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) included_from: Option<ProjectPath>,
}
```

| 形式 | 取り込まれたファイルの出し方 |
|---|---|
| JSON | `rules` の要素に `included_from`（直接取り込んでいるファイルのパス）を足す。`origin` は、入口のファイルと同じ値にする。取り込まれていない要素では省く。`path`・`origin` の意味と、`version` は変えない |
| 人が読む形式 | `  注釈  人物.rules（_kotomaki.rules から取り込み）`。出力の設定の層では、`（出力の設定、判型/文庫.rules から取り込み）` |

- 一覧のコマンドが出す注釈の報告は、`rules.rs` の `LIST_CODES`（`rules/invalid-utf8`・`rules/unreadable-file`・`rules/directive-syntax`・`rules/include-cycle`・`rules/include-missing`・`rules/include-path`）だけである。定義の行の誤りと、`@no-inherit` の警告は出さない
- エラーの報告があれば、終了コードは今までどおり 1 になる。読めたファイルだけで一覧を作る

### doc

#### SpecDocument

- `doc/言巻_注釈ルール文法.md` に、この文書の「文法」の節、意味（定義し直し、名前の解決、include、層、優先度）、`research.md` 11.2 の比較表と採否の理由、独自の記法を採る理由、未決定の事項を書く
- 注釈ファイルの例は、言語の名前を `rules` にしたコードブロックに書く。誤りの例は `rules-error` に書く。`tests/spec_examples.rs` は読み取りだけを行い（重ね合わせはしない）、`rules` のブロックに報告が1つもないことと、`rules-error` のブロックの定義と指定の行がすべて報告になることを確かめる
- EBNF は W3C の記法で書く。EBNF から読み取りを生成はしない。食い違いは、例のテストと往復のテストで見つける

#### UserDocs

- `doc/プロジェクトの構成とCLI.md`：「注釈と CSS の中身はどのコマンドも読まない」「重ねた結果は計算しない」「まだ読み取らない」を、この spec の動きに直す。報告の種別の区分を3つにし、`rules` の種別の表（種別、重さ、意味）を足す。JSON の項目の表に `included_from` を足し、`rules` の配列の要素の数が層の数と一致しなくなることを書く。対象を絞ったときに、効く注釈ファイルの報告が残ることを書く
- `README.md` の crate の表と、`.kiro/steering/structure.md` の `kotomaki-rules` の説明を直す。`.kiro/steering/tech.md` の「まだ決まっていない技術」から、1行の書式の項目を外す

## Data Models

### Domain Model

```mermaid
erDiagram
    RuleSet ||--o{ RuleFile : reads
    RuleFile ||--o{ ParsedLine : has
    ParsedLine ||--o| DefinitionLine : is
    DefinitionLine ||--|| Definition : holds
    DefinitionList ||--o{ LayerInfo : has
    DefinitionList ||--o{ Entry : has
    Entry }o--|| DefinitionLine : refers
    Entry }o--o| Entry : previous
    Entry ||--o{ Resolved : references
```

- `Definition` は値である。同じ `DefinitionLine` が、継承の列ごとの複数の `Entry` から参照される
- `Entry` は1つの `DefinitionList` の中だけで意味を持つ。`EntryId` はその一覧の `entries` の番号である
- 不変の条件：`order` に入るのは `state` が `Effective` の定義だけである。`previous` は、同じ名前の、より前の `Entry` を指す

### 報告の種別

| 種別 | 重さ | 意味 |
|---|---|---|
| `rules/invalid-utf8` | エラー | 注釈ファイルを UTF-8 として読めない |
| `rules/unreadable-file` | エラー | 注釈ファイルを開けない |
| `rules/syntax` | エラー | 定義の行が文法に合わない（欄の数、使えない記号、エスケープ、後ろのコメントなど） |
| `rules/directive-syntax` | エラー | 指定の行が文法に合わない |
| `rules/name-invalid` | エラー | 定義名・ラベル・属性の名前に使えない文字がある |
| `rules/name-reserved` | エラー | 定義名が予約語（`when`・`speaker`・指示の名前・`priority`）である |
| `rules/regex-syntax` | エラー | 正規表現の書き方に誤りがある |
| `rules/regex-unsupported` | エラー | 正規表現が範囲の外の機能を使っている |
| `rules/unknown-block` | エラー | 知らないブロックの種類の名前である |
| `rules/unknown-condition` | エラー | 知らない条件のキーか、予約されたキーである |
| `rules/condition-value` | エラー | 条件の値が形に合わない、一緒に書く条件がない、同じ条件を2回書いている |
| `rules/label-unknown` | エラー | 注釈内容か、引き継いだ属性が、マッチにないラベルを指している |
| `rules/label-duplicate` | エラー | 同じラベルを2回付けている。繰り返しの中に付けている |
| `rules/attribute-value` | エラー | 指示・情報・優先度の値が形に合わない |
| `rules/attribute-duplicate` | エラー | 同じ名前の属性を2回書いている |
| `rules/empty-match` | エラー | マッチが空で、注釈内容が空でない |
| `rules/self-reference-without-previous` | エラー | 自分の名前を参照しているが、1つ前の定義がない |
| `rules/undefined-name` | エラー | 参照した名前の定義がなく、組み込みの名前でもない |
| `rules/reference-cycle` | エラー | 定義の参照が循環している |
| `rules/include-path` | エラー | include のパスが絶対パスか、`\` か制御文字を含むか、`.rules` で終わらない |
| `rules/include-missing` | エラー | 取り込み先のファイルがない |
| `rules/include-cycle` | エラー | 取り込みが循環している |
| `rules/no-inherit-ineffective` | 警告 | 継承を止める指定が、効かないファイルに書かれている |
| `rules/no-inherit-duplicate` | 警告 | 継承を止める指定が、1つのファイルに2回以上書かれている |

## Error Handling

### Error Strategy

- **行の誤り**：その行だけを落とし、残りを読み続ける。落とした行が定義し直しなら、前の定義が有効なまま残る
- **ファイルの誤り**（UTF-8 でない、開けない）：そのファイルの定義を1つも返さない。層と、ほかのファイルは読み続ける
- **include の誤り**：その行だけを取り込まない
- **名前の誤り**（未定義、循環、前のない自分の名前）：定義は一覧に残し、`evaluable` を偽にする。参照する定義にも印が伝わる
- **書き出しの誤り**：`Result` で返し、文字列を変えない。報告にはしない
- 設定（`kotomaki.toml`）にエラーがあるときは、今までどおり検査を動かさない
- 処理を止める誤り（`panic`）は使わない。入力がどんなバイト列でも、読み取りは結果を返す

### Monitoring

ログは持たない。誤りはすべて報告として返し、`kotomaki check` の2つの形式で出す。

## Testing Strategy

### Unit Tests

- `lexer`：文字列のエスケープ（6種と、誤ったもの）、正規表現の終わり（`\/` と `\\/`）、全角の空白と空けてある記号がエラーになること、語が2つ続くときだけ空白が要ること（2.8、2.9、2.3）
- `syntax::matching`：条件と定義名の参照の読み分け（`scope` という名前の定義を参照する行と `scope=chapter`）、条件の後ろの部品がエラーになること、表にないキー・`when=`・`speaker=` がエラーになること、一緒に書く条件がないときのエラー（6.10、6.11、6.12）
- `syntax::content`：7つの指示の値の形、同じ名前の属性、ないラベル、`priority=0` のエラー、マッチだけが空の定義、引き継ぎ（7.7〜7.11、5.9、9.8）
- `regex_scope`：先読み・後読み・後方参照・アンカー・フラグ・最短一致・空に一致する正規表現がエラーになり、位置が正規表現の中を指すこと（4.2、4.3）
- `overlay::resolve`：定義し直し、自分の名前、無効化とその後の定義、無効な定義を指す自分の名前、前のない自分の名前（9.1〜9.10）
- `overlay::order`：依存の順が決まった順になること、循環の報告に定義名の並びが入ること、評価できない印が参照する側に伝わること、自分の名前が循環にならないこと（11.6〜11.10）
- `writer`：`append_line` の改行（LF・CRLF・改行なし・空）、`replace_line` がほかの行を1バイトも変えないこと、見つからない行のエラー（12.5〜12.11）

### Integration Tests

- `tests/spec_examples.rs`：仕様書の `rules` のブロックがすべて読め、`rules-error` のブロックがすべてエラーになる（1.8）
- `tests/golden.rs`：`golden/*.rules` を読み、構文木と報告のスナップショット（`.snap`）と比べる。CRLF と BOM の入力は、テストの中で作る（2.7、2.11、13.1〜13.4）
- `tests/roundtrip.rs`：ゴールデンの定義をすべて書き出して読み直し、同じ定義になること。正規化した行は、書き出すと同じ行になること。`canonical` が、書き出した行で真、空白を足した行で偽になること（12.2、12.3、12.4、12.13）
- `tests/overlay.rs`：メモリの上の `RuleSource` で、include を同じ層に入れること、同じ層の2回目を取り込まないこと、循環とない取り込み先、根の外の取り込み、`@no-inherit` が効く場合と警告になる場合、同じファイルが両方の役で入る列、組み込みの名前への参照と、組み込みの名前を自分の名前の参照つきで定義し直した行がエラーにならないこと、同じ列に同じ一覧を返すこと（10.2〜10.13、11.1〜11.5、11.12、11.14）
- `kotomaki-core`：`Project::resolve_file` が、リンク・フォルダ・大文字と小文字の違う名前を `Missing` にすること。出力の設定のパスの報告が変わらないこと

### E2E Tests（`crates/kotomaki/tests/`）

- `check_rules.rs`：文法の誤り・未定義の名前・循環・include の誤り・効かない指定が、人が読む形式と JSON で出ること。同じ行の誤りが、効く本文がいくつあっても1回だけ出ること。どこからも取り込まれない `.rules` を検査しないこと（13.5〜13.10）
- `check_rules.rs`：本文のファイルを対象にしたとき、根の `人物.rules`（取り込まれたファイル）と根の外のファイルの報告が残ること（13.11）
- `list.rs`：`@no-inherit` のあるフォルダで上の `_kotomaki.rules` が消えること、取り込まれたファイルが取り込む側の後に出ること、JSON に `included_from` があり、ほかの項目が変わらないこと、定義の行の誤りを出さないこと（14.1〜14.5）
- `promises.rs`：注釈ファイルのあるプロジェクトで、コマンドがファイルを変えないことと、2回の実行が同じバイト列を返すこと（11.11）

## Performance & Scalability

- 注釈ファイルは1回の実行で1度だけ読む。重ねた結果は継承の列ごとに1度だけ作る。列の種類は「本文のファイルのあるフォルダの数 ×（出力の設定の数 + 1）」を超えない
- 対象を絞ったとき、`check` は注釈ファイルを2度読む（検査と `affecting`）。注釈ファイルは本文より小さいので、まず単純な形にする。遅ければ、`RuleSet` を検査と共有する形に直す
- 読み取りは、行の長さに比例する時間で終わる。正規表現の解析の入れ子は、`regex-syntax` の上限（既定の 250）で止まる

## Migration Strategy

- 既存の利用者のファイルはない（注釈ファイルは、まだどのコマンドも読んでいない）。`_kotomaki.rules` を置いているプロジェクトでは、この版から `kotomaki check` が中身を検査する
- 一覧の JSON は、項目を足すだけなので `version` を変えない
- 公開：`kotomaki-rules` に `kotomaki-core` への依存が、`kotomaki` に `kotomaki-rules` への依存が加わる。`cargo publish --workspace --dry-run` が検査の job にあるので、PR で確かめる

## 設計ディスカッションで決めたこと

2026-12-30 に開発者が承認した。仕様書の「未決定の事項とトレードオフ」には、ここの選ばなかった案と、残る制約を書く。

1. **注釈内容の裸の名前**：定義名と同じなら、1つ前の定義の属性を引き継ぐ。同じ名前の属性を書いたときは、この定義の値を使う。指示の7つの名前と `priority` は定義名に使えない。引き継いだ属性が指すラベルがマッチになければエラーにする。選ばなかった案：引き継ぎに専用の記号を割り当てる
2. **差と前後の条件**：差は `not-in` の1つだけで書く。「前にある・後にある」は同じブロックの中の離れた位置の関係（`before`・`after` とその否定）、除外はすぐ隣の関係（`not-preceded-by`・`not-followed-by`）とする。すぐ隣の肯定の条件は持たない
3. **値の書き方**：値はいつも引用符で囲む。既定と同じ値（`priority=0`）はエラーにする。情報の属性は値を省けない。繰り返しは `{最小,最大}` だけとする。正規表現は、アンカー・フラグ・最短一致・`(?:…)`・集合演算・空に一致するものをエラーにする
4. **組み込みの名前**：ASCII の英語にする。綴りは「予約語と組み込みの名前」の一覧のとおりとする。数の値の範囲（1900〜2099 など）の記法は持たず、正規表現で書く。選ばなかった案：接頭辞でまとめる（`char.kanji` など）
5. **名前に使える文字**：Rust の識別子の規則（UAX #31）に `.` を足す。`-` は使えない。NFC でない名前はエラーにする。選ばなかった案：UTF-8 を無制限に認める、Rust の標準ライブラリの英字と数字の判定を使う
6. **指示の値の形**：「注釈内容」の表のとおりとする。`ruby` はグループごとの読みを `|` で区切り、読みの中に `|` は書けない。モノルビと熟語ルビの区別は、注釈では書かない
7. **文脈の条件の形**：`group=term` を付けた定義を1つの用語として数える（一致がたどる参照のうち、最も外側の `group=term` の定義ごと）。`interval` の単位は論理テキストの文字数とする。アンカーは `anchor="ID"`、メタデータは `meta=[名前="値"]`、強制と抑止は `force=定義名`・`suppress=定義名` とする
8. **指定の行**：`@include "相対パス"` と `@no-inherit` とする。include は `.rules` で終わるパスだけを書ける。フォルダの継承で列に入る `_kotomaki.rules` が別のファイルからも取り込まれているときは、`@no-inherit` を警告しない
9. **検査の報告**：列によって変わる誤りは、すべての列で調べ、同じ報告を1つにして、起きる最初の本文のファイルを `related` に付ける。本文のないフォルダの `_kotomaki.rules` は、文法と include だけを検査する。対象を絞ったときは、`scoped` に効く注釈ファイルの集合を渡す（`project-layout` が作った関数に引数を1つ足す）。選ばなかった案：検査の関数に対象を渡す
10. **一覧の出し方**：JSON に `included_from` を足し、人が読む形式は「（_kotomaki.rules から取り込み）」とする。`rules` の配列は平らなままで、要素の数は層の数と一致しない。選ばなかった案：取り込みを入れ子の配列にする

残る制約は次のとおりである。

- 指示の名前を後から足すと、その名前を情報の属性として書いていたファイルの意味が変わる
- 名前の文字の判定は `unicode-ident` の版の Unicode の表による。新しい文字は、新しい版でだけ名前に使える（使えていた文字が使えなくなることはない）
- 「最も左で最も長い一致」を `rule-matching` の実装で得られるかは、確かめていない
