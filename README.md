# 言巻（kotomaki）

言巻（ことまき）は、git で管理できるテキストに注釈とスタイル（CSS）を合成して組む、日本語組版システムです。

**開発中です。公開している 0.0.x には、まだ機能がありません。**

Kotomaki is a Japanese typesetting system that composes plain text with annotation rules and CSS. It is under development, and the 0.0.x releases have no functionality yet.

## 目指すもの

- 本文には見た目を書かず、注釈ルールで範囲を選び、CSS で表現を決める
- ルビ、圏点、縦中横、縦組みなど、日本語の組版に対応する
- 技術文書、小説、台本を同じ仕組みで組む
- スタイルを適用した画面のまま本文を編集できる

## crate

| crate | 役割 |
|---|---|
| `kotomaki` | メインアプリ |
| `kotomaki-core` | 共通モデルと本文のパース |
| `kotomaki-rules` | 注釈ルールの評価エンジン |
| `kotomaki-lsp` | LSP サーバー |

要件は、リポジトリの [doc/言巻_要件定義.md](https://github.com/ekicyou/kotomaki/blob/main/doc/%E8%A8%80%E5%B7%BB_%E8%A6%81%E4%BB%B6%E5%AE%9A%E7%BE%A9.md) にあります。

## ライセンス

[MIT](https://github.com/ekicyou/kotomaki/blob/main/LICENSE)
