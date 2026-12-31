---
inclusion: manual
updated_at: 2026-12-31
---

# Roadmap

## Overview

git で管理できるテキストに、注釈とスタイル（CSS）を合成して組む日本語組版システムを作る。要件は `doc/言巻_*.md` で定める。この文書は、要件を spec に分ける方法と作る順番を決める。

いま spec に分けるのは、要件定義の「段階」の1（本文＋注釈＋CSS とエディタ）のうち、VS Code の拡張機能（エディタの段階0）までとする。スタイルを適用した画面のまま編集するエディタと段階2以降は、「後の段階」に見出しだけを置く。

## Approach Decision

- **Chosen**: 要件定義の段階の順に作り、HTML 出力だけを早める。段落内の照合（`rule-matching`）ができた時点で `html-output` を始め、章をまたぐ条件（`rule-context`）と並行して進める。
- **Why**: 注釈の仕様の誤りを、組んだ結果で早く見つけられる。定義し直しとファイルの重ね方は `rule-language` で先に決めたので、後から中心部分を作り直さずに済む。
- **Rejected alternatives**:
  - 注釈エンジンをすべて作ってから HTML に進む：手戻りの範囲は読みやすいが、組んだ結果を長い間見られない。
  - 本文・注釈・HTML・エディタを最小の機能で通してから広げる：最も早く動くが、定義し直しと重ね方を後から足すと、評価エンジンの中心を作り直しやすい。

## Scope

- **In**: 共通モデル、Markdown の読み込み、注釈ルールの文法と評価、青空文庫形式の取り込み、HTML＋CSS の出力、リンター、一致結果のスナップショット、差分の評価、LSP サーバーと VS Code の拡張機能
- **Out**: ページ組版と PDF、本文の include・条件付き出力・数式・定義リスト・自動採番、pasta DSL、小説家になろう形式、新聞の割付、スタイルを適用した画面での編集

## Constraints

- 表示に関わらない部分は、Linux と Windows で同じように動かす。
- 同じ入力からは、環境や言語の設定によらず同じ出力を返す。
- 段落を編集してから表示が更新されるまで 50ms 以内、技術文書 300 ページのビルドは 10 秒以内。想定する最大の規模は、文庫 500 ページ、技術文書 1000 ページ。
- 公開する crate は MIT ライセンスとする。

### 使う技術の候補を調べた結果（2026-12-25、crates.io と npm）

採用は各 spec の設計で決める。

- `regex-automata` 0.4.19 の一致の種類は `All` と `LeftmostFirst` だけで、「最も左で最も長い一致」はない。`aho-corasick` 1.1.5 には `LeftmostLongest` がある。この差を `rule-matching` の設計で埋める。
- BudouX の Rust 版は複数ある。`budoux` crate は 2022 年から更新がない。更新が続いているのは `budoux-phf-rs`、`celesta-budoux`、`budouy`。固定したモデルの JSON を読めるかを `rule-context` の設計で比べる。日本語のモデル `ja.json` は約 20KB で、npm の `budoux` のライセンスは Apache-2.0。
- `tower-lsp` は 2023 年から更新がない。`tower-lsp-server`、`async-lsp`、`lsp-server` は 2026 年に更新がある。
- `lightningcss` と `cssparser` は MPL-2.0。依存として使えるが、ソースを変えて配るときは変えたファイルの公開が要る。
- Markdown のパーサーは、`document-model` が `pulldown-cmark`（MIT）に決めた。

## Boundary Strategy

- **Why this split**: 本文を読む処理、ルールの書式、ルールの評価、出力を分ける。書式と評価を分けると、青空文庫形式の取り込みは評価エンジンを待たずに作れる。
- **Shared seams to watch**:
  - **本文の属性**：下の「本文の属性（2026-12-25 決定）」。`document-model`、`rule-language`、`rule-matching` にまたがる。
  - **領域の位置**：段落の頭からの相対位置で持つ案（設計メモ）を `rule-matching` の設計で確かめる。`incremental-engine` で作り直さないため。
  - **評価の結果の型**：`html-output`、`match-snapshot`、`lsp-server` が同じ型を読む。出どころ（フォルダ、ファイル、定義名）を最初から持たせる。
  - **報告の形式**：各 spec のリンターの報告を、機械で読める1つの形式にそろえる。形式は `project-layout` が決めた。
  - **フォルダの継承**：`_kotomaki.rules` と `_kotomaki.css` は、`project-layout` が作る同じ一覧を使う。

