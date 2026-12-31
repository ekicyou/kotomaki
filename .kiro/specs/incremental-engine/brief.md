# Brief: incremental-engine

## Problem
1文字を打つたびに文書全体を評価し直すと、長い原稿では編集についていけない。

## Current State
範囲は `doc/言巻_注釈ルール要件.md` の「エディタとの連携」で定めている。データ構造の案は `doc/言巻_設計メモ.md` にある。

## Desired Outcome
- 段落を編集すると、その段落と、初出などの判定が移った段落だけが評価し直され、変わった段落の一覧が得られる。
- 差分で評価した結果は、全体を評価し直した結果と常に一致する。
- 最大の規模（文庫 500 ページ、技術文書 1000 ページ）でも、表示まで 50ms の目標に収まる時間で評価が終わる。

## Approach
段落の中の照合は段落の中身のハッシュを鍵に記憶し、段落をまたぐ条件は出現の列を抜き差しして更新する案を検証する。Salsa などの既存の仕組みと自作を設計で比べる。

## Scope
- **In**: 編集を受け取る本文のバッファ、変わった範囲だけの読み直し、段落の同一性の推定、差分の評価、注釈ファイルが変わったときの再評価、性能の測定
- **Out**: LSP の通信、画面の更新、IME の扱い

## Boundary Candidates
- バッファと位置の変換
- 段落の同一性
- 出現の列の更新と、影響を受けた段落の判定

## Out of Boundary
- 注釈の意味は変えない。結果が全体の評価と違えば、この spec の不具合とする

## Upstream / Downstream
- **Upstream**: `rule-context`、`rule-effects`
- **Downstream**: `lsp-server`、スタイルを適用した画面での編集

## Existing Spec Touchpoints
- **Extends**: なし
- **Adjacent**: `rule-matching`（段落の頭からの相対位置）

## Constraints
- 同じ中身の段落が複数あっても、何番目かを正しく区別すること
- 本文で語の属性の宣言を編集すると、その語を含むほかの段落も変わる。影響の範囲に含めること（本文の属性を許すと決まった場合）
- 無作為な編集を繰り返し、全体の評価と比べるテストを持つこと

## 2026-12-25 棚卸1の再測定（main `c06c5d7`）

- 触るファイル: `crates/kotomaki-core/`、`crates/kotomaki-rules/`
- 規模: M（18〜22）タスク（見込み）
- 先に要るもの: `rule-context`・`rule-effects`
- 優先度の区分: A（開発者が要件文書で求めた）
- 要件定義のモデル: Opus
- クラウド: 可

## 申し送り（`document-model` より、2026-12-26）

- ファイルを1つずつ読み直す入口は `read_file`、組み立て直す入口は `Document::assemble`、段落の同一性の手がかりは `Document::identity_hints` にある。型と関数は`.kiro/specs/completed/document-model/design.md` の「Service Interface」に書いた。
- 段落を単位に読み直す仕組みはない。約 2MB（1000 ページ相当）の原稿全体を読んで検査する時間は、クラウドの環境で約 0.1 秒だった。50ms の目標に対する出発点として使える。測った条件は `.kiro/specs/completed/document-model/research.md` に書いた。

## 申し送り（`rule-language` より、2026-12-31）

- `RuleSet` は、継承の列ごとに `DefinitionList` を持ち、同じ列には同じ `Arc` を返す。読み込んだ後にファイルを読み直さないので、注釈ファイルが変わったときに何を作り直すかを決める。

## 申し送り（棚卸3より、2026-12-31）

- 属性をまとめる処理は `rule-effects` が持つ。差分の評価は、この処理の結果も全体の評価と一致させる。
