# Brief: rule-effects

2026-12-31 の棚卸3で `rule-matching` から分けた。全体では 38〜45 タスクになり、1つの spec の上限の 30 を超えるためである。

## Problem
`rule-matching` が作る領域は、一致した定義が自分で書いた情報と指示しか持たない。同じ範囲に複数の定義が一致したとき、どの値を使うかが決まらないと、HTML にもスナップショットにも出せない。例：`"岡本" : reading="おかもと"` と `人物 : ruby` が同じ範囲に一致したら、ルビには `おかもと` を出す。

## Current State
- 注釈ファイルの文法、読み取り、重ね合わせは `rule-language` で作った。指示が使う情報の名前は `reading`（`ruby` と `index`）と `formal_name`（`abbr`）に決まっている（`doc/言巻_注釈ルール文法.md`）。
- 重ね合わせの一覧は、層の番号、層の種類、優先度を返す。値がぶつかったときの選び方は決めていない。
- `RuleSet::load` の `builtin` に渡す組み込みの定義は、`kotomaki` の CLI ではまだ `None` である（`crates/kotomaki/src/rules.rs`）。

## Desired Outcome
- 領域ごとに、最終的なクラス、指示、情報と、それぞれを決めた定義が得られる。
- 同じ層の中で値がぶつかったときは、どれかを黙って選ばずに報告する。
- 本文に書いた属性と語の宣言が、領域の情報として使える。
- 禁則の組み込みの定義が、分割禁止の範囲を作る。
- `kotomaki check` で、衝突と、重なって捨てた一致が報告される。

## Approach
`rule-matching` が返す領域の一覧を入力にし、属性をまとめる処理を後ろに足す。照合の結果は変えない。

## Scope
- **In**:
  - 指示が使う情報の参照（指示に値を書いていないとき、ラベルを付けた部品か、ぴったり重なる領域の情報を使う）
  - クラスを足し合わせる処理、値がぶつかったときの選び方と報告
  - 一部だけ重なった領域で、クラスは分割して付け、ルビは警告して捨てる処理
  - 組み込みの `body.attr` と `body.word`、本文の属性と注釈の情報の優先順位
  - 禁則の文字の集合（`line_start_prohibited`・`line_end_prohibited`・`inseparable`）と、`kinsoku.*` の定義
  - 組み込みの定義を CLI から読ませることと、`check` への登録
- **Out**: 照合、正規化、段落の中の条件（`rule-matching`）、範囲の中で何回目か・会話文が段落をまたぐ場合・個別の上書き（`rule-context`）

## Boundary Candidates
- 属性の合成と衝突の報告
- 本文の属性の取り込み
- 禁則の定義

## Out of Boundary
- HTML の要素への変換と、重なったときに外側にする要素の順は `html-output` が受け持つ
- 目次・索引・用語集は作らない。索引の指示は属性として持つだけにする

## Upstream / Downstream
- **Upstream**: `rule-matching`
- **Downstream**: `html-output`、`match-snapshot`、`incremental-engine`

## Existing Spec Touchpoints
- **Extends**: `rule-matching`
- **Adjacent**: `rule-context`（同じウェーブで並行して作る）

## 要件ディスカッションの議題
- 値がぶつかったとき、優先度、層、範囲の長さをどの順に比べるか
- 語の宣言のうち、空の語、コードを含む語（U+FFFC）、同じ語で値が食い違う宣言をどう扱うか
- 要件の例 `[任意の1文字] 行頭禁則` は、`あ。」` の `あ。` に一致した後、`。` と `」` のあいだをつなげない。禁則の文字を繰り返しにするなど、書き方を決める

## Constraints
- 結果は、ファイルの行の順番に左右されない（同じ定義名の定義し直しを除く）
- 分割禁止の範囲は数が多い。段落の編集から表示まで 50ms の目標を妨げないこと
- `rule-context` と並行して作るので、`rule-matching` の設計が決めた専用のフォルダと、組み込みの定義のファイルだけを触る。登録は行を足すだけにする
- 要件の参照元：`doc/言巻_注釈ルール要件.md` の「領域のモデル」「組み込みの定義」「効果」「評価の意味論」

## 2026-12-31 棚卸3の見積もり（main `708eba2`）

- 触るファイル: `crates/kotomaki-rules/src/` の新しいフォルダと禁則・本文の組み込みの定義、`codes.rs`（行を足す）、`crates/kotomaki/src/` の `rules.rs`・`check/`（新しい検査と `CHECKS` の1行）、`doc/言巻_注釈ルール文法.md`
- 規模: M（16〜20）タスク（見込み）
- 先に要るもの: `rule-matching`
- 優先度の区分: A（開発者が要件文書で求めた）
- 要件定義のモデル: Opus
- クラウド: 可

## 申し送り（`aozora-import` より、2026-12-31）

- 取り込んだ作品では、1つの段落の全体に、`body.block` のクラスの定義が2つ以上付くことがある（字下げと罫囲み、改丁と左右中央など）。ルビと傍点と情報も、同じ範囲か、一部だけ重なる範囲に付く。クラスはすべて残る必要がある。
- 同じ範囲に付く同じ名前の情報（`aozora_note`・`aozora_remark`）は、取り込みが1つの定義につないでいる。範囲が一部だけ重なるときは、つながない。
- コーパスの取り込んだ作品（`corpus/imported/`）で `kotomaki check` の報告が 0 件であることを、`crates/kotomaki/tests/import.rs` と同じ約束として守る。

## 申し送り（`rule-matching` より、2026-12-31）

- 照合の入口は `kotomaki_rules::matching` の `match_document` と `Matcher`。領域は `Region`、属性は `Matcher::attributes`、未評価の定義は `Matcher::unevaluated` で得る。同じ範囲の領域や、ぶつかった値は、まとめずに返す。型の説明は `.kiro/specs/completed/rule-matching/design.md` の「公開する型と入口」にある。
- 書くファイルは `src/builtin/effects.rules`・`effects.rs` と新しい `src/effects/`。`builtin/mod.rs` と `matching/` は触らない。分担の表は同じ文書の「次のウェーブの2つの spec が触るファイル」にある。中身を入れると変わるテストは `tests/matching/golden/*.snap` だけで、`KOTOMAKI_UPDATE_GOLDEN` で書き直す。
- `builtin::rule_file()` を `RuleSet::load` に渡すと、組み込みの定義が効く。`kotomaki` のコマンドは、まだ渡していない。
- Rust で評価する組み込みの定義（`Native`）では、`block`・`level`・`anchor`・`meta` のほかの条件を調べない。
- 英数字の前後の条件だけで落ちた一致は `BlockMatches::boundary_drops` で返す。報告するかどうかは決めていない。