## 本文の属性（2026-12-25 決定）

本文の要素が属性を持つことを許す。開発者の相談を受け、`document-model` の要件ディスカッションで決めた。

- 本文に書けるのは「情報」（読み、正式名称、分類、説明など）だけとする。「指示」は注釈に書き、本文に書けば警告する。
- 語の宣言（文書の中の同じ語すべてに効く）と、その箇所だけの属性を区別する。
- 注釈が一致した本文の範囲に属性を付ける挙動は変えない。

規則と書き方は [本文要件](../../doc/言巻_本文要件.md) の「本文の属性」に定める。ほかの brief で「本文の属性を許すと決まった場合」とした項目は有効とする。

## 版の段

若い版から取る。公開済みの版の行は消す。

| 版 | 目標 | spec（並びは依存の順） |
|---|---|---|
| **v0.1.0** | 本文＋注釈＋CSS から HTML を出力する CLI（要件定義の段階1の 1 と 2） | `rule-matching`・`aozora-import` → `rule-context`・`html-output` → `match-snapshot`＝**5 本**（完了：`project-layout`・`document-model`・`rule-language`） |
| **v0.2.0** | VS Code で注釈を確かめながら書ける（エディタの段階0） | `incremental-engine` → `lsp-server`＝**2 本** |

- **数**: 5＋2 ＝ **7**（ほかに完了 3）。

## 完了サマリ

| Wave | 完了日 | ユニット（PR） | 一行要約 |
|---|---|---|---|
| C1 | 2026-12-25 | `project-layout`（PR #13） | `kotomaki.toml`、本文の並び、フォルダの継承、報告の形式と、CLI の `list`・`check` |
| C1 | 2026-12-26 | `document-model`（PR #15） | 共通モデル、論理テキストと元の位置の対応、Markdown の読み込み（技術文書と小説）、本文のリンター |
| C2 | 2026-12-31 | `rule-language`（PR #17） | 注釈ファイルの文法と仕様書、読み取り、重ね合わせ、正規化した書き出しと、CLI の `check`・`list` への反映 |

## ウェーブ編成（着手順の基準・2026-12-30 棚卸2）

- 1ウェーブは最大6本。同じソースのファイルを触る spec は、同じウェーブに入れない。
- `Cargo.lock` を触れるのは、同時に1本だけとする。2本目は、1本目が `main` に入ってから実装を始める。要件・設計・タスクは待たずに進めてよい。
- spec の間の分担は、crate ではなくサブフォルダの単位で決める（2026-12-25 開発者の承認。`project-layout` の要件ディスカッション）。
  - ほかの spec が受け持つフォルダは使うだけにする。変えたいときは、受け持つ spec に頼む。
  - `lib.rs`・`Cargo.toml`・検査の登録は、どの spec も行を足すだけにする。
  - `Cargo.lock` は、後から `main` に入る側が作り直す。

| Wave | ユニット（並べた順） | 開始コマンド | 編成根拠 |
|---|---|---|---|
| **C2**（1 本・✅ 完了） | ① `rule-language`（v0.1.0） | `/kiro-start rule-language` | 触るファイルは `crates/kotomaki-rules/`、`crates/kotomaki/src/` の `check/rules/`（新規）・`check/mod.rs`・`list.rs`・`output.rs`、`crates/kotomaki-core/src/markdown/extensions.rs` の指示の名前の表、`doc/` の仕様書、`Cargo.lock`。残りの7本はどれも、直接か間接にこの spec を待っていた |

### その先のウェーブ（2026-12-30 の見込み）

見込みなので、次の棚卸で確かめ直す。C5 が終わると v0.1.0 の spec はなくなり、`/release 0.1.0` に進める。

| ウェーブ | spec | 入る条件 | 要件定義 |
|---|---|---|---|
| C3 | `rule-matching`・`aozora-import` | `rule-language` は `main` に入った。`rule-matching` の規模を測り直し、分割するかを決める | Opus |
| C4 | `rule-context`・`html-output` | `rule-matching` が `main` に入った後 | Opus |
| C5 | `match-snapshot` | `rule-context` と `aozora-import` が `main` に入った後 | Opus |

