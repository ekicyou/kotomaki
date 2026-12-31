# Brief: lsp-server

## Problem
書き手は、原稿を編集しながら、どの語に注釈が付いたか、どこに誤りがあるかを確かめたい。CLI を実行し直すのでは手間がかかる。

## Current State
`kotomaki-lsp` は空のひな形。LSP との対応は `doc/言巻_要件定義.md`、エディタの段階0は `doc/言巻_エディタ要件.md` で定めている。

## Desired Outcome
VS Code で本文のソースを編集しながら、次のことができる。
- 注釈のクラスの色分け、ルビの読み、注釈の情報、警告を見る。
- カーソル位置に効いている注釈の定義と、その出どころを見る。
- 選んだ語に、「この箇所だけ」か「この語すべて」かを選んで注釈を1行足す。

## Approach
LSP の標準の機能に対応づける。クラスはセマンティックトークン、生成する文字はインレイヒント、情報はホバー、リンターの結果は診断、注釈の追加はコードアクションとする。

## Scope
- **In**: LSP サーバー、上の5つの機能、注釈ファイルの変更の反映、VS Code の拡張機能（クライアント）
- **Out**: 組んだ結果のプレビュー、スタイルを適用した画面での編集、LSP の独自の拡張、VS Code のマーケットプレイスへの公開

## Boundary Candidates
- LSP の通信と、文書の状態の管理
- 評価の結果から LSP の型への変換
- 注釈を足すコードアクション
- VS Code の拡張機能

## Out of Boundary
- 評価と差分の計算は `incremental-engine`、注釈の行の書き出しは `rule-language` を使う

## Upstream / Downstream
- **Upstream**: `match-snapshot`、`incremental-engine`
- **Downstream**: スタイルを適用した画面での編集

## Existing Spec Touchpoints
- **Extends**: なし
- **Adjacent**: `html-output`（CSS 規則の出どころを表示するときに使う）

## Constraints
- LSP の位置は既定で UTF-16 で数えるので、元のソースの位置と正しく変換すること
- Linux でサーバーのテストが動くこと
- `tower-lsp` は 2023 年から更新がない。更新の続いている crate から選ぶ（`roadmap.md`）
- 本文で宣言した語の属性も、注釈の情報と同じようにホバーに出すこと（本文の属性を許すと決まった場合）

## 2026-12-25 棚卸1の再測定（main `c06c5d7`）

- 触るファイル: `crates/kotomaki-lsp/`、VS Code の拡張機能（新規）、`Cargo.lock`
- 規模: M（18〜22）タスク（見込み）
- 先に要るもの: `match-snapshot`・`incremental-engine`
- 優先度の区分: A（開発者が要件文書で求めた）
- 要件定義のモデル: Opus
- クラウド: 可

## 申し送り（`project-layout` より、2026-12-25）

- 報告の位置は、バイト数（`offset`）と、Unicode スカラー値で数えた行と列を持つ。LSP の UTF-16 の位置は `offset` から求める。型は`.kiro/specs/completed/project-layout/design.md` の「ほかの spec に渡す契約」に書いた。
- 検査の登録（`CHECKS`）は CLI の `kotomaki` crate の中にあり、`kotomaki-lsp` からは使えない。LSP サーバーは、`kotomaki-core` などの検査を直接呼ぶか、登録の場所を移すかを設計で決める。

## 申し送り（`document-model` より、2026-12-26）

- 本文の検査は `kotomaki_core::lint` の `lint_file` と `lint_document` を直接呼べる。前者はファイルの中だけで判定できる項目、後者は文書の全体の項目を返す。型と関数は`.kiro/specs/completed/document-model/design.md` の「Service Interface」に書いた。
- カーソルの位置から論理テキストの位置は `Document::locate_source` で得る。
- `FsAssetLookup` は読んだフォルダの一覧を覚える。画像の追加や削除を反映するには、検査のたびに作り直す。

## 申し送り（`rule-language` より、2026-12-31）

- 1行の読み取りは `syntax::parse_line`、ファイル全体は `parse_file` でできる。欄と定義名の範囲は `DefinitionLine` にある。型と関数は `.kiro/specs/completed/rule-language/design.md` に書いた。
- 編集中の内容を読ませるには、`RuleSource` を実装して `RuleSet::load` に渡す。`RuleSet` は読み込んだ後にファイルを読み直さないので、注釈ファイルが変わったら作り直す。
- 注釈を1行足すときは `format_definition` と `append_line`、差し替えるときは `replace_line` を使う。
