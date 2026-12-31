# Brief: rule-context

## Problem
「章の初出の人物にだけルビを振る」「会話文の中だけ」「この箇所だけは付けない」のような指定は、1つの段落を見るだけでは判定できない。

## Current State
条件の種類は `doc/言巻_注釈ルール要件.md` の分類2と3、引用＋文脈のセレクタで定めている。文法は `rule-language`、段落内の照合は `rule-matching` で作る。

## Desired Outcome
- 文書・章・節・場面の範囲で、何回目の出現かを条件にできる。
- 会話文の内外と、文節の境界を条件にできる。
- 1か所だけ強制・抑止でき、照合できなくなった指定は孤立として報告される。

## Approach
定義ごとの出現の列を文書の順に持ち、ほかの条件で絞り込んだ後に数える。文節の境界は、バージョンを固定した BudouX のモデルで求める。

## Scope
- **In**:
  - 範囲の中で何回目か、再出の間隔、出現数、ブロックの何番目か、用語グループ、未一致の検出（`expect`）
  - 段落をまたいで続く会話文の判定と、閉じていない括弧の報告
  - BudouX による `@start` の条件。モデルの JSON の固定とハッシュ
  - 引用＋文脈のセレクタによる強制と抑止、曖昧な一致と孤立の報告
- **Out**: 話者の条件（段階5）、`when`（段階3）、ページの初出（段階2）

## Boundary Candidates
- 出現の集計
- 文脈の分解（会話文、文節）
- 個別の上書き

## Out of Boundary
- 編集したときに影響を受けた段落を求める処理は `incremental-engine` が受け持つ

## Upstream / Downstream
- **Upstream**: `rule-matching`
- **Downstream**: `match-snapshot`、`incremental-engine`

## Existing Spec Touchpoints
- **Extends**: なし
- **Adjacent**: `aozora-import`（引用＋文脈の指定を大量に書き出す）、`rule-effects`（並行して作る）

## Constraints
- 評価の順は要件の「評価の意味論」に従う
- 本文を編集して照合できなくなった指定を、別の箇所に付け直さない
- 出現の列は、後で差分の更新に使える形にする
- BudouX の Rust 版は更新が止まったものがある。設計で比べて選ぶ（`roadmap.md`）

## 2026-12-25 棚卸1の再測定（main `c06c5d7`）

- 触るファイル: `crates/kotomaki-rules/`、BudouX のモデル（新規）、`Cargo.lock`
- 規模: M（20〜24）タスク（見込み）
- 先に要るもの: `rule-matching`
- 優先度の区分: A（開発者が要件文書で求めた）
- 要件定義のモデル: Opus
- クラウド: 可

## 申し送り（`rule-language` より、2026-12-31）

- 条件の書き方は `doc/言巻_注釈ルール文法.md` の「条件」で決まった。文節の境界は、`@start` でなく `start=bunsetsu` と書く。
- `scope`・`nth`・`count`・`interval`・`block-nth`・`group`・`expect`・`force`・`suppress` は、構文木（`Condition`）として読めるだけで、評価はない。`nth` と `block-nth` は 1 から数え、0 は読み取りでエラーになる。
- 引用＋文脈は `Atom::Quote` で、マッチのただ1つの部品としてだけ書ける。`force` と `suppress` は、評価できない定義の印を伝えない。

## 申し送り（棚卸3より、2026-12-31）

- `rule-effects` と並行して作る。`rule-matching` の設計が決めた専用のフォルダと、組み込みの定義のファイルだけを触る。
- 引用の前後の文字列が段落をまたげるかは、文法で決めていない。同じ文だけの段落が2つあると、段落の中の文字列では1か所に決まらない。先に作る `aozora-import` の要件で決めるので、その結果に合わせる。

## 申し送り（`aozora-import` の要件より、2026-12-31）

- 引用の前後の文字列は、段落をまたげることに決めた。段落・見出しの境は改行1つで表し、あいだの空行は表さない。`aozora-import` はこの形で個別の指定を書き出すので、評価もこれに合わせる。
- 論理テキストの中の改行は、強制改行でも現れる。段落の境の改行と、強制改行を区別するかを決める。`aozora-import` は強制改行を書き出さない。

## 申し送り（`rule-matching` より、2026-12-31）

- 段落の中の照合は `kotomaki_rules::matching` にある。まだ評価できない条件と引用＋文脈は、`Matcher::unevaluated` が原因（`Cause`）を付けて返す。評価できるようにした条件は、`matching/plan.rs` の `can_evaluate` で外す。
- 触ってよいファイルは `.kiro/specs/completed/rule-matching/design.md` の「次のウェーブの2つの spec が触るファイル」にある。`dialogue` は `src/builtin/context.rules`・`context.rs` に書く。変わるテストは `tests/matching/golden/*.snap` だけになる。
- 段落をまたぐ条件は、`evaluate.rs` の `begin`・`run`・`finish` を区切って足す。`run` の後で領域を外す処理は、まだない。
- `matching` の単体テストの `testing::load` は、架空の組み込みの定義を使う。本物の `dialogue` を使うテストは、`load_with_reports(Some(rule_file()), …)` で書く。
