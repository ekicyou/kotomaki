# Brief: match-snapshot

## Problem
注釈の一致は、本文の離れた場所を直しただけでも黙って変わる。変化を PR で確かめられないと、誤ったルビや抜けに気づけない。

## Current State
求めることは `doc/言巻_注釈ルール要件.md` の「検証と再現性」で定めている。スナップショットの形式は決まっていない。

## Desired Outcome
- 一致の結果をコミットでき、ルールや本文を変えたときの影響が PR の diff で読める。
- 一度も一致しないルール、条件で落ちた一致、重なって捨てた一致、未定義のクラス、孤立した上書きが報告される。
- 青空文庫のコーパスと技術文書のサンプルで、評価エンジンのゴールデンテストが動く。

## Approach
段落ごとに一致を並べたテキストとし、離れた場所の編集で無関係な行が変わらない形にする。モデルと注釈ファイルのハッシュを含める。

## Scope
- **In**: スナップショットの形式と CLI、ルールの検証報告をまとめるコマンド、出どころの追跡の表示、コーパスでのゴールデンテスト、300 ページ相当のビルドの性能の測定
- **Out**: 編集中の差分の評価、エディタでの表示

## Boundary Candidates
- スナップショットの形式と書き出し
- 使われていないルールの判定（ファイルが直接持つルールと、継承したルールを分ける）
- ゴールデンテストと性能の測定

## Out of Boundary
- 個々の報告を見つける処理は、それぞれの spec が受け持つ。ここでは集めて、足りない判定だけを足す

## Upstream / Downstream
- **Upstream**: `rule-context`、`rule-effects`、`aozora-import`
- **Downstream**: `lsp-server`（診断と出どころの表示）

## Existing Spec Touchpoints
- **Extends**: なし
- **Adjacent**: `html-output`（未定義のクラスの判定を共有する）

## Constraints
- 出力は環境によらず同じになること
- `rule-matching` と `rule-context` は、それぞれの spec の中で小さなゴールデンテストを持つ。この spec を待たない

## 2026-12-25 棚卸1の再測定（main `c06c5d7`）

- 触るファイル: `crates/kotomaki-rules/`、`crates/kotomaki/`、スナップショット（新規）
- 規模: M（12〜16）タスク（見込み）
- 先に要るもの: `rule-context`・`rule-effects`・`aozora-import`
- 優先度の区分: A（開発者が要件文書で求めた）
- 要件定義のモデル: Opus
- クラウド: 可

## 申し送り（棚卸3より、2026-12-31）

- 衝突と、重なって捨てた一致は `rule-effects` が報告する。
- `html-output` と並行して作る。未定義のクラスを見つける処理は `html-output` が持ち、この spec は報告を集めるだけにする。`cli.rs` と `main.rs` は、コマンドの登録の行を足すだけにする。
