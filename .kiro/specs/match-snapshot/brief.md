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

## 申し送り（`aozora-import` より、2026-12-31）

- コーパスはリポジトリの直下の `corpus/` にある。元のファイル（`source/`）は7作品、取り込んだ作品（`imported/`）は『銀河鉄道の夜』『羅生門』『山月記』『注文の多い料理店』の4つである。残りの3作品は、テストの中で `kotomaki import` を動かして作る。本文が 30 万字以上の『吾輩は猫である』と『ドグラ・マグラ』は、最適化しないビルドで1作品 0.6 秒ほどで取り込める。
- コーパスは crates.io のパッケージの外にある。コーパスを読むテストは、`crates/kotomaki/Cargo.toml` の `exclude` に足す。
- 取り込みのテストは `crates/kotomaki/tests/corpus.rs` にある。どの引用も本文の1か所だけに当たることを、評価エンジンを使わずに確かめている。評価の結果と比べる相手に使える。

## 申し送り（`rule-matching` より、2026-12-31）

- 結果の公開の型は `Debug`・`Clone`・`PartialEq` を持つ。領域からファイル・行・層・優先度とソースの位置をたどる例は、`crates/kotomaki-rules/tests/matching/golden.rs` にある。小さなゴールデンテストの形式も、そこで決めた。
- 速さの計測は `crates/kotomaki-rules/tests/matching/speed.rs` にある。手で動かす。結果は `.kiro/specs/completed/rule-matching/research.md` の 11 に記録した。
