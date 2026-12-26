# Brief: document-model

## Problem
原稿の書き手は、見た目を書かずに本文を管理したい。注釈・出力・エディタを作るには、本文の形式の違いを吸収した共通の形が要るが、まだない。

## Current State
`kotomaki-core` は空のひな形。本文の要素と共通モデルは `doc/言巻_本文要件.md` で定めている。本文の属性は、要件文書では注釈だけで付けると定めている。本文でも許したいという相談が開発者からあり、結論は出ていない（`roadmap.md` の「相談事項（未決）：本文の属性」）。

## Desired Outcome
- Markdown の本文から、ブロックの列と、段落ごとの論理テキストが得られる。
- 論理テキストのどの範囲からも、元のソースの位置に戻せる。
- 本文の属性を許すと決まった場合は、本文に書いた属性を共通モデルから読める。
- 本文に書かれた書式の指定、ID の重複、参照切れ、見つからない画像が報告される。

## Approach
既存の Markdown パーサー（`pulldown-cmark`、`comrak` など）で構文を読み、言巻の共通モデルに変換する案を第一候補とする。位置の対応と拡張の記法を満たせるかを設計で確かめ、自作と比べる。

## Scope
- **In**:
  - 共通モデルと論理テキスト（日本語の行をつなぐときに空白を入れない、インラインコードを記号で置き換える、など）
  - Markdown の技術文書の設定と、小説の設定（1行1段落、空行か区切り記号で場面転換）
  - 見出しの固定ID、アンカー、相互参照の記法、脚注、注記、図とキャプション、front matter
  - 本文の属性を許すかどうかの結論。許す場合は、記法とモデル
  - 本文のリンターのうち、1つのファイルか1つの文書で判定できるもの
  - 許す場合に、要件文書と steering を直すこと
- **Out**: include、条件付き出力、数式、定義リスト、表のセルの結合、自動採番、pasta DSL

## Boundary Candidates
- 構文の読み込み（形式ごと）
- 共通モデルと論理テキスト（形式によらない）
- 位置の対応
- 本文のリンター

## Out of Boundary
- 本文の属性を許す場合も、文書の中の同じ語に属性を付ける照合は `rule-matching` が受け持つ。ここでは宣言をモデルに載せるところまでとする
- 本文のファイルを探して並べる処理は `project-layout` が受け持つ

## Upstream / Downstream
- **Upstream**: `project-layout`（リンターの報告の形式。実装の段だけで、文書づくりは待たない）
- **Downstream**: ほかのすべての spec。特に `rule-language` と `rule-matching` は共通モデルを照合の対象にする

## Existing Spec Touchpoints
- **Extends**: なし
- **Adjacent**: `project-layout`（ファイルの列を受け取る）

## 要件ディスカッションの議題
- **開発者からの相談**：本文の要素が属性を持つことを許すか。発言の原文と6つの論点は `roadmap.md` の「相談事項（未決）：本文の属性」にある。必ず取り上げる
- 脚注を本文と注釈のどちらに置くか
- コピーで ID が重複したときの採番の規則

## Constraints
- 後の段階の形式（pasta DSL）と要素（include など）を、共通モデルを作り直さずに足せること
- 段落の同一性を推定できる情報を持てること。推定の処理は `incremental-engine` が受け持つ
- 要件の参照元：`doc/言巻_本文要件.md`

## 2026-12-25 棚卸1の再測定（main `c06c5d7`）

- 触るファイル: `crates/kotomaki-core/`（新規のモジュールと `Cargo.toml`）、`Cargo.lock`、属性を許すと決まった場合は `doc/言巻_要件定義.md`・`doc/言巻_本文要件.md`・`doc/言巻_注釈ルール要件.md`・`.kiro/steering/product.md`・`.kiro/steering/structure.md`
- 規模: L（25〜30）タスク（見込み）
- 先に要るもの: なし
- 優先度の区分: A（開発者が要件文書で求めた）
- 要件定義のモデル: Fable。理由: 本文の属性の結論と、全 crate が読む共通モデル
- クラウド: 可
- 見つけた穴: 本文のリンターは、`project-layout` が決める報告の形式を使う。文書づくりは並行できるが、実装は `project-layout` が `main` に入った後に始める
- 30 タスクに近い。超えるときは、本文のリンターを別の spec に分ける

## 2026-12-25 要件ディスカッションの後の変更

`project-layout` との分担を見直し、開発者が承認した。

- 分担は crate ではなくサブフォルダで決める（名前は設計で決める）。この spec が受け持つのは、`crates/kotomaki-core/src/` の `model/`・`markdown/`・`lint/` と、`crates/kotomaki/src/` の本文の検査をつなぐ部分（`check/body`）
- 報告の型、位置と範囲の型、`kotomaki.toml` の読み込み（読み方の設定を含む）、検査のコマンドは `project-layout` が作る。この spec は使うだけにする
- この spec の実装は、`project-layout` が `main` に入った後に始める。`Cargo.lock` は、後から `main` に入るこの spec が作り直す
- 文書の範囲は、`kotomaki.toml` のあるフォルダの全体
- 本文の属性は許すと決まった。結論は `requirements.md` の末尾にある。`roadmap.md` の「相談事項（未決）：本文の属性」は、実装で「本文の属性（2026-12-25 決定）」に書き直した。発言の原文と論点は git の履歴に残る
- `roadmap.md` のウェーブ C1 の「触らない」の書き方は、どちらのブランチでも直さず、次の棚卸で直す

## 申し送り（`project-layout` より、2026-12-25）

- 報告の形式が決まり、`kotomaki_core::report` にある。型と関数は`.kiro/specs/completed/project-layout/design.md` の「ほかの spec に渡す契約」に書いた。本文の種別の区分は `body` とし、`Code::new` で定数を作る。
- 本文の検査は `crates/kotomaki/src/check/body/` に作り、`check/mod.rs` に `mod body;` と `CHECKS` の `body::check` を足す。roadmap の古い名前 `check/text` は使わない。
- 検査は対象の指定を見ずに文書の全体を調べる。複数のファイルにまたがる問題（ID の重複など）は、ファイルごとに1件ずつ報告し、残りの場所を `related` に入れる。1件にまとめると、対象を絞ったときに報告が消える。
- 本文のファイルを読めないときと UTF-8 でないときの報告は、`document-model` が受け持つ。今の `check` は、読む権限のない `.md` があってもエラーにしない。
- 位置は、BOM と改行コードを含むバイト列で数える。BOM を除いてから読むときは、3 を足して `LineIndex` に渡す。
- 本文の読み方（技術文書か小説か）は、`Project::config().reading` で受け取れる。
- 種別を足したら、`doc/プロジェクトの構成とCLI.md` の種別の一覧に足すかを決める。今の一覧は `layout` だけである。
