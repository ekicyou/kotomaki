# Design Document: document-model

## Overview

**Purpose**：この機能は、Markdown で書いた本文を「ブロックの列＋段落ごとの論理テキスト」という共通モデルにし、論理テキストの範囲と元のソースの位置を両方の向きに変換できるようにする。あわせて、1つのファイルか1つの文書で判定できる本文の問題を報告する。

**Users**：共通モデルを読むほかの spec（`rule-language`、`rule-matching`、`html-output`、`incremental-engine`、`lsp-server`）の開発者が、`kotomaki-core` の公開の型を使う。原稿の書き手は、`kotomaki` の検査のコマンドで本文の問題を確かめる。

**Impact**：`kotomaki-core` に、共通モデル（`model/`）・Markdown の読み込み（`markdown/`）・本文のリンター（`lint/`）を足す。`kotomaki`（CLI）には、本文のリンターを検査のコマンドにつなぐ処理（`check/body`）を足す。報告の型、位置の型、`kotomaki.toml` の読み込みは `project-layout` が作り、この spec は使うだけとする。要件文書と steering を、本文の属性の結論に合わせて直す。

### Goals

- どの利用する側も、形式と設定を知らずに、ブロックの種類・論理テキスト・位置の対応を同じ方法で読める。
- 論理テキストの空でないどの範囲からも、ソースの範囲を1つ以上返す。ソースの位置からも、ブロックと論理テキストの位置を返す。
- 技術文書の設定と小説の設定が、同じ種類のブロックと同じ形の論理テキストを返す。
- 同じ入力からは、OS・言語の設定・実行した回によらず、同じモデルと同じ順の報告を返す。
- 本文のリンターの報告を、`project-layout` の報告の型で返し、検査のコマンドがほかの検査と同じ形式で出力できるようにする。

### Non-Goals

- include、条件付き出力、数式、定義リスト、表のセルの結合、自動採番。同じ見た目の文字列は Markdown の標準の規則のとおりに読む。
- pasta DSL、青空文庫形式、小説家になろう形式の読み込み。
- 文書の中の同じ語に属性を付ける照合と、正規化（`rule-matching`）。
- 段落の同一性の推定と、段落ごとに読み直す仕組み（`incremental-engine`）。この spec は、ファイルを単位に読み直せる入口までを作る。
- 共通モデルの要素を HTML のどの要素にするか（`html-output`）。
- 報告の型と位置の型、報告の JSON の形式、本文のファイルを探して並べる処理、`kotomaki.toml` の読み込み、読み方の設定の項目の名前・既定の値・値の検査、検査のコマンドの土台（どれも `project-layout`）。
- UTF-16 の桁の計算。`lsp-server` が、この spec の返すバイト位置から求める。
- 表の列の寄せ（`:---:`）。表示の指定なので、共通モデルに持たない。

## Boundary Commitments

受け持ちは、crate ではなくフォルダで分ける。

### This Spec Owns

- `crates/kotomaki-core/src/model/`：共通モデルの型（ブロックの木、ブロックの種類、インライン要素、文書のメタデータ、本文の属性）、論理テキストと位置の対応の表、文書の組み立て（ファイルをまたぐ節と場面、固定ID の表、参照の解決、語の宣言の一覧）。
- `crates/kotomaki-core/src/markdown/`：Markdown の読み込み（技術文書の設定と小説の設定）と、言巻の拡張の記法（アンカー、図の ID、図のキャプション、本文の属性）。
- `crates/kotomaki-core/src/lint/`：本文のリンターと、その報告の種類の名前（`body/…`）・重さ・説明の文。
- `crates/kotomaki/src/check/body/`：検査のコマンドから本文のリンターを呼ぶ処理。
- 読み方の設定を表す型（`BodyProfile`）。値を受け取る入口だけを持ち、`kotomaki.toml` の項目は持たない。
- 本文の属性の結論に合わせた、要件文書と steering の修正。

### Out of Boundary

- `crates/kotomaki-core/src/report/`（報告の型、位置と範囲の型、バイト位置から行と桁を求める処理）と `crates/kotomaki-core/src/project/`（ファイルの列挙、継承の列、`kotomaki.toml` の読み込み）。`project-layout` が作り、この spec は使うだけで、中のファイルを変えない。例外は `report/position.rs` の `LineIndex` である。長い1行で時間が文字数の2乗になるのを防ぐため、内部の数え方だけを変える。公開の API と結果は変えない。
- `crates/kotomaki/src/` の入口、出力、検査のコマンドの土台。この spec が触るのは、検査を登録する2行だけとする。
- 読み方の設定を `kotomaki.toml` のどの項目に書くか、書いてないときの既定の値（技術文書の設定）、決まった値でないときのエラー。
- 検査の対象を絞ったときに、表示する報告を選ぶ処理。
- 本文の属性と注釈の値がぶつかったときの優先の規則を当てはめること。この spec は属性の種類と位置を返すところまでとする。
- 本文の属性を出力に出すかどうか。相互参照と脚注に表示する番号や題を決めること。
- 桁数のそろっていない番号の付いたファイルの名前の検査。

### Allowed Dependencies

- 外部の crate は、`pulldown-cmark`（既定の機能を切る）と `saphyr`・`saphyr-parser`（どちらも既定の機能を切る）を足す。`saphyr-parser` は `saphyr` が使っている crate で、直接にも使う。使うのは `markdown/` だけとし、公開の API にこれらの型を出さない。
- `kotomaki-core` の中の依存の向きは、`report` → `model` → `markdown` → `lint` とする。前のモジュールは、後ろのモジュールを参照しない。`project` を参照するのは、`kotomaki` の `check/body` だけとする。
- `kotomaki` → `kotomaki-core` の向きだけを許す。
- `kotomaki-core` はネットワークに接続しない。この spec がファイルシステムに触るのは、画像があるかどうかを確かめる `FsAssetLookup` だけとし、読むだけにする。
- `lib.rs`、`Cargo.toml`、検査の登録は、行を足すだけにする（`lib.rs` の先頭の説明は、本文を読めるようになったことに合わせて直す）。ほかの spec が書いた行を変えない。`Cargo.lock` は、後から `main` に入る側が作り直す。
- 実装はすべて、`project-layout` が `main` に入った後に始める。

### Revalidation Triggers

次の変更をしたときは、利用する側の spec が結合を確かめ直す。

- `Block`・`BlockKind`・`Inline`・`InlineKind`・`LogicalText`・`Segment` の項目や意味を変えたとき。種類を足すだけなら確かめ直さなくてよい。
- 論理テキストを作る規則（行をつなぐ規則、置き換える記号、和文の文字の範囲）を変えたとき。一致結果のスナップショットが変わる。
- 論理テキストの位置の単位（UTF-8 のバイト）を変えたとき。
- `body/…` の名前と重さを変えたとき。
- 拡張の記法を変えたとき。`aozora-import` が書き出す Markdown が変わる。
- `project-layout` が `report/` の型の項目を変えたときは、この spec の `lint/` と `check/body` を確かめ直す。

## Architecture

### Existing Architecture Analysis

- `project-layout` は `main` に入っている（60456a2）。`kotomaki-core` に `report/` と `project/` が、`kotomaki` に CLI の土台（`list` と `check`）がある。この spec は、`kotomaki-core` に3つのフォルダを、`kotomaki` に `check/body/` を足す。
- `kotomaki-rules` と `kotomaki-lsp` は、`//!` の見出しだけのひな形である。
- `report/`・`project/`・CLI の土台に求めることと、実際のコードの名前は、「`project-layout` に求めること」の節に書く。

### Architecture Pattern & Boundary Map

```mermaid
graph TB
    subgraph Core[kotomaki-core]
        Report[report 報告と位置の型]
        Project[project ファイルの列と設定]
        Model[model 共通モデル]
        Md[markdown 読み込み]
        Lint[lint 本文のリンター]
    end
    subgraph Cli[kotomaki CLI]
        CheckText[check body]
        Check[検査のコマンドの土台]
    end
    Pulldown[pulldown-cmark]
    Saphyr[saphyr]
    Model --> Report
    Md --> Model
    Md --> Pulldown
    Md --> Saphyr
    Lint --> Model
    Lint --> Report
    CheckText --> Md
    CheckText --> Lint
    CheckText --> Project
    Check --> CheckText
```

`report`・`project`・検査のコマンドの土台は `project-layout` が受け持つ。`model`・`markdown`・`lint`・`check body` がこの spec の受け持ちである。

**Architecture Integration**

- **選んだ形**：モジュールで層に分けるパイプライン。「ファイルを読む（`read_file`）→ 文書に組み立てる（`Document::assemble`）→ 検査する（`lint_document`）」の3段とし、どの段も入力だけで結果が決まる関数にする。
- **形式を足せる入口**：`model` は Markdown を知らない。`markdown` だけがパーサーの型に触る。後の段階で pasta DSL を足すときは、`markdown` と並ぶ読み込みのフォルダを足し、`BlockKind` と `InlineKind` に種類を足す。
- **ファイルを単位にする**：`read_file` は1つのファイルの内容だけで `ParsedFile` を返す。ファイルをまたぐ情報（節、ID の表、参照）は `Document` が別の表で持つ。エディタは、変わったファイルだけを読み直して組み立て直せる。
- **読み込みと検査を分ける**：読み込みは、共通モデルに載らない所見（強調の記号の位置、Setext 形式の見出しなど）を `SyntaxNote` として残す。重さと説明の文を決めるのはリンターだけとする。リンターを別の spec に分けることになっても、境界は `SyntaxNote` と `Document` の2つで済む。
- **steering との整合**：形式の違いをパースの段階で吸収する（`structure.md`）、同じ入力から同じ出力を返す（`tech.md` の決定性）、どれかを選ばずに報告する（`product.md`）を保つ。

**主な決定（理由つき）**

| 決定 | 内容 | 理由 |
|---|---|---|
| パーサー | `pulldown-cmark` 0.13.6 を使い、イベントの列から共通モデルを作る。自作しない | エスケープと文字参照が別々のイベントで返り、論理テキストの1文字ずつをソースに戻せる。CommonMark の規則を作らずに済み、どのテキストでも止まらない（4.15）ことを任せられる |
| 置く場所 | `kotomaki-core` の3つのフォルダに置き、crate も cargo の feature も足さない | 新しい crate は最初の公開の作業が要る。利用する側が形式を知らないことは、モジュールの依存の向きで守る |
| 見出しの `{#id}` | パーサーの機能（`ENABLE_HEADING_ATTRIBUTES`）を使わず、言巻の読み取りで読む | パーサーは ID の文字列だけを返し、ソースの範囲を返さない。ID の重複の報告には範囲が要る。段落の中のアンカーと同じ処理1つで読める |
| front matter | パーサーの機能を使わず、言巻がファイルの先頭から切り出す | パーサーは文書の途中の `---`〜`---` もメタデータにし（10.3 に反する）、BOM の後ろでは読まない |
| 小説の設定 | 技術文書の設定と同じパーサーで読み、段落を行で分け、場面転換を置く | 段落と場面転換のほかの要素が、技術文書の設定と同じ規則になる（6.6、6.10）ことを、作りで保証できる |
| 木の持ち方 | ファイルごとに、ブロックを書かれた順に並べた1本の配列で持ち、番号（`BlockId`）で親と子を引く | 文書の順にたどる処理（照合）と、木をたどる処理（出力）の両方に使える。種類を知らなくても共通の項目を読める |
| 位置の単位 | 論理テキストの位置は、そのブロックの論理テキストの頭からの UTF-8 のバイト数。ソースの位置は、ファイルの頭からのバイト数で持ち、行と桁は `report` の処理で求める | Rust の文字列と `regex` にそのまま使える。領域を「段落の頭からの相対位置」で持つ案（設計メモ）に合う |
| YAML | `saphyr-parser` 0.4.1 のイベントを1つずつ読み、言巻の値の型（`MetaValue`）を作る。文字列を数や真偽の値に直すところだけ `saphyr` 0.4.1 を使う | `serde` で型に写す必要がない。誤りの位置を返す。保守が続いている。`saphyr` の読み込みは再帰するので、2KB ほどの入力でもスタックがあふれる。イベントを読めば、入れ子の深さを正しく数えて止められる |
| 脚注と属性の形 | どちらも `Inline`（論理テキストの範囲＋ソースの範囲＋種類）で表す。1つの型にはまとめない | 「脚注と属性のモデル」の節 |

