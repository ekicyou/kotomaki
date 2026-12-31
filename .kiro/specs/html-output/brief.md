# Brief: html-output

## Problem
注釈の結果を目で確かめる手段がない。書き手は、本文と注釈と CSS から組んだ結果を見たい。

## Current State
CSS の範囲と継承は `doc/言巻_スタイル要件.md` で定めている。共通モデルの要素を HTML のどの要素にするかは決まっていない。

## Desired Outcome
- CLI で、フォルダから HTML＋CSS を出力できる。横組みの技術文書と縦組みの小説をブラウザで確かめられる。
- 出力のどの範囲も、元のソースの位置と注釈の定義名にたどれる。
- 使えない CSS と未定義のクラスが報告される。

## Approach
評価の結果を HTML に変換し、フォルダごとの `_kotomaki.css` を根から順に `@layer` に入れて出力する。CLI、エディタ、のちの PDF が同じ出力と CSS を使う。

## Scope
- **In**:
  - 共通モデルから HTML の要素への対応
  - クラス、ルビ、圏点、縦中横、分割禁止、略語の展開の出力。領域が重なったときの分割と入れ子の順
  - 定義名と情報を `data-` 属性に残すこと。出力の種類ごとに情報を出すかの選択
  - CSS の継承と `@import`、判型ごとの層
  - 既定の CSS と、言巻が使う CSS の範囲の仕様
  - スタイルのリンター
  - 技術文書と小説のサンプル
- **Out**: ページ組版、PDF、`@page`、目次・索引・用語集の生成、ぶら下げと追い込み

## Boundary Candidates
- 領域から入れ子の要素への変換
- CSS の層の組み立て
- スタイルのリンター

## Out of Boundary
- 編集のための画面と、差分での表示の更新

## Upstream / Downstream
- **Upstream**: `rule-effects`、`project-layout`、`document-model`
- **Downstream**: スタイルを適用した画面での編集、段階2の PDF

## Existing Spec Touchpoints
- **Extends**: なし
- **Adjacent**: `match-snapshot`（並行して作る。評価の結果の型を共有する）

## Constraints
- CSS は素の標準 CSS とし、WebView2（Chromium）が表現できる範囲に限る
- 禁則は、注釈の「分割禁止」と CSS の `line-break` のどちらに頼るかを設計で決める
- クラスとして出すのは、注釈で明示したクラスだけとする
- Linux の Chromium で明朝を確かめるときは `"Noto Serif CJK JP"` を指定する。WebView2 での表示は Windows の実機で確かめる

## 2026-12-25 棚卸1の再測定（main `c06c5d7`）

- 触るファイル: HTML 出力の crate か `crates/kotomaki/` の新規モジュール（設計で決める）、サンプルの原稿（新規）、`Cargo.lock`。`crates/kotomaki-rules/` は触らない
- 規模: L（22〜26）タスク（見込み）
- 先に要るもの: `rule-effects`
- 優先度の区分: A（開発者が要件文書で求めた）
- 要件定義のモデル: Opus
- クラウド: 可

## 申し送り（`project-layout` より、2026-12-25）

- CSS の継承の列は `Project::inheritance` の `css` で得る。根に近い順で、`--edition` で選んだ層が最後に来る。型は`.kiro/specs/completed/project-layout/design.md` の「ほかの spec に渡す契約」に書いた。
- 同じファイルが、フォルダの継承と出力の設定の両方で列に入ることがある。`@layer` に入れるときは、同じパスが2回あることを前提にする。
- スタイルの検査は `crates/kotomaki/src/check/mod.rs` の `CHECKS` に1つ足す。種別の区分は `css` とする。
- `doc/プロジェクトの構成とCLI.md` と `README.md` は、組版の出力を「まだできない」と書いている。作ったら直す。

## 申し送り（`document-model` より、2026-12-26）

- 共通モデルは `Document`、画像のパスは `ImagePath`（`raw` と、解決した結果）で得る。型と関数は`.kiro/specs/completed/document-model/design.md` の「Service Interface」に書いた。
- `ImagePath` の解決した結果は、根の外へ出るパス（`../`）を含むことがある。画像を写すか参照するときに、根の外を読まないようにする。
- 小説の設定では、画像だけの行の次の行からその段落の終わりまでがキャプションになる。場面転換は `BlockKind::SceneBreak` で、最上位にだけ置かれる。
- 強調・太字・打ち消し線は要素にならない。HTML のタグは生の文字列として共通モデルに残る。出力に含めるかどうかを決める。

## 申し送り（棚卸3より、2026-12-31）

- `rule-matching` から `rule-effects` を分けた。領域の最終的なクラス・指示・情報は `rule-effects` が返す。そのため、始めるのは `rule-effects` の後になる。
- `match-snapshot` と並行して作る。未定義のクラスを見つける処理はこの spec が持ち、`match-snapshot` は報告を集めるだけにする。`cli.rs` と `main.rs` は、コマンドの登録の行を足すだけにする。

## 申し送り（`aozora-import` より、2026-12-31）

- 取り込んだ作品の注釈は、`aozora-` で始まるクラス（字下げ、傍点の種類、改ページなど）を付ける。CSS は書き出さない。クラスの一覧は `doc/言巻_青空文庫の注記の対応表.md` にある。未定義のクラスを調べると、取り込んだだけの作品では多くの報告が出る。既定の CSS を用意するか、報告の数を抑えるかを決める。