```
Wave C3（見込み）2本（v0.1.0 2本）
【本来の次の版 v0.1.0】
Opus
/kiro-start rule-matching
/kiro-start aozora-import
```

```
Wave C4（見込み）2本（v0.1.0 2本）
【本来の次の版 v0.1.0】
Opus
/kiro-start rule-context
/kiro-start html-output
```

```
Wave C5（見込み）1本（v0.1.0 1本）
【本来の次の版 v0.1.0】
Opus
/kiro-start match-snapshot
```

### クラウドでは進めない spec

なし。残りの7本とも、文書づくりも実装も Linux で進められる。

### 直列の列

- `crates/kotomaki-rules/`: `rule-language`（完了） → `rule-matching` → `rule-context` → `match-snapshot` → `incremental-engine`
- `crates/kotomaki-core/`: `project-layout`（`report/`・`project/`・完了） → `document-model`（`model/`・`markdown/`・`lint/`・完了） → `incremental-engine`
- `crates/kotomaki/`（CLI）: `project-layout` が土台を作った（完了）。その後の spec は、受け持つフォルダに検査やコマンドを足し、登録の行だけが重なる（`document-model` は `check/body`・完了、`rule-language` は `check/rules.rs` と `rules.rs`・完了）。C3 と C4 では、後から実装する側が `main` を取り込んで登録を足す

## spec 台帳（brief を持つ 7 本と、完了 3 本）

| spec | 段 | 何をするか | 規模 | 並び | 前提（先に着地） | Fable |
|---|---|---|---|---|---|---|
| `completed/document-model` | ✅ 完了 | 本文を共通モデルと論理テキストにし、元の位置に戻せるようにする | L（30） | − | − | − |
| `completed/project-layout` | ✅ 完了 | 原稿のファイルの並べ方とフォルダの継承を決め、CLI の土台を作る | M（21） | − | − | − |
| `completed/rule-language` | ✅ 完了 | 注釈ファイルの文法、定義し直し、重ね方、正規化した書き出しを決める | L（29） | − | − | − |
| `rule-matching` | 優先・区分 A | 段落の中で注釈ルールを照合し、情報と指示の付いた領域を作る | L（28〜34） | 先頭 | − | − |
| `aozora-import` | 優先・区分 A | 青空文庫形式を本文と注釈に分けて取り込み、検証用のコーパスを作る | M（15〜20） | 先頭（`rule-matching` と並行） | − | − |
| `rule-context` | 優先・区分 A | 何回目の出現か、会話文、文節の境界、個別の上書きを条件にする | M（20〜24） | `rule-matching` の後 | `rule-matching` | − |
| `html-output` | 優先・区分 A | 本文と注釈と CSS から HTML を出力し、スタイルを検査する | L（22〜26） | `rule-matching` の後（`rule-context` と並行） | `rule-matching` | − |
| `match-snapshot` | 優先・区分 A | 一致結果をスナップショットにし、変化を PR の diff で見せる | M（12〜16） | `rule-context` と `aozora-import` の後 | `rule-context`・`aozora-import` | − |
| `incremental-engine` | 優先・区分 A | 編集した段落と、影響を受けた段落だけを評価し直す | M（18〜22） | `rule-context` の後 | `rule-context` | − |
| `lsp-server` | 優先・区分 A | VS Code で、注釈の色分け・ルビの読み・警告を見られるようにする | M（18〜22） | `match-snapshot` と `incremental-engine` の後 | `match-snapshot`・`incremental-engine` | − |

## テーマ別の決めごと

### 棚卸2の分割と起票（2026-12-30）

なし。

### 段階1（2026-12-25 `/kiro-discovery` で起票）

- **決めたこと**: 「Approach Decision」「Boundary Strategy」のとおり。本文の属性は、起票の後の要件ディスカッションで決めた（「本文の属性（2026-12-25 決定）」）。

## 覚え書き

