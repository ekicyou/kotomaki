---
inclusion: manual
updated_at: 2026-12-25
---

# Roadmap

## Overview

git で管理できるテキストに、注釈とスタイル（CSS）を合成して組む日本語組版システムを作る。要件は `doc/言巻_*.md` で定める。この文書は、要件を spec に分ける方法と作る順番を決める。

いま spec に分けるのは、要件定義の「段階」の1（本文＋注釈＋CSS とエディタ）のうち、VS Code の拡張機能（エディタの段階0）までとする。スタイルを適用した画面のまま編集するエディタと段階2以降は、「後の段階」に見出しだけを置く。

## Approach Decision

- **Chosen**: 要件定義の段階の順に作り、HTML 出力だけを早める。段落内の照合（`rule-matching`）ができた時点で `html-output` を始め、章をまたぐ条件（`rule-context`）と並行して進める。
- **Why**: 注釈の仕様の誤りを、組んだ結果で早く見つけられる。定義し直しとファイルの重ね方は `rule-language` で先に決めるので、後から中心部分を作り直さずに済む。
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
- `pulldown-cmark`（MIT）と `comrak`（BSD-2-Clause）は 2026 年に更新がある。

## Boundary Strategy

- **Why this split**: 本文を読む処理、ルールの書式、ルールの評価、出力を分ける。書式と評価を分けると、青空文庫形式の取り込みは評価エンジンを待たずに作れる。
- **Shared seams to watch**:
  - **本文の属性**：下の「相談事項（未決）」。`document-model`、`rule-language`、`rule-matching` にまたがる。
  - **領域の位置**：段落の頭からの相対位置で持つ案（設計メモ）を `rule-matching` の設計で確かめる。`incremental-engine` で作り直さないため。
  - **評価の結果の型**：`html-output`、`match-snapshot`、`lsp-server` が同じ型を読む。出どころ（フォルダ、ファイル、定義名）を最初から持たせる。
  - **報告の形式**：各 spec のリンターの報告を、機械で読める1つの形式にそろえる。形式は `project-layout` が決める。`document-model` の実装は、この形式が `main` に入ってから始める。
  - **フォルダの継承**：`_kotomaki.rules` と `_kotomaki.css` は、`project-layout` が作る同じ一覧を使う。

## 相談事項（未決）：本文の属性

要件文書は、属性をすべて注釈で付けると定めている。2026-12-25 に、開発者から次の相談があった。結論はまだ出していない。`document-model` の要件ディスカッションで議題にする。それまでは要件文書の定めを変えない。

> 本文ですが、これまで属性はすべて注釈で設定するとしましたが、本文の要素が属性を持つことを許容したいと思います。というのも、本文とはアイデアそのもので、小説のように長文テキストであるかもしれないし、散文的に「あ、この単語にはこんな属性があるよ」を宣言する場所でもあると思うからです。ワードに強く結びつく属性について、わざわざ注釈として分けて記載するのは違うんじゃないかと思いました。勿論、もともとの論点にある、注釈がマッチした本文範囲に属性を設定する、挙動はそのままとします。

話し合うときの材料として、論点と案を挙げる。案は Claude が出したもので、開発者の確認を受けていない。

| 論点 | 案 |
|---|---|
| 本文に書ける属性の種類 | 「情報」（読み、正式名称、分類、説明など）だけを許す。「指示」（ルビを出す、クラス、縦中横、分割禁止など）は注釈に残す。「本文には見た目もクラスも書かない」を保てる |
| 効く範囲 | 語の宣言（文書の中の同じ語すべてに効く）と、その箇所だけの属性の2つを区別して書けるようにする |
| 語の宣言が効く仕組み | 宣言を用語辞書の項目として共通モデルに載せ、組み込みの定義がその語に一致して情報を付ける。注釈のルールは、ほかの領域と同じように参照する |
| 注釈の値とぶつかったとき | 同じ属性に違う値があれば注釈を優先する。本文の中では、その箇所だけの属性を語の宣言より優先する。同じ語の宣言どうしが食い違えば報告する |
| 印刷 | 属性は既定では出力しない。本文だけを取り出しても原稿として読める書き方にする |
| 書き方 | 設計で決める。見出しの `{#id}` とそろえることと、IME で変換せずに打てることを条件にする |