### Technology Stack

| Layer | Choice / Version | Role in Feature | Notes |
|-------|------------------|-----------------|-------|
| CLI | `kotomaki`（土台は `project-layout`） | 検査のコマンドから本文のリンターを呼ぶ | 土台の API は「`project-layout` に求めること」の節 |
| エンジン | `kotomaki-core`、Rust edition 2024 | 共通モデル、読み込み、位置の対応、リンター | この spec が足す外部への依存は `pulldown-cmark`・`saphyr`・`saphyr-parser` |
| Markdown のパーサー | `pulldown-cmark` 0.13.6（`default-features = false`） | CommonMark と GFM の構文を読む | MIT。依存は `bitflags`・`memchr`・`unicase`。使うオプションは `ENABLE_TABLES`・`ENABLE_FOOTNOTES`・`ENABLE_STRIKETHROUGH`・`ENABLE_TASKLISTS`・`ENABLE_GFM` |
| YAML | `saphyr`・`saphyr-parser` 0.4.1（どちらも `default-features = false`） | front matter を読む | MIT OR Apache-2.0。最低の Rust の版は 1.85。`encoding` の機能を切り、`encoding_rs` への依存を外す |
| テスト | 標準のテストだけ。外部の crate を足さない | ゴールデンテストの比べる処理を自作する | `insta` は使わない |

## File Structure Plan

### Directory Structure

```
crates/kotomaki-core/
├── src/
│   ├── model/
│   │   ├── mod.rs                # ParsedFile、BlockId、SourceSpan、TextSpan、SyntaxNote、LinkDefinition、Utf8Failure
│   │   ├── block.rs              # Block、BlockKind、AlertKind、FixedId、Image、ImagePath
│   │   ├── inline.rs             # Inline、InlineKind、Attribute、AttributeScope
│   │   ├── meta.rs               # Metadata、MetaValue
│   │   ├── text.rs               # LogicalText、Segment、SegmentKind、TextHit、両方の向きの変換
│   │   ├── document.rs           # Document、FileId、BlockRef、assemble、位置の問い合わせ
│   │   ├── context.rs            # 節と場面、段落の同一性の推定に使う情報
│   │   ├── ids.rs                # IdTable、Reference、代わりの ID の候補
│   │   └── attributes.rs         # 語の宣言の一覧
│   ├── markdown/
│   │   ├── mod.rs                # read_file、FileInput、ReadOptions、BodyProfile。読み込みの段の順番を持つ
│   │   ├── decode.rs             # UTF-8 の検査と BOM
│   │   ├── front_matter.rs       # 先頭の front matter を切り出し、MetaValue に写す
│   │   ├── blocks.rs             # パーサーのイベントからブロックの木を作る
│   │   ├── inlines.rs            # インラインのイベントから論理テキストとインライン要素を作る
│   │   ├── japanese.rs           # 和文の文字の範囲の表と、行をつなぐ規則
│   │   ├── extensions.rs         # 波括弧の記法、対応する本文のない脚注の参照、裸の URL を読む
│   │   ├── figure.rs             # 画像だけの行を図にし、続く行をキャプションにする。画像のパスを解決する
│   │   └── novel.rs              # 段落を行で分け、場面転換を置く
│   └── lint/
│       ├── mod.rs                # lint_file、lint_document、報告の並べ替え、種類の名前と重さの表
│       ├── file_rules.rs         # 1つのファイルで判定できる検査
│       ├── document_rules.rs     # 文書で判定する検査（ID の重複、参照切れ、語の宣言の食い違い）
│       └── asset.rs              # AssetLookup、AssetStatus、FsAssetLookup
└── tests/
    ├── body_golden.rs            # body/golden/ の入力を読み、書き出した結果を比べる
    ├── body_position.rs          # 位置の対応の性質を、body/golden/ のすべての入力で確かめる
    ├── body_robustness.rs        # 記法の断片を決まった乱数で組み合わせた入力で、止まらないことを確かめる
    ├── body_document.rs          # 文書の組み立て、固定ID・参照・語の宣言、位置を探す処理
    ├── body_lint.rs              # 報告の種類ごとの検査と、並び順
    └── body/
        ├── support.rs            # 共通モデルを決まった文字列に書き出す処理
        ├── snapshot.rs           # 書き出した文字列を、期待するファイルと比べる処理
        ├── properties.rs         # 位置の対応の性質と、ブロックの範囲の入れ子の確認
        └── golden/               # 入力（*.md）と期待する結果（*.snap）

crates/kotomaki/
├── src/check/body/
│   └── mod.rs                    # 文書を読み込み、本文のリンターの報告を返す
└── tests/
    └── check_body.rs             # 検査のコマンドを通した確認
```

テストのファイルは、`project-layout` のテストと名前がぶつからないように、`body_`・`check_body` で始める。

### Modified Files

- `crates/kotomaki-core/Cargo.toml` — `[dependencies]` に3行を足す。
- `crates/kotomaki-core/src/lib.rs` — `pub mod model;`・`pub mod markdown;`・`pub mod lint;` の3行を足し、先頭の説明を直す。
- `crates/kotomaki-core/src/report/position.rs` — `LineIndex` の内部だけを変える。
- `.gitattributes` — ゴールデンの入力の改行を Git に変えさせない行を足す。
- `crates/kotomaki/src/check/mod.rs` — `mod body;` と、`CHECKS` の `body::check` の2行を足す。
- `Cargo.lock` — 依存を足した結果で作り直す。
- `doc/プロジェクトの構成とCLI.md` — 「文書の修正」の表のとおりに直す。
- `doc/言巻_要件定義.md`・`doc/言巻_本文要件.md`・`doc/言巻_注釈ルール要件.md` — 本文の属性の定めを足す。本文要件には、拡張の記法の書き方も足す（14.1、14.3）。
- `.kiro/steering/product.md`・`structure.md` — 本文が属性を持てることを書く（14.2、14.3）。
- `.kiro/steering/roadmap.md` — 「相談事項（未決）：本文の属性」を、結論と決めた日を書いた節に直す（14.4）。

### 実装の順番

すべての段を、`project-layout` が `main` に入った後に始める。

| 段 | 触る場所 | 条件 |
|---|---|---|
| 0. 前提の確認 | なし | `main` に入った `report/`・`project/`・検査のコマンドの土台を読み、「`project-layout` に求めること」の仮定を確かめる。外れたものは、この設計を直してから先に進む |
| 1. 文書の修正 | `doc/`、`.kiro/steering/` | 段 0 の後。コードを待たない |
| 2. エンジン | `kotomaki-core` の `model/`・`markdown/`・`lint/` | 段 0 の後。中は `model` → `markdown` → `lint` の順。`markdown` の `front_matter`・`extensions`・`figure`・`novel` は、`inlines` と `blocks` ができた後なら並行して作れる |
| 3. CLI へのつなぎ込み | `kotomaki` の `check/body/` | 段 2 の `lint_document` ができた後 |

## System Flows

### 1つのファイルを読む流れ

```mermaid
flowchart TB
    Input[ファイルのパスとバイト列と読み方の設定] --> Utf8{UTF-8 として読めるか}
    Utf8 -- 読めない --> Fail[ブロックのない結果と読めなかった位置]
    Utf8 -- 読める --> Bom[BOM を除き位置の基準を進める]
    Bom --> Front[先頭の front matter を切り出す]
    Front --> Parse[残りをパーサーに渡す]
    Parse --> Blocks[イベントからブロックの木を作る]
    Blocks --> Pieces[文字を持つブロックごとに断片の列を作る]
    Pieces --> Dash[小説の設定なら下線が - の見出しを段落に直す]
    Dash --> Ext[拡張の記法を読む]
    Ext --> Figure[画像だけの行を図にする]
    Figure --> Profile{小説の設定か}
    Profile -- はい --> Novel[段落を行で分け場面転換を置く]
    Profile -- いいえ --> Build
    Novel --> Build[論理テキストと位置の表を確定する]
    Build --> Bind[脚注の参照と本文を結びつける]
    Bind --> Out[ParsedFile]
```

- パーサーに渡すのは、BOM と front matter を除いた残りの文字列である。パーサーが返す範囲に、除いた分のバイト数を足して、ファイルの頭からの位置にする。
- 小説の設定では、下線が `-` の Setext 形式の見出しを、拡張の記法より前に段落に直す。後にすると、`題 {#a}` の `{#a}` を見出しの固定ID として読んでしまうためである。
- 段落を行で分ける処理は、論理テキストを確定する前の「断片の列」に対して行う。分けた後の段落も、技術文書の設定と同じ処理で論理テキストになる。

### 文書を検査する流れ

```mermaid
sequenceDiagram
    participant Cmd as 検査のコマンドの土台
    participant CT as check body
    participant Core as kotomaki-core
    Cmd->>CT: プロジェクトの根と文書のすべての本文のファイルと読み方の設定
    loop ファイルごと
        CT->>CT: ファイルを読む
        CT->>Core: read_file
    end
    CT->>Core: Document assemble
    CT->>Core: lint_document
    Core-->>CT: 並べた報告の列
    CT-->>Cmd: 報告の列
    Cmd->>Cmd: 対象を絞っていれば報告を選び 出力し 終了コードを決める
```

- 文書は、`kotomaki.toml` のあるフォルダの全体である。検査の対象を絞ったときも、`check body` は文書の全体を読み、すべての報告を返す。ID の重複と参照切れは、文書の全体を読まないと判定できないためである。
- 読み方の設定は、`project-layout` が `kotomaki.toml` から読み、値を検査してから渡す。決まった値でないときは、土台がエラーを報告し、`check body` を呼ばない。

## Requirements Traceability