- `focus.md` はまだない。件数と優先順位は「版の段」と「spec 台帳」で分かるので、必要になるまで作らない。
- `document-model` と `rule-language` のテストは、Windows ではまだ動かしていない。最後に `test-windows` が成功したのは、`project-layout` が入った `60456a2`（2026-12-25）である。`/release 0.1.0` の前に、GitHub Actions の `crates.io` を `publish` をオフにして1回動かす。
- 括弧の入れ子が上限の 250 段ある注釈の行を読むと、デバッグビルドはスタックを約 900 KB 使う。Windows の主スレッドは 1 MB なので、実機で確かめる。リリースビルドは 256 KB 以下で足りる。

## 直接修正候補

なし。棚卸2で見つけた文書の古い記述3件は、その場で直した（「棚卸2の裁定」）。

## 棚卸2の裁定（2026-12-30・main `d094623`）

- C1 の2本（`project-layout`・`document-model`）が `main` に入った。その後に新しい起票はなく、次のウェーブの見込みも残っていたので、C2 の `rule-language` だけを測り直した。ほかの7本は、棚卸1の見積もりと、完了した2本からの申し送りをそのまま使う。
- `rule-language` の規模を L（26〜30）に直した。完了した2本の実績（21 と 30）と、`list`・指示の名前の表・`doc/` の修正が加わったことによる。30 以内なので分割しない。
- 要件定義のモデルは Fable のままとする。注釈ファイルの文法は先例のない公開の書式で、後の全 spec と利用者のファイルが従うためである。
- C2 は1本だけとする。残りの7本は、直接か間接に `rule-language` を待つ。v0.2.0 の2本も `rule-context` を待つので、割り込みに使えない。
- その場で直したもの：`structure.md` と `README.md` の `kotomaki-core` の役割に、本文のリンターを足した。`tech.md` の未決定の項目に、Markdown のパーサーは決定済みと書いた。上の「使う技術の候補」も同じように直した。
- 分割・まとめ・新しい起票はなし。

## Specs (dependency order)

- [x] document-model -- 共通モデル、論理テキスト、元のソースの位置への対応、Markdown の読み込み、本文のリンター。Dependencies: none
- [x] project-layout -- `kotomaki.toml`、本文のファイルの並べ方、フォルダの継承、CLI の土台、報告の形式。Dependencies: none
- [x] rule-language -- 注釈ファイルの文法、定義し直し、include、重ね方、正規化した書き出し。Dependencies: document-model, project-layout
- [ ] rule-matching -- 段落内の照合、正規化、領域、組み込みの定義、情報と指示、衝突の報告。Dependencies: rule-language
- [ ] aozora-import -- 青空文庫形式を本文と注釈に分ける取り込みと、検証用のコーパス。Dependencies: rule-language
- [ ] rule-context -- 段落をまたぐ条件、会話文、文節の境界、引用＋文脈による個別の上書き。Dependencies: rule-matching
- [ ] html-output -- 本文＋注釈＋CSS から HTML＋CSS を出力する CLI、CSS の継承、スタイルのリンター。Dependencies: rule-matching
- [ ] match-snapshot -- 一致結果のスナップショット、出どころの追跡、ルールの検証報告、コーパスでのゴールデンテスト。Dependencies: rule-context, aozora-import
- [ ] incremental-engine -- 編集した段落と、影響を受けた段落だけの再評価。Dependencies: rule-context
- [ ] lsp-server -- `kotomaki-lsp` と VS Code の拡張機能（エディタの段階0）。Dependencies: match-snapshot, incremental-engine

## 後の段階

brief は作らない。前の段階の結果を見て、`/kiro-discovery` で spec に分ける。

- **段階1の残り**：スタイルを適用した画面のまま本文を編集するエディタ。初期はブラウザアプリか Tauri、最終は WinUI 3 と WebView2。`html-output` と `lsp-server` ができてから分ける
- **段階2 ページ組版**：枠のモデル、構成（map）、PDF、目次・索引・用語集の生成、泣き別れと孤立行の報告
- **段階3 技術文書**：include、条件付き出力と注釈の `when`、数式、定義リスト、表のセルの結合、自動採番、チェンジバーと改訂履歴
- **段階4 小説**：小説家になろう形式の取り込みと書き出し、青空文庫形式の書き出し、縦組みの仕上げ、改丁
- **段階5 台本**：pasta DSL の読み込み、話者の条件、台本の組み方
- **段階6 新聞**：割付、あふれと不足の報告、回り込みと段抜き
