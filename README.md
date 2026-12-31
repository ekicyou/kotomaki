# 言巻（kotomaki）

言巻（ことまき）は、git で管理できるテキストに注釈とスタイル（CSS）を合成して組む、日本語組版システムです。

**開発中です。組版の出力は、まだできません。** 今あるのは、本文の並びと効く注釈・CSS の一覧（`kotomaki list`）、原稿の検査（`kotomaki check`）、青空文庫のテキストの取り込み（`kotomaki import`）です。crates.io の 0.0.3 までの版には、このコマンドがありません。

Kotomaki is a Japanese typesetting system that composes plain text with annotation rules and CSS. It is under development and cannot typeset yet. It can list and check the files of a manuscript project and import Aozora Bunko texts; releases up to 0.0.3 do not include these commands.

## 目指すもの

- 本文には見た目を書かず、注釈ルールで範囲を選び、CSS で表現を決める
- ルビ、圏点、縦中横、縦組みなど、日本語の組版に対応する
- 技術文書、小説、台本を同じ仕組みで組む
- スタイルを適用した画面のまま本文を編集できる

## crate

| crate | 役割 |
|---|---|
| `kotomaki` | CLI（`kotomaki` コマンド） |
| `kotomaki-core` | 共通モデル、本文のパースとリンター、報告の形式、プロジェクトの構成 |
| `kotomaki-rules` | 注釈ルールの評価エンジン。注釈ファイルの読み取り、書き出し、定義の重ね合わせと、段落の中での本文との照合ができる。`kotomaki` コマンドは、まだ照合を使わない |
| `kotomaki-lsp` | LSP サーバー |

原稿のフォルダの作り方とコマンドの使い方は [doc/プロジェクトの構成とCLI.md](https://github.com/ekicyou/kotomaki/blob/main/doc/%E3%83%97%E3%83%AD%E3%82%B8%E3%82%A7%E3%82%AF%E3%83%88%E3%81%AE%E6%A7%8B%E6%88%90%E3%81%A8CLI.md) にあります。注釈ファイルの書き方は [doc/言巻_注釈ルール文法.md](https://github.com/ekicyou/kotomaki/blob/main/doc/%E8%A8%80%E5%B7%BB_%E6%B3%A8%E9%87%88%E3%83%AB%E3%83%BC%E3%83%AB%E6%96%87%E6%B3%95.md) にあります。

要件は、リポジトリの [doc/言巻_要件定義.md](https://github.com/ekicyou/kotomaki/blob/main/doc/%E8%A8%80%E5%B7%BB_%E8%A6%81%E4%BB%B6%E5%AE%9A%E7%BE%A9.md) にあります。

## ライセンス

[MIT](https://github.com/ekicyou/kotomaki/blob/main/LICENSE)