| Requirement | Summary | Components | Interfaces | Flows |
|-------------|---------|------------|------------|-------|
| 1.1, 1.2, 1.3 | ブロックの列、種類、入れ子 | model、markdown::blocks | `ParsedFile::blocks`、`Block`、`BlockKind` | 1つのファイルを読む流れ |
| 1.4 | 節と場面 | model::context | `Document::context`、`BlockContext` | — |
| 1.5 | 論理テキストとインライン要素の範囲 | model::text、model::inline、markdown::inlines | `Block::text`、`LogicalText::inlines` | 1つのファイルを読む流れ |
| 1.6 | 複数のファイルの順と元のファイル | model::document | `Document::assemble`、`BlockRef` | 文書を検査する流れ |
| 1.7, 1.8 | 形式を知らずに読める。種類を足せる | model | `#[non_exhaustive]` の列挙、`Block` の共通の項目、`BlockKind::name` | — |
| 1.9 | 段落の同一性の推定に使う情報 | model::context | `Document::identity_hints` | — |
| 1.10 | 同じ入力から同じ結果 | すべて | 「決定性」の節 | — |
| 2.1, 2.9, 2.10, 2.11 | 記号を除く、展開した文字を入れる | markdown::inlines、markdown::extensions | `Segment`、`SegmentKind` | — |
| 2.2, 2.3 | 行をつなぐ規則 | markdown::japanese | `is_japanese_char` | — |
| 2.4, 2.5 | 強制改行、インラインコードの置き換え | markdown::inlines | `InlineKind::LineBreak`、`InlineKind::Code`、`CODE_PLACEHOLDER` | — |
| 2.6, 2.7, 2.8 | リンクの文字列、参照、インライン画像 | markdown::inlines | `InlineKind::Link`、`Reference`、`Image` | — |
| 2.12, 2.13, 2.14 | 論理テキストを作らないブロック、セルごと、チェックの記号 | markdown::blocks | `Block::text` が `None`、`BlockKind::TableCell`、`ListItem::task` | — |
| 2.15 | 正規化しない | markdown::inlines | パーサーの `ENABLE_SMART_PUNCTUATION` を使わない | — |
| 3.1, 3.2, 3.3, 3.8 | 論理テキストからソースへ | model::text、model::document | `LogicalText::to_source`、`Document::locate` | — |
| 3.4 | 行・桁とファイルの先頭からの位置 | model::document、report（`project-layout`） | `Document::locate` が `report` の範囲の型を返す | — |
| 3.5 | 記法の記号を含めた範囲 | model | `Block::source`、`Inline::source` | — |
| 3.6 | ソースから論理テキストへ | model::text、model::document | `Document::locate_source`、`SourceHit`、`TextHit` | — |
| 3.7 | CRLF と LF | markdown::inlines | 行をつなぐ規則。ソースの位置は元のバイト位置のまま | — |
| 4.1, 4.2, 4.3, 4.6, 4.7, 4.8, 4.9, 4.10, 4.11 | Markdown のブロック要素 | markdown::blocks | `BlockKind` の各種類 | 1つのファイルを読む流れ |
| 4.4, 4.5 | 注記と、知らない種類の注記 | markdown::blocks、lint::file_rules | `BlockKind::Alert`、`SyntaxNoteKind::UnknownAlert`、`body/unknown-alert` | — |
| 4.12 | 参照リンクの定義 | markdown::blocks、lint::file_rules | `ParsedFile::link_definitions`、`SyntaxNoteKind::UndefinedLinkReference` | — |
| 4.13 | Setext・字下げ・行末の空白 | markdown::blocks、markdown::inlines | `SyntaxNoteKind::SetextHeading`・`IndentedCode`・`TrailingSpaceBreak` | — |
| 4.14 | 対象外の拡張 | markdown | パーサーの数式・定義リストのオプションを使わない | — |
| 4.15 | 読み込みを止めない | markdown | `read_file` は失敗を返さない | — |
| 5.1 | リンク・自動リンク・URL | markdown::inlines、markdown::extensions | `InlineKind::Link` | — |
| 5.2, 5.3, 5.6 | インライン画像、コード、HTML のタグ | markdown::inlines | `InlineKind::Image`・`Code`・`RawHtml` | — |
| 5.4, 5.5 | 強調は要素にしない、クラスは載せない | markdown::inlines、markdown::extensions | `SyntaxNoteKind::Emphasis`・`ClassSpec` | — |
| 6.1, 6.7, 6.9 | 1行1段落、字下げ、区切り記号の前の行 | markdown::novel | `split_paragraph_lines`、`BodyProfile::Novel` | 1つのファイルを読む流れ |
| 6.2, 6.3, 6.4, 6.5, 6.8 | 場面転換 | markdown::novel | `place_scene_breaks`、`BlockKind::SceneBreak` | — |
| 6.6, 6.10 | ほかの要素は同じ規則、同じ形 | markdown | 小説の設定も同じパーサーと同じ `inlines` を通る | — |
| 7.1, 7.2 | 見出しの固定ID | markdown::extensions | `BlockKind::Heading::id` | — |
| 7.3 | アンカー | markdown::extensions | `InlineKind::Anchor` | — |
| 7.4, 7.6, 7.8 | 参照 | markdown::inlines、model::ids | `InlineKind::Reference`、`Document::references`、`ReferenceState` | — |
| 7.5, 7.7, 7.9 | ID の表、比べ方、ID を持つ要素 | model::ids | `IdTable::get`、`IdOwner` | — |
| 8.1, 8.2, 8.3, 8.4, 8.5, 8.6 | 脚注 | markdown::blocks、markdown::extensions | `BlockKind::Footnote`、`InlineKind::FootnoteRef` | 1つのファイルを読む流れ |
| 9.1, 9.2, 9.3, 9.4, 9.6 | 図、キャプション、代替テキスト、図の ID | markdown::figure | `BlockKind::Figure`・`FigureCaption`、`Image` | — |
| 9.5 | 画像のパス | markdown::figure | `ImagePath`、`ResolvedImagePath` | — |
| 9.7, 9.8, 9.9 | 画像の検査 | lint::asset、lint::file_rules | `AssetLookup`、`body/image-not-found`、`body/image-absolute-path` | — |
| 10.1, 10.2, 10.3, 10.5 | front matter | markdown::front_matter | `Metadata`、`MetaValue`、`SyntaxNoteKind::FrontMatterInvalid` | 1つのファイルを読む流れ |
| 10.4 | ファイルごとのメタデータ | model | `ParsedFile::metadata` | — |
| 11.1, 11.2, 11.4, 11.5, 11.6, 11.7, 11.9 | 本文の属性 | markdown::extensions | `InlineKind::Attributes`、`AttributeScope`、`Attribute::source`、`SyntaxNoteKind::InstructionAttribute` | — |
| 11.3, 11.8 | 語の宣言の一覧と食い違い | model::attributes、lint::document_rules | `Document::word_declarations`、`body/attribute-conflict` | — |
| 12.1, 12.2, 12.12, 12.13, 12.15 | 報告の列、項目、並び順、型 | lint、report（`project-layout`） | `lint_document` が `report` の報告の型を返す | 文書を検査する流れ |
| 12.3, 12.4, 12.5, 12.6 | ID の重複と参照切れ | lint::document_rules、model::ids | `body/duplicate-id`、`body/unresolved-reference`、`IdTable::unused_ids` | — |
| 12.7, 12.8, 12.9, 12.16, 12.18 | 書式の指定、書き方の警告、指示の属性、定義のない参照リンク、書き損じた属性 | lint::file_rules | `body/format-*`、`body/setext-heading` ほか | — |
| 12.10, 12.11 | 見つからない画像、脚注の対応 | lint::file_rules | `body/image-not-found`、`body/footnote-undefined`、`body/footnote-unused` | — |
| 12.14 | 1つのファイルだけの検査 | lint | `lint_file` | — |
| 12.17 | ファイルの名前を検査しない | lint | 該当する検査を持たない | — |
| 13.1 | UTF-8 として読めないファイル | markdown::decode、lint::file_rules | `Utf8Failure`、`body/invalid-utf8` | 1つのファイルを読む流れ |
| 13.2, 13.3 | BOM、空のファイル | markdown::decode | `read_file` | — |
| 13.4, 13.5 | 書き換えない、接続しない | すべて | 「Allowed Dependencies」 | — |
| 14.1, 14.2, 14.3, 14.4 | 要件文書と steering の修正 | 文書の修正 | 「Modified Files」、「文書の修正」の節 | — |
| 15.1, 15.2, 15.3 | 検査のコマンド | kotomaki::check::body | `check_body`。出力の形式と終了コードは土台が決める | 文書を検査する流れ |
| 15.4 | 渡された読み方の設定で、すべてのファイルを読む | kotomaki::check::body、markdown | `ReadOptions::profile`。項目・既定の値・値の検査は `project-layout` | 文書を検査する流れ |
| 15.5 | front matter からは受け取らない | markdown | `ReadOptions` は呼ぶ側だけが渡す | — |

## Components and Interfaces

| Component | Domain/Layer | Intent | Req Coverage | Key Dependencies (P0/P1) | Contracts |
|-----------|--------------|--------|--------------|--------------------------|-----------|
| model | 共通モデル | ブロックの木、論理テキストと位置の表、文書の組み立て | 1, 3, 7.5〜7.9, 10.4, 11.3 | report (P0) | Service、State |
| markdown | 読み込み | Markdown から `ParsedFile` を作る | 2, 4, 5, 6, 7.1〜7.4, 8, 9.1〜9.6, 10, 11, 13, 15.4, 15.5 | pulldown-cmark (P0)、saphyr・saphyr-parser (P1)、model (P0) | Service |
| lint | 検査 | 本文のリンター | 4.5, 9.7〜9.9, 11.8, 12 | model (P0)、report (P0) | Service |
| kotomaki::check::body | CLI | 本文のリンターを検査のコマンドにつなぐ | 15.1〜15.4 | kotomaki-core (P0)、検査のコマンドの土台 (P0) | Service |

### `project-layout` に求めること

この spec は、`project-layout` の設計が書かれる前に、次の仮定で設計した。R1〜R8 は、`main` の 76113fc のコードがどれも満たしている（2026-12-25 に段 0 で確かめた。コードの場所は `research.md` の「段 0 の確認」）。表の型と関数の名前は仮のもので、下の読み替え表のとおりに読み替える。

| 番号 | 求めること | 使う場所 | 外れたときの対応 |
|---|---|---|---|
| R1 | 報告の型（この文書では `Diagnostic`）が `kotomaki-core` の `report/` にあり、`code`・`severity`・`message`・`path`・`range`（省略できる）・`related` を持つ。`kotomaki-core` の中から値を作れる | lint | 作り方に合わせて `lint/mod.rs` の1か所を直す |
| R2 | `code` は `<区分>/<名前>` の形で、この spec が区分 `body` の名前を足せる。種類の一覧を `report/` の1つの列挙に閉じない | lint | 一覧が `report/` にあるなら、`project-layout` に `body/…` の行を足してもらう |
| R3 | 位置の型（`SourcePos`：バイト位置・行・桁）と範囲の型（`SourceRange`：始めと終わり。終わりは含まない）があり、ソースの文字列とバイト位置から求める処理（`LineIndex`）がある。BOM と改行の数え方は `project-layout` の要件 9 のとおり | model::document、lint | なし（この spec は行と桁を自分で数えない） |
| R4 | 報告に、機械で使う追加のデータを載せる場所がある（名前と値の組。この文書では `data`）。この spec は、代わりの ID の候補（`suggestion`）と、探した画像のパス（`searched-path`）を載せる | lint | 場所がなければ、説明の文にだけ書く |
| R5 | UTF-8 として読めないファイルの報告は `range` を省く | lint | 「Error Handling」の節 |
| R6 | 検査のコマンドの土台は、検査を登録する場所を1か所持ち、検査は報告の列を返す。出力・並べ替え・対象を絞ったときの選別・終了コードは土台が行う | check::body | 土台の作りに合わせて `check_body` の引数を直す |
| R7 | 土台は、文書のすべての本文のファイル（根からの `/` 区切りの相対パスと、開けるパス）を並べた順で渡し、読み方の設定を検査済みの値で渡す | check::body | 渡し方に合わせて直す。`BodyProfile` への変換は `check::body` が行う |
| R8 | 読み方の設定の値は2つ（技術文書と小説）で、`BodyProfile` と1対1に対応する | check::body | 値が増えたら `BodyProfile` に種類を足す |

**名前の読み替え表**

契約の全文は、`.kiro/specs/completed/project-layout/design.md` の「ほかの spec に渡す契約」にある。この文書の仮の名前は、次のとおりに読み替える。

