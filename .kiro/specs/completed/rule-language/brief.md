# Brief: rule-language

## Problem
注釈は道具が書き出し、人が diff で確かめる。書式と、定義し直し・重ね方の意味が決まらないと、取り込みも評価も作れない。

## Current State
書けることは `doc/言巻_注釈ルール要件.md` で定めている。1行の書式（独自の記法か JSON Lines か）、欄の区切り、エスケープ、継承を止める指定の書き方は決まっていない。要件文書の例は書式の決定ではない。

## Desired Outcome
- 注釈ファイルの文法と意味の仕様書がある。
- 注釈ファイルを読み、重ねた結果の定義の一覧が得られる。どの定義も、フォルダ・ファイル・行までたどれる。
- 同じ内容の定義は、いつも同じ行として書き出される。既存の行は並べ替えられない。

## Approach
GATE の JAPE、UIMA Ruta、spaCy、Semgrep、Vale、textlint と prh、Sudachi の規則の種類を先に比べ、仕様に反映する。文法は `rule-context` で評価する条件も含めて一度に決める。後から記法を足して、書いた注釈を直す事態を避けるため。

## Scope
- **In**:
  - 定義名・マッチ・注釈内容の3つの欄の文法、エスケープ、エラーの報告
  - 同じ定義名での定義し直しと、自分の名前の参照。空の定義による無効化
  - 名前の解決と、依存の循環の検出
  - include の解決（相対パス、循環と見つからない取り込み先の報告）、継承を止める指定、層の重ね方、優先度の明示
  - 正規化した書き出し。1行だけを足す・差し替える処理
  - 用語辞書（用語、表記ゆれ、読みなど）の書き方
  - 本文の属性とその宣言を、マッチの条件として参照する書き方（本文の属性を許すと決まった場合）
- **Out**: 照合と評価、組み込みの定義の中身、`when`（段階3）と話者（段階5）の条件の評価

## Boundary Candidates
- 文法と構文木
- 層の重ね方と名前の解決
- 正規化した書き出し

## Out of Boundary
- 値がぶつかったときの判定は `rule-matching` が受け持つ。ここでは層と優先度の情報を渡す

## Upstream / Downstream
- **Upstream**: `document-model`（ブロックの種類、アンカー、本文の属性）、`project-layout`（継承の列）
- **Downstream**: `rule-matching`、`aozora-import`、`rule-context`、`lsp-server`（注釈の追加）

## Existing Spec Touchpoints
- **Extends**: なし
- **Adjacent**: `rule-matching`

## Constraints
- 定義の再帰を許さず、評価が必ず止まる文法にする
- テキスト形式とし、手で直しても壊れないこと。1行に1つの定義とする
- `when` と話者の条件は、後の段階で文法を壊さずに足せること
- 要件の参照元：`doc/言巻_注釈ルール要件.md` の「ルールファイルの書式」「定義の要素」「注釈ファイルの構成と重ね方」「参考にする既存のルール言語」

## 申し送り（`project-layout` より、2026-12-25）

- 継承の列は `Project::inheritance` で得る。継承しない指定は、それが書かれた `_kotomaki.rules` のパスの集合（引数 `stops`）で渡す。型は`.kiro/specs/completed/project-layout/design.md` の「ほかの spec に渡す契約」に書いた。
- `stops` は、フォルダの継承で加わった注釈の中だけで探す。出力の設定（`[[edition]]`）のファイルに継承しない指定があっても、列は切れない。それでよいかを、指定の文法を決めるときに確かめる。
- 同じファイルが、フォルダの継承と出力の設定の両方で列に入ることがある。同じパスが2回あるときの、定義の重ね方を決める必要がある。
- 今の `kotomaki list` は、空の `stops` を渡している。継承しない指定と、include で取り込んだファイルを一覧に反映する処理は、`crates/kotomaki/src/list.rs` に足す。
- 注釈の検査は `check/mod.rs` の `CHECKS` に1つ足す。種別の区分は `rules` とする。
- `doc/プロジェクトの構成とCLI.md` は、継承を打ち切る指定と取り込みを「まだ読み取らない」と書いている。作ったら直す。

## 申し送り（`document-model` より、2026-12-26）

- ブロックの種類は `BlockKind`、固定ID とアンカーは `Document::ids`、本文の属性は `InlineKind::Attributes`、語の宣言は `Document::word_declarations` で得る。型と関数は`.kiro/specs/completed/document-model/design.md` の「Service Interface」に書いた。
- 本文に書くと警告する「指示」の名前は、`crates/kotomaki-core/src/markdown/extensions.rs` の `INSTRUCTIONS` にある英語の7つ（`class`・`ruby`・`kenten`・`tcy`・`nobreak`・`index`・`abbr`）だけである。`縦中横` や `ルビ` のような日本語の名前は、情報として共通モデルに載る。指示の名前を決めるときに、この表をどうそろえるかを論点にする。
- `kotomaki` の `check/body` は、本文のファイルをすべて読んで検査した後に `Document` を捨てる。注釈の検査も本文を読むなら、2回読むか、読んだ結果を共有するかを決める。

## 2026-12-30 棚卸2の再測定（main `d094623`）

- 前提の変化: 先に要る `project-layout` と `document-model` が `main` に入った。申し送りに書かれた型・関数・ファイルは、今の `main` にある
- 触るファイル: `crates/kotomaki-rules/`（中身はまだ見出しの説明だけ）、`crates/kotomaki/src/` の `check/rules/`（新規）・`check/mod.rs`（登録の1行）・`list.rs`・`output.rs`、`crates/kotomaki-core/src/markdown/extensions.rs`（指示の名前の表をそろえる場合）、`doc/` の仕様書（新規）と `doc/プロジェクトの構成とCLI.md`、`Cargo.toml` と `Cargo.lock`
- 規模: L（26〜30）タスク。完了した2本の実績は 21 と 30
- 先に要るもの: なし。今すぐ始められる
- 優先度の区分: A（開発者が要件文書で求めた）
- 要件定義のモデル: Fable。先例のない注釈ファイルの文法で、後の全 spec と利用者のファイルが従う
- クラウド: 可
- 分割の案: タスクが 30 を超えたら、正規化した書き出しと1行の追加・差し替えを別の spec に分ける。これを使うのは `aozora-import` と `lsp-server` だけである
- 見つけた穴: 検査の関数は `Check = fn(&Project) -> Vec<Report>` で、読んだ本文を受け取れない。本文を共有するなら、この型を変える
- 見つけた穴: 指示の名前の表 `INSTRUCTIONS` は非公開の定数である。注釈の側と1つの表を使うなら、置く場所を決めて公開する