属性を許すと決まったら、次の文書を直す：要件定義（中心となる考え方、4層の表）、本文要件（位置付け、要件7、本文の要素）、注釈ルール要件（入力、情報、重ね方）、steering の `product.md` と `structure.md`。直す作業は `document-model` に含める。ほかの brief で「本文の属性」に触れている項目も、許すと決まった場合だけ有効とする。

## 版の段

若い版から取る。公開済みの版の行は消す。

| 版 | 目標 | spec（並びは依存の順） |
|---|---|---|
| **v0.1.0** | 本文＋注釈＋CSS から HTML を出力する CLI（要件定義の段階1の 1 と 2） | `project-layout`・`document-model` → `rule-language` → `rule-matching`・`aozora-import` → `rule-context`・`html-output` → `match-snapshot`＝**8 本** |
| **v0.2.0** | VS Code で注釈を確かめながら書ける（エディタの段階0） | `incremental-engine` → `lsp-server`＝**2 本** |

- **数**: 8＋2 ＝ **10**。

## 完了サマリ

| Wave | 完了日 | ユニット（PR） | 一行要約 |
|---|---|---|---|

## ウェーブ編成（着手順の基準・2026-12-25 棚卸1）

- 1ウェーブは最大6本。同じソースのファイルを触る spec は、同じウェーブに入れない。
- `Cargo.lock` を触れるのは、同時に1本だけとする。2本目は、1本目が `main` に入ってから実装を始める。要件・設計・タスクは待たずに進めてよい。
- spec の間の分担は、crate ではなくサブフォルダの単位で決める（2026-12-25 開発者の承認。`project-layout` の要件ディスカッション）。
  - ほかの spec が受け持つフォルダは使うだけにする。変えたいときは、受け持つ spec に頼む。
  - `lib.rs`・`Cargo.toml`・検査の登録は、どの spec も行を足すだけにする。
  - `Cargo.lock` は、後から `main` に入る側が作り直す。

| Wave | ユニット（並べた順） | 開始コマンド | 編成根拠 |
|---|---|---|---|
| **C1**（2 本並走・**Fable** 1・**Opus** 1） | ① `document-model`（v0.1.0） ② `project-layout`（v0.1.0） | `/kiro-start <名>` | ① `crates/kotomaki-core/src/` の `model/`・`markdown/`・`lint/`、`crates/kotomaki/src/` の `check/body`（本文の検査をつなぐ部分）、`doc/`。実装は ② が `main` に入ってから始める ② `crates/kotomaki-core/src/` の `report/`（報告の型、位置と範囲の型）と `project/`（ファイルの並べ方、フォルダの継承、`kotomaki.toml` の読み込み）、`crates/kotomaki/src/` の入口・出力・一覧・検査の土台。`doc/` は触らない。フォルダの名前は仮で、設計で決める |
| **次のウェーブの候補** | `rule-language` | — | C1 の2本がどちらも `main` に入った後 |

**C1 の開始コマンド**（`document-model` は Fable のセッションで開発者が始める）:

```
Wave C1 2本（v0.1.0 2本＋割り込み 0本）
【本来の次の版 v0.1.0】
Fable
/kiro-start document-model
Opus
/kiro-start project-layout
```

### その先のウェーブ（2026-12-25 の見込み）

見込みなので、次の棚卸で確かめ直す。C4 の後は、`match-snapshot` のウェーブと v0.1.0 のリリースが残る。

| ウェーブ | spec | 入る条件 | 要件定義 |
|---|---|---|---|
| C2 | `rule-language` | `document-model` と `project-layout` が `main` に入った後 | Fable |
| C3 | `rule-matching`・`aozora-import` | `rule-language` が `main` に入った後 | Opus |
| C4 | `rule-context`・`html-output` | `rule-matching` が `main` に入った後 | Opus |

```
Wave C2（見込み）1本（v0.1.0 1本）
【本来の次の版 v0.1.0】
Fable
/kiro-start rule-language
```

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

### クラウドでは進めない spec

なし。10本とも、文書づくりも実装も Linux で進められる。

### 直列の列

- `crates/kotomaki-rules/`: `rule-language` → `rule-matching` → `rule-context` → `match-snapshot` → `incremental-engine`
- `crates/kotomaki-core/`: `project-layout`（`report/`・`project/`） → `document-model`（`model/`・`markdown/`・`lint/`） → `incremental-engine`
- `crates/kotomaki/`（CLI）: `project-layout` が土台を作る。その後の spec は、受け持つフォルダに検査やコマンドを足し、登録の行だけが重なる（`document-model` は `check/body`、`rule-language` は注釈の検査）。C3 と C4 では、後から実装する側が `main` を取り込んで登録を足す