| この文書の仮の名前 | `project-layout` の名前 | 使い方 |
|---|---|---|
| `Diagnostic` | `report::Report` | `Report::error(code, path, message)`・`Report::warning(…)` で作り、`.with_range`・`.with_related`・`.with_data("suggestion", 値)` を続ける。値の型は `serde_json::Value` |
| `related` の要素 | `report::Related` | `Related { path, message, range }` と書く。`range` は省略できる。`.with_related` は1件ずつ足す |
| 種類の名前 | `report::Code` | `const` で `Code::new("body/duplicate-id")` と書く。一覧は閉じていない |
| `SourcePos`、`SourceRange` | `report::Position`、`report::TextRange` | `TextRange` は行と桁つきのソースの範囲で、この spec の `TextSpan`（論理テキストの範囲）とは別のもの |
| `LineIndex` | `report::LineIndex` | `new(text)` に BOM を含む `source_text` を渡し、`range(始め..終わり)` で求める。文字列を借りる型で、`new` はファイルの全体を1回たどる。`Document` には持たせず、`lint` は1つのファイルにつき1回だけ作り、そのファイルのすべての報告に使う |
| 根からの相対パス | `report::ProjectPath` | 報告の `path` に使う。`ParsedFile::path` の文字列からは `ProjectPath::new` で作る |
| `CheckContext` | `project::Project` | `root()`、`config()`、`text_files()`、`real_path()` を使う。本文のファイルの列は、開いたときのものを持ち続ける |
| 読み方の設定 | `project::ReadingMode`（`Technical`・`Novel`） | `config().reading` で受け取り、`check/body` が `BodyProfile` に写す。`kotomaki.toml` では `[body]` の `reading` |
| `check_body` | `check/body/mod.rs` の `pub(crate) fn check(project: &Project) -> Vec<Report>` | `check/mod.rs` に `mod body;` と `CHECKS` の `body::check` の2行を足す |

- 報告の `message` には、OS や外部の crate のエラーの文を入れない。`FrontMatterInvalid` の `detail` も、`saphyr` の文を写さず、言巻の文で書く。
- 本文のファイルを開けないときの報告は、この spec が `body/unreadable-file` で行う。

### 共通モデル

#### model

| Field | Detail |
|-------|--------|
| Intent | 1つのファイルを読んだ結果と、文書の全体を、形式によらない型で持つ |
| Requirements | 1.1〜1.10, 3.1〜3.8, 7.5, 7.6, 7.7, 7.9, 10.4, 11.3 |

**Responsibilities & Constraints（ブロックとインライン要素）**

- ブロックは、ソースに書かれた順（木を前順にたどった順）に1本の配列に並べる。`BlockId` は配列の番号である。
- 文字を持つブロックは、見出し・段落・表のセル・図のキャプションの4つとする。詰めて書いたリスト項目のように、パーサーが段落を作らない場所の文字は、言巻が段落のブロックを作って入れる。利用する側は「`text` が `Some` のブロック」を照合の対象にすればよい。
- `BlockKind` と `InlineKind` は `#[non_exhaustive]` とする。種類を知らない利用する側も、`Block` の共通の項目（`source`・`parent`・`children`・`text`）と `Inline` の共通の項目（`range`・`source`）を読める。
- `BlockKind::name()` と `InlineKind::name()` は、種類ごとに決まった英語の名前（`heading`・`paragraph` など）を返す。スナップショットと、注釈ルールのブロックの種類の条件に使う。
- リストは、番号つきかどうかと、詰めて書いたかどうかだけを持つ。ソースに書いた数字は持たない（4.6）。
- 画像は大きさと配置を持たない（9.6）。リンクと画像の題（`"…"`）は、書いてあれば持つ。
- バイト位置の範囲は、2つの型に分ける。`SourceSpan` はソースの範囲（ファイルの頭から。BOM を含めて数える）、`TextSpan` は論理テキストの範囲（論理テキストの頭から）である。取り違えるとコンパイルが通らない。行と桁の付いた範囲には、`report` の型を使う。

```rust
/// ソースの範囲。ファイルの頭からのバイト位置で、end は含まない。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct SourceSpan { pub start: usize, pub end: usize }

/// 論理テキストの範囲。論理テキストの頭からのバイト位置で、end は含まない。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct TextSpan { pub start: usize, pub end: usize }

/// ブロックの番号。ParsedFile の中だけで通じる。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct BlockId(pub u32);

/// 共通モデルのブロック。
pub struct Block {
    pub kind: BlockKind,
    /// 記法の記号を含めたソースの範囲。
    pub source: SourceSpan,
    pub parent: Option<BlockId>,
    pub children: Vec<BlockId>,
    pub text: Option<LogicalText>,
}

/// ブロックの種類。
#[non_exhaustive]
pub enum BlockKind {
    Heading { level: u8, id: Option<FixedId> },
    Paragraph,
    BlockQuote,
    Alert { kind: AlertKind },
    List { ordered: bool, tight: bool },
    ListItem { task: Option<bool> },
    CodeBlock { language: Option<String>, content: String },
    Table,
    TableRow { header: bool },
    TableCell,
    ThematicBreak,
    SceneBreak,
    Figure { image: Image, id: Option<FixedId> },
    FigureCaption,
    Footnote { label: String },
    HtmlBlock { content: String },
    Metadata,
}

pub enum AlertKind { Note, Tip, Important, Warning, Caution }

/// 書いたとおりの固定ID と、その位置。
pub struct FixedId { pub value: String, pub source: SourceSpan }

pub struct Image { pub path: ImagePath, pub alt: String, pub title: Option<String> }

/// 画像のパス。raw はソースに書いたとおりの文字列。
pub struct ImagePath { pub raw: String, pub resolved: ResolvedImagePath }

pub enum ResolvedImagePath {
    /// プロジェクトの根からの `/` 区切りの相対パス。根の外は `../` で始まる。
    Relative(String),
    Url,
    Absolute,
}

/// インライン要素。range は論理テキストの範囲で、幅のないものもある。
pub struct Inline { pub range: TextSpan, pub source: SourceSpan, pub kind: InlineKind }

/// インライン要素の種類。
#[non_exhaustive]
pub enum InlineKind {
    Link { destination: String, title: Option<String> },
    Reference { id: String, auto_text: bool },
    Code { content: String },
    Image(Image),
    FootnoteRef { label: String, target: Option<BlockId> },
    Anchor { id: String },
    LineBreak,
    RawHtml { content: String },
    Attributes { scope: AttributeScope, entries: Vec<Attribute> },
}

/// 属性が効く範囲。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AttributeScope { Word, Place }

/// 本文に書いた属性の1つの組。source は `名前=値` の範囲。
pub struct Attribute { pub name: String, pub value: String, pub source: SourceSpan }

/// 1つのファイルを読んだ結果。
pub struct ParsedFile { /* 非公開 */ }
impl ParsedFile {
    pub fn path(&self) -> &str;
    pub fn source_text(&self) -> &str;
    pub fn blocks(&self) -> &[Block];
    pub fn roots(&self) -> &[BlockId];
    pub fn block(&self, id: BlockId) -> &Block;
    pub fn metadata(&self) -> Option<&Metadata>;
    pub fn link_definitions(&self) -> &[LinkDefinition];
    pub fn notes(&self) -> &[SyntaxNote];
    pub fn utf8_failure(&self) -> Option<Utf8Failure>;
}

/// UTF-8 として読めなかった位置。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Utf8Failure { pub valid_up_to: usize }

pub struct Metadata { pub entries: Vec<(String, MetaValue)>, pub source: SourceSpan }

pub enum MetaValue {
    Null,
    Bool(bool),
    Integer(i64),
    Float(f64),
    String(String),
    Sequence(Vec<MetaValue>),
    Mapping(Vec<(String, MetaValue)>),
}

pub struct LinkDefinition { pub label: String, pub destination: String, pub title: Option<String>, pub source: SourceSpan }

/// 共通モデルに載らない、読み込みの所見。
pub struct SyntaxNote { pub kind: SyntaxNoteKind, pub source: SourceSpan }

#[non_exhaustive]
pub enum SyntaxNoteKind {
    Emphasis, Strong, Strikethrough,
    /// 太字や打ち消し線にならず、文字として残った `**`・`~~` の組。
    UnreadStrong, UnreadStrikethrough,
    /// 画像の代替テキストの中の、HTML のタグ1つ。インライン要素にはならない。
    HtmlInAltText,
    ClassSpec,
    InstructionAttribute { name: String },
    MalformedAttributes,
    SetextHeading, IndentedCode, TrailingSpaceBreak,
    UnknownAlert { name: String },
    UndefinedLinkReference { label: String },
    FrontMatterInvalid { detail: String },
}
```

`ParsedFile` は、行と桁を求めるためにソースの文字列を持つ。`source_text` は、先頭の BOM を含めたファイルの全体である。`SourceSpan` のバイト位置は、この文字列の位置とそのまま一致する。UTF-8 として読めなかったときは、空の文字列を持つ。

**インライン要素の範囲**

| 種類 | 論理テキストの範囲 |
|---|---|
| `Link`、`Reference` | リンクの文字列。`[](#id)` は幅がない |
| `Code` | 置き換えた記号の1文字 |
| `LineBreak` | 入れた改行の1文字 |
| `Image`、`FootnoteRef`、`Anchor`、`RawHtml` | 幅がない。書いてある位置を指す |
| `Attributes` | 属性を付けた語 |

`inlines` は、範囲の始めの昇順、同じなら終わりの降順に並べる。

**脚注と属性のモデル**

開発者の補足「脚注は、単語に属性をぶら下げる手段の一つ」を確かめた結果は次のとおりである。

- 脚注の参照と、その箇所だけの属性は、どちらも「本文の1か所に、本文の外の情報を結びつけるもの」として同じ `Inline` の形（論理テキストの範囲、ソースの範囲、種類）で表す。利用する側は、ブロックの `inlines` を1回たどれば、その箇所に結びついたものをすべて読める。
- 1つの型にはまとめない。脚注の中身はブロックの列で、論理テキストを持ち、照合の対象になり、印刷に出る。属性の中身は名前と値の文字列で、照合の対象にならず、既定では印刷に出ない。まとめると、利用する側が毎回どちらかを見分ける条件を書くことになる。
- 違いは範囲に表れる。脚注の参照は幅のない位置に付き、属性は語の範囲に付く。
- 属性の `説明` を脚注として印刷に出したいときは、注釈の指示で出す。指示を作るのは後の spec（`rule-language`、`html-output`）で、この spec は属性を載せるところまでとする。

**Responsibilities & Constraints（論理テキストと位置の表）**

- 論理テキストは、文字を持つブロックごとに1つ作る。位置は、その論理テキストの頭からの UTF-8 のバイト数とする。
- 位置の表は、区間（`Segment`）の列である。区間は論理テキストの全体をすき間なく覆い、重ならず、論理テキストの順に並ぶ。どの区間も、空でないソースの範囲を持つ。これで 3.8 を満たす。
- 区間の種類は3つとする。

| `SegmentKind` | 意味 | 例 | 範囲の途中を指定したとき |
|---|---|---|---|
| `Verbatim` | ソースと同じバイト列 | ふつうの文字 | バイト単位で対応する位置を返す |
| `Replaced` | ソースの文字列を別の文字に置き換えた | `\*` → `*`、`&amp;` → `&`、インラインコード → U+FFFC、行末の `\`＋改行 → `\n` | ソースの範囲の全体を返す |
| `Inserted` | ソースの改行から作った文字 | 行をつないで入れた半角の空白 | 改行の範囲の全体を返す |

- インラインコードを置き換える記号は U+FFFC（OBJECT REPLACEMENT CHARACTER）とする。語の文字ではないので、前後の語をつなげない。本文にこの文字が直に書いてあるときは `Verbatim` の区間になり、`InlineKind::Code` を持たないので区別できる。

```rust
/// インラインコードを置き換える記号。
pub const CODE_PLACEHOLDER: char = '\u{FFFC}';

