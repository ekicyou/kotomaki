# Brief: project-layout

## Problem
原稿は複数のファイルとフォルダに分かれる。どのファイルをどの順に読み、どの注釈とスタイルを効かせるかを1か所で決めないと、CLI・リンター・エディタで結果が食い違う。

## Current State
規則は `doc/言巻_本文要件.md`（ファイルの並べ方）、`doc/言巻_注釈ルール要件.md`（フォルダの継承）、`doc/言巻_スタイル要件.md`（`_kotomaki.css`）で定めている。実装と CLI はない。

## Desired Outcome
- フォルダを指定すると、本文のファイルが決まった順に得られる。OS や言語の設定で順番が変わらない。
- 本文のファイルごとに、効く `_kotomaki.rules` と `_kotomaki.css` の一覧が、根から順に得られる。
- その一覧を CLI で表示できる。

## Approach
ファイルを探す処理を、内容の解釈から切り離して作る。順番は名前の Unicode の文字コード順とする。CLI はサブコマンドを足せる形にし、後の spec が使う。

## Scope
- **In**:
  - `kotomaki.toml` による根の判定と設定の読み込み
  - 本文のファイルの並べ方と、サブフォルダの展開
  - `_kotomaki.rules` と `_kotomaki.css` の継承の列。判型ごとの層を選ぶ出力の設定
  - CLI の土台と、効くファイルの一覧を表示するコマンド
  - リンターの報告の共通の形式（機械で読める形式）
  - 桁数のそろっていない番号の付いた名前の報告
- **Out**: 注釈と CSS の中身の解釈、include と `@import` の解決、ファイルの変更の監視

## Boundary Candidates
- ファイルの列挙と順序
- 継承の列
- CLI と報告の形式

## Out of Boundary
- 上の階層から継承しない指定は、注釈ファイルの中に書くので `rule-language` が文法を決める。ここではその指定を受けて列を切る手段だけを用意する

## Upstream / Downstream
- **Upstream**: なし
- **Downstream**: `rule-language`、`html-output`、CLI を使うすべての spec

## Existing Spec Touchpoints
- **Extends**: なし
- **Adjacent**: `document-model`（ファイルの中身を読む側）

## Constraints
- Linux と Windows で同じ順番になること（パスの区切り文字、大文字と小文字、Unicode の正規化の違いに注意する）
- 要件の参照元：上の3文書の該当する節

## 2026-12-25 棚卸1の再測定（main `c06c5d7`）

- 触るファイル: `crates/kotomaki/`（CLI の土台、`Cargo.toml`）、`Cargo.lock`。継承の処理を置く crate は設計で決める。`crates/kotomaki-core/` には置かない
- 規模: M（10〜14）タスク（見込み）
- 先に要るもの: なし
- 優先度の区分: A（開発者が要件文書で求めた）
- 要件定義のモデル: Opus
- クラウド: 可
- `document-model` の実装がこの spec の報告の形式を待つ。形式は要件と設計の早い段で決める

## 2026-12-25 要件ディスカッションの後の変更

開発者が承認した。上の再測定の節と食い違うところは、この節を優先する。

- spec の間の分担は、crate ではなくサブフォルダの単位で決める。受け持つフォルダは `requirements.md` の「受け持つフォルダ」にある
- 触るファイル: `crates/kotomaki-core/`（報告とプロジェクトの構成のフォルダ、`lib.rs` と `Cargo.toml` への追記）、`crates/kotomaki/`、ルートの `Cargo.toml`、`Cargo.lock`、`.github/workflows/`（Windows のテスト）、`structure.md` と `README.md`（crate の役割の説明）、`doc/プロジェクトの構成とCLI.md`（新規）、`doc/crates-io-publish.md`、`.claude/skills/release/SKILL.md`
- `roadmap.md` の分担は、PR #12 で直った