## spec 台帳（brief を持つ 10 本）

| spec | 段 | 何をするか | 規模 | 並び | 前提（先に着地） | Fable |
|---|---|---|---|---|---|---|
| `document-model` | 優先・区分 A | 本文を共通モデルと論理テキストにし、元の位置に戻せるようにする | L（25〜30） | 先頭（文書づくりは `project-layout` と並行、実装はその後） | なし | ○（本文の属性の結論と、全 crate が読む共通モデル） |
| `project-layout` | 優先・区分 A | 原稿のファイルの並べ方とフォルダの継承を決め、CLI の土台を作る | M（10〜14） | 先頭（`document-model` より先に実装を終える） | なし | − |
| `rule-language` | 優先・区分 A | 注釈ファイルの文法、定義し直し、重ね方、正規化した書き出しを決める | L（24〜28） | `document-model` と `project-layout` の後 | `document-model`・`project-layout` | ○（先例のない注釈ファイルの文法。後の全 spec と利用者のファイルが従う） |
| `rule-matching` | 優先・区分 A | 段落の中で注釈ルールを照合し、情報と指示の付いた領域を作る | L（28〜34） | `rule-language` の後 | `rule-language` | − |
| `aozora-import` | 優先・区分 A | 青空文庫形式を本文と注釈に分けて取り込み、検証用のコーパスを作る | M（15〜20） | `rule-language` の後（`rule-matching` と並行） | `rule-language` | − |
| `rule-context` | 優先・区分 A | 何回目の出現か、会話文、文節の境界、個別の上書きを条件にする | M（20〜24） | `rule-matching` の後 | `rule-matching` | − |
| `html-output` | 優先・区分 A | 本文と注釈と CSS から HTML を出力し、スタイルを検査する | L（22〜26） | `rule-matching` の後（`rule-context` と並行） | `rule-matching` | − |
| `match-snapshot` | 優先・区分 A | 一致結果をスナップショットにし、変化を PR の diff で見せる | M（12〜16） | `rule-context` と `aozora-import` の後 | `rule-context`・`aozora-import` | − |
| `incremental-engine` | 優先・区分 A | 編集した段落と、影響を受けた段落だけを評価し直す | M（18〜22） | `rule-context` の後 | `rule-context` | − |
| `lsp-server` | 優先・区分 A | VS Code で、注釈の色分け・ルビの読み・警告を見られるようにする | M（18〜22） | `match-snapshot` と `incremental-engine` の後 | `match-snapshot`・`incremental-engine` | − |

## テーマ別の決めごと

### 段階1（2026-12-25 `/kiro-discovery` で起票）

- **決めたこと**: 「Approach Decision」「Boundary Strategy」のとおり。本文の属性は未決で、「相談事項（未決）」に置く。

## 覚え書き

- `focus.md` と `roadmap-history.md` はまだない。棚卸で退避する記録が出たときに作る。

## 棚卸1の裁定（2026-12-25・main `c06c5d7`）

- 初回の棚卸。10本の brief は同じ日に、ソースのない同じ `main` をもとに書いたので、brief の中身と crate のひな形を見比べて、規模・触るファイル・モデルを見積もった。規模は、実績のない見込みである。
- 分割・まとめ・新しい起票はなし。`rule-matching` は30タスクを超えるおそれがあるので、`rule-language` の後に測り直す。
- `document-model` のリンターが `project-layout` の報告の形式を使うことが分かり、C1 に実装の順番の約束を置いた。
- 棚卸の後、`project-layout` の要件ディスカッションで分担をサブフォルダの単位に変えた。C1 の「相手の crate は触らない」という約束は取り消し、上の表を直した。
- 版の区切りは、要件定義の段階1の 1 と 2 を v0.1.0、エディタの段階0を v0.2.0 とした。
- v0.2.0 の2本は `rule-context` を待つので、C1 の空いた席には入れられない。

## Specs (dependency order)

- [ ] document-model -- 共通モデル、論理テキスト、元のソースの位置への対応、Markdown の読み込み、本文のリンター。Dependencies: none
- [ ] project-layout -- `kotomaki.toml`、本文のファイルの並べ方、フォルダの継承、CLI の土台、報告の形式。Dependencies: none
- [ ] rule-language -- 注釈ファイルの文法、定義し直し、include、重ね方、正規化した書き出し。Dependencies: document-model, project-layout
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