/// 1つのブロックの論理テキスト。
pub struct LogicalText { /* text, segments, inlines */ }
impl LogicalText {
    pub fn as_str(&self) -> &str;
    pub fn segments(&self) -> &[Segment];
    pub fn inlines(&self) -> &[Inline];
    /// 論理テキストの範囲に対応するソースの範囲を、論理テキストの順に返す。隣り合う範囲は1つにまとめる。
    pub fn to_source(&self, range: TextSpan) -> Vec<SourceSpan>;
    /// ソースの位置に対応する論理テキストの位置を返す。
    pub fn from_source(&self, offset: usize) -> TextHit;
}

/// 位置の表の1つの区間。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Segment { pub logical: TextSpan, pub source: SourceSpan, pub kind: SegmentKind }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SegmentKind { Verbatim, Replaced, Inserted }

/// ソースの位置が論理テキストのどこに当たるか。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TextHit {
    /// 論理テキストの文字の上にある。Replaced と Inserted の区間では、区間の頭の位置を返す。
    Inside { offset: usize },
    /// 論理テキストに入らない文字（記法の記号など）の上にある。next は、その後ろで最初に来る論理テキストの位置。
    Outside { next: usize },
}
```

- Preconditions：なし。`to_source` と `from_source` は、どの値を渡しても止まらない。`range` が論理テキストの長さを超えるときは長さに切り詰め、文字の境界にないときは、その文字の全体を含むように広げる。
- Postconditions：`range` が空でなければ、`to_source` は空でない範囲を1つ以上返す。`range` が空のときは、その位置に対応する幅のない範囲を1つ返す。
- Invariants：`segments` を順に足すと論理テキストの全体になる。ソースの範囲は、論理テキストの順に増える。

**Responsibilities & Constraints（文書の組み立て）**

- 文書は、`kotomaki.toml` のあるフォルダの本文のファイルすべてである。受け取った `ParsedFile` の順を変えない。`ParsedFile` を書き換えず、ファイルをまたぐ情報は別の表で持つ。
- **節**：ブロックの文脈として、そのブロックを含む見出しの列（上位から）を返す。節を作るのは、ファイルの最上位にある見出しだけとする。節はファイルをまたいで続く。
- **場面**：場面の番号は 0 から数える。場面転換のブロックで 1 つ増え、最上位の見出しで 0 に戻る。入れ子の中のブロックは、それを含む最上位のブロックと同じ節と場面を持つ。
- **ID の表**：見出しの固定ID、アンカー、図の ID を、書いたとおりの文字列を鍵にして持つ。1つの ID に対して、書いてある箇所を文書の順にすべて返す。
- **参照**：`InlineKind::Reference` ごとに、指す ID と状態を返す。状態は `Resolved`（箇所が1つ）、`Missing`（無い）、`Ambiguous`（2つ以上）とする。
- **語の宣言**：`AttributeScope::Word` の属性を、文書の順の一覧にする。語は、属性を付けた範囲の論理テキストとする。照合はしない。
- **段落の同一性の情報**：文字を持つブロックごとに、文書の中での順番と、前後で最も近い固定ID（見出し・アンカー・図）を返す。論理テキストは `Block::text` から読む。ハッシュは持たない（`incremental-engine` が決める）。
- 表の鍵には `BTreeMap` か、並べた配列を使う。`HashMap` をたどった順を結果に出さない。

##### Service Interface

`SourceRange` は、`report` の範囲の型（R3）を指す。

```rust
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct FileId(pub u32);

/// 文書の中の1つのブロック。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct BlockRef { pub file: FileId, pub block: BlockId }

pub struct Document { /* 非公開 */ }
impl Document {
    /// ファイルの列を、受け取った順で1つの文書にする。
    pub fn assemble(files: Vec<ParsedFile>) -> Document;
    pub fn files(&self) -> &[ParsedFile];
    pub fn file(&self, id: FileId) -> &ParsedFile;
    /// すべてのブロックを文書の順に返す。
    pub fn blocks(&self) -> impl Iterator<Item = BlockRef> + '_;
    pub fn block(&self, at: BlockRef) -> &Block;
    pub fn context(&self, at: BlockRef) -> &BlockContext;
    pub fn ids(&self) -> &IdTable;
    pub fn references(&self) -> &[Reference];
    pub fn word_declarations(&self) -> &[WordDeclaration];
    pub fn declared_word(&self, declaration: &WordDeclaration) -> &str;
    pub fn identity_hints(&self, at: BlockRef) -> Option<IdentityHints>;
    /// 論理テキストの範囲を、ファイルと行・桁つきのソースの範囲の列にする。
    pub fn locate(&self, at: BlockRef, range: TextSpan) -> Vec<SourceLocation>;
    /// ソースの範囲に行と桁を付ける。
    pub fn source_range(&self, file: FileId, span: SourceSpan) -> SourceRange;
    /// ソースの位置を含む最も内側のブロックと、論理テキストの位置を返す。
    pub fn locate_source(&self, file: FileId, offset: usize) -> Option<SourceHit>;
}

pub struct BlockContext { pub headings: Vec<BlockRef>, pub scene: u32 }

pub struct IdTable { /* 非公開 */ }
impl IdTable {
    /// その ID を書いた箇所を文書の順に返す。無ければ空。
    pub fn get(&self, id: &str) -> &[IdSite];
    pub fn iter(&self) -> impl Iterator<Item = (&str, &[IdSite])> + '_;
    /// 末尾に `-2` から順に番号を付け、文書で使われていないものを順に返す。終わりはない。
    pub fn unused_ids<'a>(&'a self, id: &'a str) -> impl Iterator<Item = String> + 'a;
}

pub struct IdSite { pub at: BlockRef, pub owner: IdOwner, pub source: SourceSpan }
pub enum IdOwner { Heading, Anchor, Figure }

pub struct Reference { pub at: BlockRef, pub inline: usize, pub id: String, pub state: ReferenceState }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReferenceState { Resolved, Missing, Ambiguous }

/// 語の文字は `Document::declared_word` で借りる。宣言は入れ子にできるので、複製して持つと、メモリがファイルの長さの2乗になる。
pub struct WordDeclaration { pub at: BlockRef, pub inline: usize }

pub struct IdentityHints { pub ordinal: usize, pub previous_id: Option<String>, pub next_id: Option<String> }

pub struct SourceLocation { pub file: FileId, pub range: SourceRange }

/// text が None のときは、論理テキストを持たないブロックの上にある。
pub struct SourceHit { pub at: BlockRef, pub text: Option<TextHit> }

/// 元の ID の末尾に -2 から順に番号を付け、used に無い最初のものを返す。
pub fn suggest_unused_id(id: &str, used: &dyn Fn(&str) -> bool) -> String;
```

- Preconditions：`BlockRef` と `FileId` は、その `Document` が返したものである。
- Postconditions：`locate_source` は、どのブロックにも入らない位置（ブロックのあいだの空行など）に `None` を返す。ブロックの範囲の終わりの位置（行末にカーソルがあるとき）は、そのブロックに入るものとして扱い、論理テキストの末尾の位置を返す。終わりの位置が次のブロックの始めと重なるときは、次のブロックを返す。ファイルの長さを超える位置には `None` を返し、止まらない。
- Invariants：`assemble` は入力だけで結果が決まる。同じ `ParsedFile` の列からは同じ `Document` を作る。

### 読み込み

#### markdown

| Field | Detail |
|-------|--------|
| Intent | Markdown のバイト列から `ParsedFile` を作る |
| Requirements | 2.1〜2.15, 4.1〜4.15, 5.1〜5.6, 6.1〜6.10, 7.1〜7.4, 7.8, 8.1〜8.6, 9.1〜9.6, 10.1〜10.3, 10.5, 11.1, 11.2, 11.4〜11.7, 11.9, 13.1〜13.5, 15.4, 15.5 |

##### Service Interface

```rust
/// 本文の読み方。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum BodyProfile { #[default] Technical, Novel }

pub struct ReadOptions { pub profile: BodyProfile }

/// 本文のファイルの入力。path はプロジェクトの根からの `/` 区切りの相対パス。
pub struct FileInput<'a> { pub path: &'a str, pub bytes: &'a [u8] }

/// 1つの本文のファイルを読む。どのような内容でも結果を返す。
pub fn read_file(input: FileInput<'_>, options: &ReadOptions) -> ParsedFile;
```

- Preconditions：なし。どのようなバイト列も受け取る。ファイルは呼ぶ側が読む。エディタは、保存する前の内容を渡せる。
- Postconditions：UTF-8 として読めないときは、ブロックのない `ParsedFile` を返し、`utf8_failure` に読めなかった位置を入れる。空のファイルと空行だけのファイルは、ブロックも所見もない結果を返す。先頭の BOM は論理テキストに入れず、ソースの位置は BOM を含めて数える。
- Invariants：ファイルを書き換えない。ネットワークに接続しない。読み方は `ReadOptions` だけで決まり、front matter の値では変わらない。`BodyProfile` は値を受け取るだけの型で、`kotomaki.toml` の文字列との対応は持たない。

**front_matter**

- BOM を除いた先頭の行が `---` だけで、後ろに `---` か `...` だけの行があるとき、そのあいだを YAML として読む。閉じる行がなければ front matter にしない。
- 一番外側がキーと値の表でないとき、キーが重複しているとき、YAML として読めないときは、メタデータを空にして `FrontMatterInvalid` の所見を残す。位置は、YAML のパーサーが返す文字の番号から、バイト位置に直して求める（行と桁は、BOM とファイルの終わりで実際とずれるので使わない）。
- 入れ子が 32 段を超えるとき、エイリアスを展開した要素が 10,000 個を超えるとき、エイリアスで増えた文字が 1MiB を超えるとき、キーがリストか表のときも、`FrontMatterInvalid` とする。スタックとメモリを使い切らないためである。
- front matter があったときは、範囲の全体を `BlockKind::Metadata` のブロックにする。論理テキストは作らない。

**blocks**

パーサーのイベントの `Start`／`End` を、ブロックの木に写す。

| パーサーのイベント | 共通モデル | 補足 |
|---|---|---|
| `Heading` | `Heading` | 範囲が `#` で始まらなければ Setext 形式として所見を残す |
| `Paragraph` | `Paragraph`（または `Figure`） | 図の判定は figure が行う |
| `BlockQuote(None)` | `BlockQuote` | 最初の段落が `[!名前]` だけの行で始まるときは `UnknownAlert` の所見を残す。文字はそのまま論理テキストに入る |
| `BlockQuote(Some(種類))` | `Alert` | |
| `List`、`Item` | `List`、`ListItem` | `TaskListMarker` は `ListItem::task` にする。項目に直に入った文字は `Paragraph` に包む |
| `CodeBlock` | `CodeBlock` | 字下げだけのものは所見を残す |
| `Table`、`TableHead`、`TableRow`、`TableCell` | `Table`、`TableRow`、`TableCell` | |
| `Rule` | `ThematicBreak` | 小説の設定では、最上位のものだけ `SceneBreak` |
| `FootnoteDefinition` | `Footnote` | 名前は1つのファイルの中だけで通じる |
| `HtmlBlock` | `HtmlBlock` | |

- 参照リンクの定義は、パーサーの `reference_definitions()` から読み、`ParsedFile::link_definitions` に範囲つきで入れる。
- 定義のない参照リンクは、パーサーのコールバックで受け取る。`[文字][名前]` と `[文字][]` の形だけを `UndefinedLinkReference` の所見にする。`[文字]` だけの形は、ふつうの角括弧と区別できないので所見にしない。

**inlines と japanese**

- 文字を持つブロックごとに、インラインのイベントを「断片の列」にする。断片は、文字（ソースと同じ／エスケープ／文字参照）、行の区切り、要素（コード、画像、HTML、脚注の参照）、入れ物の始めと終わり（リンク、強調）である。
- **エスケープの見分け方**：パーサーは `\{` を、`\` を飛ばした次のイベントとして返す。前のイベントの終わりと次の `Text` の始めのあいだが `\` の1バイトだけのとき、次の `Text` の最初の文字をエスケープした文字とし、`\` を含めた範囲の `Replaced` の区間にする。エスケープした文字は、拡張の記法の記号として読まない。
- 文字参照は、イベントの文字列とソースの切り出しが違うことで見分け、`Replaced` の区間にする。
- 強調・太字・打ち消し線は要素にせず、記号を含めた範囲を所見に残す。
- リンク先が `#` で始まり、後ろに1文字以上あるリンクを `Reference` にする。そのほか（`他のファイル.md#id` を含む）は `Link` にする。
- 行末の空白2つで書いた改行は、範囲の中身で見分けて所見を残す。
- **行をつなぐ規則**：改行の前の最後の文字と、後ろの最初の文字（どちらも論理テキストの文字）を見る。どちらかが和文なら何も入れない。どちらも和文でなければ半角の空白を1つ入れる。前か後ろに文字がないとき（ブロックの頭と末尾）は何も入れない。U+FFFC は和文でない文字として扱う。改行が CRLF でも LF でも同じ結果になる。
- **和文の文字の範囲**は、符号位置の表で持つ（`is_japanese_char`）。Unicode の版で結果が変わらないように、外部の crate を使わない。

| 範囲 | 内容 |
|---|---|
| U+2E80–U+2FDF | CJK の部首 |
| U+3000–U+30FF | CJK の記号と句読点、ひらがな、カタカナ |
| U+31F0–U+31FF | カタカナの拡張 |
| U+3200–U+33FF | 囲み文字、CJK の互換文字 |
| U+3400–U+4DBF、U+4E00–U+9FFF、U+F900–U+FAFF、U+20000–U+323AF | 漢字 |
| U+FE30–U+FE4F | CJK の互換形 |
| U+FF00–U+FFEF | 全角の英数字と記号、半角カナ |
| U+1B000–U+1B16F | かなの補助と拡張 |
| U+2014、U+2015、U+2025、U+2026 | 和文で使うダッシュとリーダー（`—`・`―`・`‥`・`…`） |

**extensions**

「拡張の記法」の節の記法を、断片の列の上で読む。始めの `{`（と、語を囲む `[`・`]`）として読むのは、ソースと同じ文字の断片にある文字だけとする。波括弧の中身は、パーサーのイベントではなく、ソースの `{` から対になる `}` までの切り出しを言巻が読む。パーサーは波括弧の中の `*` や `` ` `` や `<b>` もインラインの記法として返すが、記法として読んだ波括弧の範囲にあるイベントは捨てる。値の文字列は、ソースに書いたとおりの文字（`"` で囲んだ値では、`\"` を `"` に直したもの）とする。波括弧の中に改行があるときは、記法として読まない。

**figure**

- 段落の最初の行が、画像1つと、あれば波括弧の記法だけからなるとき、その段落を `Figure` にする。次の行からを `FigureCaption` にし、`Figure` の子にする。
- 画像のパスは、次の順に解決する。
  1. `文字:` の形で始まり、`:` の前が2文字以上の英数字なら URL とする。
  2. `/`・`\\` で始まるか、`英字1文字:` で始まるなら絶対パスとする。
  3. そのほかは、`%XX` を復号し、本文のファイルのあるフォルダからの相対パスとして、`.` と `..` を文字の上で畳む。`\` は区切りとして扱わない。

**novel**

- `split_paragraph_lines`：図でない段落の断片の列を、リンクや強調の中にない行の区切りで分け、それぞれを段落にする。強制改行では分けない。行の頭の全角の空白は、パーサーが削らないのでそのまま残る。
- Setext 形式の見出しのうち、下線が `-` のものは、見出しにしない。中身を行で分けて段落にする。下線の行は、`-` が3つ以上なら場面転換にし、1つか2つなら書いたとおりの文字の段落にする（空行の後ろに書いた `--` が段落になるのと同じ結果にする）。所見は残さない。下線が `=` のものは、技術文書の設定と同じく見出しにして所見を残す。引用やリスト項目の中でも、同じ規則で読む。ただし、入れ子の中の下線の行は、場面転換ではなく区切り（`ThematicBreak`）にする。
- `place_scene_breaks`：ファイルの最上位のブロックの列に対して、次の規則で場面転換を置く。
  - 最上位で隣り合う2つのブロックが、図にする処理の後もどちらも段落（`Paragraph`）であり、パーサーが別々の段落として返したとき（あいだには必ず空行がある）、そのあいだに場面転換を1つ置く。図と段落のあいだ、見出しや front matter と段落のあいだには置かない。
  - 最上位の区切り線は場面転換にする。
  - 場面転換が続くときは、1つにまとめる。まとめた場面転換の範囲は、最初のものの範囲とする。
- 区切り記号として読むのは、CommonMark の区切り線（`---`・`***`・`___` と、あいだに空白を入れたもの）とする。`＊` や `◇` だけの行は段落として読む。場面転換として見せるかどうかは、注釈で決める。
- front matter の規則は、技術文書の設定と同じである。ファイルが `---` の行で始まり、後ろにも `---` の行があると、あいだを front matter として読む。YAML として読めなければ `body/front-matter-invalid` で報告する。
- 入れ子の中（引用、リスト項目、脚注）では、段落は行で分けるが、場面転換は置かない。入れ子の中の区切り線は、区切り（`ThematicBreak`）のままにする。
- 小説の設定でも、画像だけの行の次の行はキャプションになる。挿絵の後ろに地の文を続けるときは、あいだに空行を入れる。この空行は場面転換にならない。段落の2行目以降にある画像だけの行も同じ規則で図にし、その段落の残りの行をキャプションにする。
- 全角の空白だけの行は、空行とせず、全角の空白だけの段落にする。前後に場面転換は置かない。

**Implementation Notes**

- Integration：パーサーの型は `markdown` の外に出さない。`blocks`・`inlines` だけがイベントに触る。`extensions` は、脚注の名前をパーサーと同じ規則で比べるためにだけ、パーサーを使う。
- Validation：`tests/body/golden/` の入力ごとに、書き出した結果を期待するファイルと比べる。`tests/body_position.rs` が、すべての入力で位置の対応の性質を確かめる。
- Risks：パーサーの版を上げると、イベントの分かれ方が変わることがある。版は `Cargo.lock` で固定し、上げるときはゴールデンテストの差分で確かめる。

#### 拡張の記法

言巻が Markdown に足す記法は、波括弧の中に書く。条件は、見出しの `{#id}` とそろえることと、IME で変換せずに打てることである。使う記号（`{`・`}`・`#`・`=`・`@`・`[`・`]`）は、どれも半角で、キー1つ（Shift つきを含む）で打てる。全角の記号（`｛`・`＃` など）は記法として読まない。

| 要素 | 書き方 | 例 |
|---|---|---|
| 見出しの固定ID | 見出しの行の末尾に `{#id}` | `## 導入 {#intro}` |
| アンカー | 置きたい位置に `{#id}` | `ここが要点である。{#point}` |
| 図の固定ID | 画像の直後に `{#id}` | `![構成図](img/arch.png){#fig-arch}` |
| 図のキャプション | 画像の行の次の行から（空行を入れない） | 下の例 |
| その箇所だけの属性 | `[語]{名前=値}` | `[岡本]{読み=おかもと}は笑った。` |
| 語の宣言 | `[語]{@ 名前=値}` | `[勇者岡本]{@ 読み=ゆうしゃおかもと 分類=人物}が現れた。` |
| クラスの指定（読むが載せない） | `{.class}` | `重要{.red}` |

```markdown
![4層の関係を示す図](img/layers.png){#fig-layers}
言巻の4層と、参照してよい向き

[勇者岡本]{@ 読み=ゆうしゃおかもと 分類=人物 説明="元は会社員"}が現れた。
のちに[岡本]{読み=おかもと}と呼ばれる。詳しくは[](#fig-layers)を見よ。
```

**読み方の規則**

- 波括弧の中は、空白で区切った項目の列である。区切りの空白は、半角の空白とタブとする。全角の空白は区切りにしない。項目は `#id`、`.class`、`名前=値`、先頭の `@` の4種類とする。`@` は波括弧の最初の項目にだけ書け、後ろに空白を置く。`{@読み=x}` のように空白のないものは、記法として読まない。
- `#id` は、1つの波括弧に1つだけ書ける。2つ以上あるときは、記法として読まない。
- 見出しの行の末尾の波括弧は、直前が `[語]` であっても、`#id` を見出しの固定ID にする。見出しの固定ID を除いた後、見出しの論理テキストの末尾に残る空白は除く。
- 脚注の参照（`[^名前]`）の直後の波括弧は、`[語]` の直後として扱わない。
- `[語]` の直後の波括弧は、すべての項目が上の4種類のどれかであるときだけ記法として読む。`[語]` は、同じブロックの中で対になる角括弧か、リンクとする。
- `[語]` の直後でない波括弧は、すべての項目が `#id` か `.class` であるときだけ記法として読む。
- 記法として読まない波括弧（`{name}`、`{a=b}` だけのものなど）は、書いたとおりの文字として論理テキストに入れる。
- 書き損じは警告する。`[語]` の直後の波括弧が、`#`・`.`・`@` で始まるか、`=` か全角の `＝` を含むのに、記法として読めないときは、`MalformedAttributes` の所見を残す（文字は書いたとおりに論理テキストに入れる）。同じ行に閉じる `}` がないときは、`{` の後ろが `#`・`.`・`@` と名前の文字、または `名前=`・`名前＝` の形なら、`{` から行の終わりまでを同じ所見にする。次の `{` が `}` より先にあるときも、閉じていないとみなす。`..` で始まり `=` を含まないものは、省略の記号として書いた文字とみなし、報告しない。`[語]` の直後でない `{name}` のような波括弧は報告しない。
- 太字や打ち消し線にならずに文字として残った `**`・`~~` は、1つのブロックの中で左から順に組にし、組ごとに `UnreadStrong`・`UnreadStrikethrough` の所見を残す。始まりの記号は後ろに、終わりの記号は前に、空白でない文字があるものに限る。ちょうど2つ続く記号だけを数え、`***` は数えない。片方だけ残った記号、エスケープした記号、コード・HTML・URL の中の記号は報告しない。
- 波括弧を文字として書きたいときは `\{` と書く。
- 記法として読んだ波括弧と、属性を付けた語を囲む角括弧は、論理テキストに入れない。語の文字は入れる。
- `id` に使える文字は、空白・`{`・`}` を除くすべての文字とする。書いたとおりに比べる。相互参照のリンク先に書きやすいように、半角の英数字・`-`・`_`・`.` を勧める。
- `名前` は、空白・`=`・`{`・`}`・`"` を含まず、`#`・`.`・`@` で始まらない文字列とする。`値` は、空白と `}` を含まない文字列か、`"` で囲んだ文字列（中の `"` は `\"`）とする。
- 1つの波括弧に同じ名前の属性が2つあるときは、前のものだけを載せ、`MalformedAttributes` の所見を残す。
- 項目ごとの結果は次のとおりである。

| 項目 | 結果 |
|---|---|
| `#id`（見出しの行の末尾の波括弧） | 見出しの固定ID |
| `#id`（画像だけの行の波括弧） | 図の固定ID。2つ目からは `MalformedAttributes` の所見を残す |
| `#id`（そのほか） | その位置のアンカー。`[語]{#id}` では語の頭に置く |
| `.class` | 載せない。`ClassSpec` の所見を残す |
| `名前=値`（名前が「指示」の名前） | 載せない。`InstructionAttribute` の所見を残す |
| `名前=値`（そのほか） | 属性。先頭に `@` があれば語の宣言、なければその箇所だけの属性 |

- 「指示」の名前は、`class`・`ruby`・`kenten`・`tcy`・`nobreak`・`index`・`abbr` とする。表は `extensions.rs` に1つ置く。指示の名前を決めるのは `rule-language` なので、決まったらこの表を合わせる。ほかの名前は、すべて「情報」として載せる。

**同じ読み取りで扱う、ほかの記法**

- **対応する本文のない脚注の参照**：パーサーは `[^名前]` を文字として返す。言巻が `[^名前]` を読み、結びつく先のない `FootnoteRef` にする。文字は論理テキストに入れない。
- **裸の URL**：`http://` か `https://` で始まる文字列をリンクにする。URL は半角の文字が続くあいだとし、空白・`<`・全角の文字で終わる。末尾の `.`・`,`・`:`・`;`・`!`・`?`・`"`・`'` と、対になる `(` のない `)`、対になる `[` のない `]` は URL に含めない。文字は論理テキストに入れる。

### 検査

#### lint

| Field | Detail |
|-------|--------|
| Intent | 共通モデルと所見から、本文の問題を報告の列にする |
| Requirements | 4.5, 9.7, 9.8, 9.9, 11.8, 12.1〜12.18, 13.1 |

**Responsibilities & Constraints**

- 共通モデルを変えない。問題を見つけても、利用する側は同じ `Document` を使い続けられる。
- 報告は、ファイルの順、ソースの始めの位置、終わりの位置、種類の名前の順に並べる。範囲のない報告は、そのファイルの先頭に置く。
- 説明の文は日本語で書く。
- 報告の型と位置の型は `report` のものを使う（R1〜R5）。種類の名前・重さ・説明の文を決めるのは、この spec である。
- 画像があるかどうかは、`AssetLookup` に尋ねる。`FsAssetLookup` は、パスを `/` で分け、フォルダごとに中の名前を読み、名前が1文字も違わないものがあるときだけ「ある」とする。OS が大文字と小文字を区別するかどうかに左右されない。根の外に出るパス、根より下のシンボリックリンクとジャンクション、`\` を含むパス、ドライブ名で始まるパス、フォルダは「ない」とする。読んだフォルダの一覧を覚えるので、検査のたびに作り直す。

##### Service Interface

`Diagnostic` は、`report` の報告の型（R1）を指す。

```rust
/// 文書を検査する。1つのファイルで判定できる項目と、文書で判定する項目の両方を返す。
pub fn lint_document(document: &Document, assets: &dyn AssetLookup) -> Vec<Diagnostic>;

/// 1つのファイルだけを検査する。ファイルの中だけで判定できる項目を返す。
pub fn lint_file(file: &ParsedFile, assets: &dyn AssetLookup) -> Vec<Diagnostic>;

/// 報告の種類の名前と重さ。
#[non_exhaustive]
pub struct Rule { pub code: Code, pub severity: Severity }
impl Rule { pub fn report(self, path: ProjectPath, message: impl Into<String>) -> Report; }

/// 開けないファイルの種類。ファイルを開く側（check::body）が、この種類で報告を作る。
pub const UNREADABLE_FILE: Rule;

/// 本文についての報告の種類の一覧。
pub const RULES: &[Rule];

/// 画像のファイルがあるかどうかを答える。
pub trait AssetLookup {
    /// path はプロジェクトの根からの `/` 区切りの相対パス。
    fn lookup(&self, path: &str) -> AssetStatus;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AssetStatus { Found, Missing }

/// ファイルシステムを読んで答える AssetLookup。
pub struct FsAssetLookup { /* プロジェクトの根 */ }
impl FsAssetLookup { pub fn new(root: impl Into<std::path::PathBuf>) -> Self; }
```

**報告の種類**

| 種類の名前 | 重さ | 判定する範囲 | 内容 | 要件 |
|---|---|---|---|---|
| `body/invalid-utf8` | エラー | ファイル | UTF-8 として読めない。範囲は付けず、読めなかったバイト位置を説明の文に書く | 13.1 |
| `body/unreadable-file` | エラー | ファイル | 本文のファイルを開けない。`check/body` が報告する | 15.1 |
| `body/front-matter-invalid` | エラー | ファイル | front matter を YAML として読めない | 10.5 |
| `body/format-emphasis` | 警告 | ファイル | 強調・太字・打ち消し線。太字や打ち消し線にならずに文字として残った `**`・`~~` の組 | 12.7 |
| `body/format-class` | 警告 | ファイル | クラスの指定 | 12.7 |
| `body/format-html` | 警告 | ファイル | HTML ブロックと HTML のタグ（画像の代替テキストの中のタグも含む） | 12.7 |
| `body/format-instruction` | 警告 | ファイル | 本文の属性に書いた「指示」 | 11.7、12.9 |
| `body/attribute-malformed` | 警告 | ファイル | 書き損じた本文の属性（`[語]` の直後の読めない波括弧、同じ名前の属性の重なり、図の行の2つ目からの固定ID） | 12.18 |
| `body/setext-heading` | 警告 | ファイル | Setext 形式の見出し | 12.8 |
| `body/indented-code` | 警告 | ファイル | 字下げだけで書いたコードブロック | 12.8 |
| `body/trailing-space-break` | 警告 | ファイル | 行末の空白2つで書いた改行 | 12.8 |
| `body/unknown-alert` | 警告 | ファイル | 決まった5つ以外の種類の注記 | 4.5 |
| `body/undefined-link-reference` | 警告 | ファイル | 定義のない参照リンク | 12.16 |
| `body/image-not-found` | エラー | ファイル | 画像のファイルが無い。探したパスを説明の文と `data` の `searched-path` に入れる | 12.10、9.8 |
| `body/image-absolute-path` | 警告 | ファイル | 画像のパスが絶対パス | 9.9 |
| `body/footnote-undefined` | エラー | ファイル | 対応する本文のない脚注の参照 | 12.11 |
| `body/footnote-unused` | 警告 | ファイル | 参照されない脚注の本文 | 12.11 |
| `body/duplicate-id` | エラー | 文書 | 同じ固定ID。箇所ごとに1件。ほかの箇所を `related` に入れる | 12.3、12.4 |
| `body/unresolved-reference` | エラー | 文書 | 参照が指す ID が無い | 12.5 |
| `body/attribute-conflict` | エラー | 文書 | 同じ語の宣言で、同じ属性の値が食い違う。宣言ごとに1件。ほかの宣言を `related` に入れる | 11.8 |

- URL で書いた画像は確かめない（9.7）。絶対パスの画像は、`body/image-absolute-path` だけを報告し、あるかどうかは確かめない。
- 同じ名前の脚注の本文が1つのファイルに2つあるときは、参照は最初の本文に結びつき、2つ目は `body/footnote-unused` になる。
- `body/duplicate-id` の2つ目以降の箇所には、代わりの ID の候補を付ける。候補は、ID ごとに `IdTable::unused_ids` を1つ作り、箇所の順に取り出す。こうすると、ほかの箇所に出した候補と重ならず、箇所が多くても2乗の時間がかからない。候補は、説明の文と `data` の `suggestion` に入れる。本文は書き換えない。
- 状態が `Ambiguous` の参照は報告しない（12.6）。
- `body/duplicate-id` と `body/attribute-conflict` の `related` には、ほかの箇所を文書の順に 20 件まで入れる。箇所ごとに必ず1件の報告があるので、位置が抜けることはない。件数を限らないと、箇所の数の2乗の大きさになる。
- `body/attribute-conflict` は、語が空のものと、語に U+FFFC（コードを置き換えた記号）を含むものを比べない。中身の違うコードが同じ語に見えるためである。
- `lint_file` は、判定する範囲が「ファイル」の種類だけを返す。`lint_document` は、すべてのファイルの「ファイル」の種類と、「文書」の種類を返す。

**Implementation Notes**

- Integration：種類の名前・重さの表は `lint/mod.rs` に1つ置く。`file_rules` と `document_rules` は、この表から報告を作る。
- Validation：`tests/body_lint.rs` は、メモリの上の `AssetLookup` を使い、ファイルを置かずに確かめる。`FsAssetLookup` は、一時フォルダを使うテストで、大文字と小文字の違う名前を「無い」とすることを確かめる。
- Risks：種類の名前は、利用者の設定や CI が参照するようになる。足すのは自由だが、名前を変えるときは「Revalidation Triggers」に従う。

### CLI

#### kotomaki::check::body

| Field | Detail |
|-------|--------|
| Intent | 検査のコマンドから本文のリンターを呼び、報告を返す |
| Requirements | 15.1, 15.2, 15.3, 15.4 |

**Responsibilities & Constraints**

- 受け取るのは、プロジェクトの根、文書のすべての本文のファイルの列、読み方の設定である。返すのは報告の列だけとする。出力の形式（15.1、15.2）と終了コード（15.3）は、土台が報告の重さから決める。
- 読み方の設定は、土台が渡した値を `BodyProfile` に写して `read_file` に渡す（15.4）。`kotomaki.toml` を自分では読まない。書いてないときの既定の値と、決まった値でないときのエラーは `project-layout` が受け持ち、決まった値でないときは、このコンポーネントは呼ばれない。
- 検査の対象を絞ったときも、文書の全体を読んで検査し、すべての報告を返す。報告を選ぶのは土台である。
- 画像の確認には `FsAssetLookup` を使う。
- ファイルを開けなかったとき（権限など）は、`body/unreadable-file` をエラーとして報告し、`range` は付けない。ほかのファイルの検査は続ける。この報告は、ファイルを開く `check/body` が作る。

##### Service Interface

```rust
/// 文書に本文のリンターをかけ、報告を返す。
pub(crate) fn check(project: &Project) -> Vec<Report>;
```

この文書のほかの箇所の `check_body` は、この関数を指す。型は `check/mod.rs` の `Check` に合わせる。

**Implementation Notes**

- Integration：土台に検査を登録する行を2つ足す。
- Validation：一時フォルダに原稿を置き、検査のコマンドを実行して、JSON の出力と終了コードを確かめる（`tests/check_body.rs`）。
- Risks：`project-layout` が `Check` の型を変えると、このコンポーネントの引数が変わる。エンジンの作りは変わらない。

## Data Models

### Domain Model

```mermaid
erDiagram
    Document ||--o{ ParsedFile : files
    ParsedFile ||--o{ Block : blocks
    ParsedFile ||--o| Metadata : metadata
    ParsedFile ||--o{ SyntaxNote : notes
    Block ||--o{ Block : children
    Block ||--o| LogicalText : text
    LogicalText ||--|{ Segment : segments
    LogicalText ||--o{ Inline : inlines
    Document ||--|| IdTable : ids
    Document ||--o{ Reference : references
    Document ||--o{ WordDeclaration : declarations
```

- `ParsedFile` は、1つのファイルの内容と読み方の設定だけで決まる値である。作った後は変えない。
- `Document` は、`ParsedFile` の列と、そこから計算した表を持つ。ファイルを1つ差し替えるときは、`assemble` をやり直す。
- 型と項目は「Components and Interfaces」に書いた。

### 決定性

- 結果を決めるのは、ファイルのパス・バイト列・並び順と `ReadOptions` だけである。環境変数、言語の設定、現在の時刻、乱数を使わない。
- 文字の比べ方は、どこでも符号位置の順とする。
- `FsAssetLookup` の結果は、ファイルシステムの中身だけで決まり、OS の大文字と小文字の扱いによらない。

## Error Handling

### Error Strategy

読み込みと検査は、失敗を表す `Result` を返さない。入力の問題は、共通モデルに載せる・所見に残す・報告する、のどれかで表す。

### Error Categories and Responses

| 起きること | 読み込みの結果 | 報告 |
|---|---|---|
| UTF-8 として読めない | ブロックのない `ParsedFile`。`utf8_failure` に位置 | `body/invalid-utf8`。ほかのファイルは読む |
| front matter を読めない | メタデータは空。本文は読む | `body/front-matter-invalid` |
| Markdown の構文として閉じていない（閉じない囲み、対にならない括弧など） | パーサーが CommonMark の規則で読んだ結果 | なし |
| 記法として読めない波括弧 | 文字として論理テキストに入れる | `[語]` の直後の書き損じは `body/attribute-malformed`。ほかはなし |
| 読み方の設定の値が決まった値でない | `check_body` は呼ばれない | `project-layout` が報告する |
| 画像のフォルダを読めない（権限など） | — | `AssetStatus::Missing` として扱い、`body/image-not-found` |

**UTF-8 として読めないファイルの位置**：要件 13.1 は「読めなかった位置」の報告を求め、`project-layout` の要件 9 は、このファイルの報告から `range` を省く。行と桁は UTF-8 として読めた文字列から数えるので、読めないファイルでは求められない。そこで、`range` は付けず、読めなかったバイト位置を説明の文に書く（例：「先頭から 1234 バイト目から UTF-8 として読めません」）。`data` の `offset` にも入れる（`offset` は 0 から、説明の文は 1 から数える）。型で読みたい利用する側は `ParsedFile::utf8_failure` を使う。

### Monitoring

ログは出さない。問題はすべて報告の列で返す。

## Testing Strategy

### Unit Tests

- `markdown::japanese`：和文の表の境界の文字（U+2FFF と U+3000、U+FFEF と U+FFF0、`…` と `.`）と、行をつなぐ規則の4通り（和文＋和文、和文＋英字、英字＋和文、英字＋英字）。
- `model::text`：`Verbatim`・`Replaced`・`Inserted` の区間をまたぐ範囲を `to_source` に渡し、範囲の列と順を確かめる。`from_source` に、記号の上・置き換えた文字の途中・文字の上の位置を渡す。
- `markdown::decode`：BOM つきのファイルで、論理テキストに BOM が入らず、ソースの位置が3バイト分ずれないこと。途中で切れた UTF-8 で、読めなかった位置が返ること。
- `markdown::extensions`：波括弧の項目の読み取り（引用符つきの値、`\{`、記法として読まない `{name}` と `{a=b}`、`[語]{@ …}`、リンクの直後の波括弧）。
- `model::ids::suggest_unused_id`：`a-2` が使われているときに `a-3` を返すこと。

### Integration Tests（ゴールデンテスト）

`tests/body/golden/` の入力を読み、ブロックの木・論理テキスト・区間・インライン要素・所見を決まった文字列に書き出して、コミットした期待する結果と比べる。環境変数 `KOTOMAKI_UPDATE_GOLDEN=1` を付けて実行すると、期待する結果を書き直す。

- 技術文書の設定：要件 4 と 5 の要素を1つずつ含む原稿。入れ子（引用の中のリスト、リスト項目の中のコードブロック、脚注の中の段落）を含む。
- 論理テキスト：要件 2 の 1〜15 を1項目ずつ確かめる段落の集まり。
- 小説の設定：1行1段落、空行が続く箇所、区切り線、文字のある行の次の `---`、先頭と末尾の空行、見出しの前後の空行、行の頭の全角の空白。同じ原稿を技術文書の設定でも読み、段落と場面転換のほかが同じになることを確かめる。
- 拡張の記法：見出しの ID、アンカー、図と ID とキャプション、語の宣言、その箇所だけの属性、クラスの指定、指示の属性。
- front matter（`front_matter.rs` の単体テストに置く）：値の型ごとの例、BOM の後ろの front matter、文書の途中の `---`〜`---`、読めない YAML。
- 複数のファイル：節がファイルをまたぐ文書、同じ名前の脚注を持つ2つのファイル、ファイルをまたぐ参照。

### 性質のテスト

- `tests/body_position.rs`：`tests/body/golden/` のすべての入力のすべての論理テキストについて、次を確かめる。（1）区間が論理テキストの全体をすき間なく覆う。（2）1文字ずつの範囲を `to_source` に渡すと、空でない範囲が1つ以上返る。（3）`Verbatim` の区間では、ソースの切り出しが論理テキストの切り出しと同じになる。（4）返ったソースの位置を `locate_source` に渡すと、同じブロックと、もとの文字を含む位置が返る。
- CRLF：入力の改行を CRLF に置き換えて読み、論理テキストが LF のときと同じになることを確かめる。
- 決定性：同じ入力を2回読み、書き出した結果が同じになることを確かめる。
- `tests/body_robustness.rs`：記法の断片（`#`、`>`、`` ` ``、`[`、`{#`、`---`、`[^`、全角の空白、CRLF、BOM、途中で切れた UTF-8 など）を、決まった種の乱数で組み合わせた入力を、2つの設定で読む。止まらないことと、位置の対応の性質（1）（2）を確かめる。

### リンターのテスト

- 報告の種類ごとに、報告する例と報告しない例を1つずつ。
- ID の重複が3か所あるとき、3件の報告が返り、2つ目と3つ目に違う候補が付くこと。重複した ID を指す参照を報告しないこと。
- `lint_file` が、ID の重複・参照切れ・語の宣言の食い違いを返さないこと。
- 報告の並び順が、ファイルの順とソースの位置の順になること。
- `FsAssetLookup`：`a.png` があるフォルダで `a.PNG` を「無い」とすること。

### E2E Tests

- 一時フォルダに、問題のない原稿を置いて検査のコマンドを実行し、本文の報告がなく、終了コードが成功になること。
- 参照切れのある原稿で、JSON の出力に `body/unresolved-reference` が入り、エラーがあるときの終了コードで終わること。
- 小説の設定を書いたプロジェクトで、1行1段落として読んだ結果になること（2行目に置いたアンカーへの参照が解決し、文字のある行の次の `---` で Setext 形式の警告が出ないこと）。
- 検査の対象を1つのファイルに絞っても、別のファイルにある ID への参照が「参照切れ」にならないこと。

## Performance & Scalability

- 読み込みは、パーサーの1回の走査と、ブロックごとに文字数に比例する処理だけで行う。`assemble` と `lint_document` は、ブロックの数とインライン要素の数に比例する。
- 目標は `tech.md` の基準（技術文書 300 ページのビルドが 10 秒以内）に従う。1000 ページ相当（約 2MB）の原稿を読んで検査する時間を、実装の最後に測って記録する。
- 段落を編集してから 50ms 以内の目標に向けて、この spec はファイルを単位に読み直せる入口を用意する。段落を単位に読み直す仕組みは `incremental-engine` が受け持つ。

## 文書の修正

要件 14 の修正は、次の内容とする。既存の「注釈が一致した本文の範囲に属性を付ける」挙動の文は変えない（14.3）。

| ファイル | 直す内容 |
|---|---|
| `doc/言巻_要件定義.md` | 「中心となる考え方」と4層の表に、本文が「情報」の属性を持てることを足す |
| `doc/言巻_本文要件.md` | 位置付けと要件 7 に、本文に書ける属性は「情報」だけであることを足す。「本文の要素」に、属性・語の宣言の行を足し、アンカー・図の ID・キャプションの書き方を書く。要件 6 を「脚注は本文に置く」に直す |
| `doc/言巻_注釈ルール要件.md` | 入力に、本文の属性（語の宣言の一覧と、その箇所だけの属性）を足す。「ぶつかったとき」に、注釈を優先することと、本文の中ではその箇所だけの属性を優先することを足す。「情報」に、本文の属性も既定では印刷に出さないことを足す |
| `doc/プロジェクトの構成とCLI.md` | 種別の一覧に `body/…` を足し、本文を読まないと書いた文と、読めない本文がエラーにならないと書いた文を直す。`check/body` をつなぐときに行う |
| `.kiro/steering/product.md` | 「本文には見た目もクラスも書かない」を残し、語に結びつく「情報」は本文に書けることを足す |
| `.kiro/steering/structure.md` | 4層の表の本文の行に「情報の属性」を足す |
| `.kiro/steering/roadmap.md` | 「相談事項（未決）：本文の属性」を、結論（許す。書けるのは情報だけ）と決めた日（2026-12-25）を書いた節に直す |

## 規模の見込み

タスクは 25〜28 本を見込む。内訳は、前提の確認 1、文書の修正 2、共通モデルの型 1、論理テキストと位置の対応 3、Markdown の読み込み 10（UTF-8 と BOM 1、ブロック 2、インライン 2、拡張の記法 2、図 1、front matter 1、小説の設定 1）、文書の組み立て 3、リンター 4、テストの土台と性質のテスト 2、CLI へのつなぎ込み 2 である。brief の見込み（25〜30）に収まる。タスクを作る段で 30 を超えたら、要件ディスカッションの結論のとおり、本文のリンター（`lint/` と `check/body/`、要件 12 と 15）を別の spec に分ける。分けるときの境界は `SyntaxNote` と `Document` の2つの型で、エンジンの作りは変わらない。

## 設計ディスカッションで決めたこと（2026-12-25）

開発者が、次の結論をまとめて承認した。

| 項目 | 結論 |
|---|---|
| 拡張の記法 | 「拡張の記法」の節の書き方で進める。記号は半角だけを読み、全角の `｛＃｝` は文字として扱う。日本語入力のままでは `[` と `{` を打てないので、半角に切り替えて打つ（Markdown のリンクと同じ）。書き損じは `body/attribute-malformed` で警告する |
| 脚注と属性の形 | どちらも `Inline` の形で表し、1つの型にはまとめない。`説明` を脚注として出すのは、注釈の指示で行う（後の spec） |
| 小説の設定 | 区切り記号は CommonMark の区切り線だけ。`＊` や `◇` だけの行は段落。場面転換は最上位にだけ置く。`---` で始まるファイルの front matter の規則は、技術文書の設定と同じ |
| 「指示」の名前 | `class`・`ruby`・`kenten`・`tcy`・`nobreak`・`index`・`abbr` の7つで始め、`rule-language` が決まったら合わせる |
| フォルダと名前 | `model/`・`markdown/`・`lint/`・`check/body/`。CLI のフォルダは、報告の区分 `body` とそろえて `check/text` から変えた |
| UTF-8 として読めないファイル | `range` を付けず、読めなかったバイト位置を説明の文に書く |
| 場面の番号 | 最上位の見出しごとに 0 から数える |
| 重さが未定だった報告 | `body/front-matter-invalid` と `body/attribute-conflict` はエラー |
| 裸の URL の範囲 | 半角の文字が続くあいだだけ。全角の文字で終える |
| 規模 | 25〜28 タスクの見込み。タスクを作る段で 30 を超えたら、本文のリンターと CLI へのつなぎ込みを別の spec に分ける |

`project-layout` に求めること（R1〜R8）は、`main` のコードがどれも満たしている（段 0 で確かめた）。
