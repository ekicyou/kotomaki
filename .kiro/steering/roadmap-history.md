---
inclusion: manual
---

# ロードマップの履歴

`roadmap.md` から外した記録を、書かれていたとおりに残す。見出しの深さだけを1段下げている。

## 2026-12-30 棚卸2退避（`roadmap.md` から逐語で移した・main `d094623`）

### ウェーブ編成（着手順の基準・2026-12-25 棚卸1）

- 1ウェーブは最大6本。同じソースのファイルを触る spec は、同じウェーブに入れない。
- `Cargo.lock` を触れるのは、同時に1本だけとする。2本目は、1本目が `main` に入ってから実装を始める。要件・設計・タスクは待たずに進めてよい。
- spec の間の分担は、crate ではなくサブフォルダの単位で決める（2026-12-25 開発者の承認。`project-layout` の要件ディスカッション）。
  - ほかの spec が受け持つフォルダは使うだけにする。変えたいときは、受け持つ spec に頼む。
  - `lib.rs`・`Cargo.toml`・検査の登録は、どの spec も行を足すだけにする。
  - `Cargo.lock` は、後から `main` に入る側が作り直す。

| Wave | ユニット（並べた順） | 開始コマンド | 編成根拠 |
|---|---|---|---|
| **C2**（1 本・**Fable**） | `rule-language`（v0.1.0） | `/kiro-start rule-language` | `crates/kotomaki-rules/` と、`crates/kotomaki/src/` の注釈の検査のフォルダ。先に要る `project-layout` と `document-model` は `main` に入った |

**C2 の開始コマンド**（`rule-language` は Fable のセッションで開発者が始める）:

```
Wave C2 1本（v0.1.0 1本＋割り込み 0本）
【本来の次の版 v0.1.0】
Fable
/kiro-start rule-language
```

#### その先のウェーブ（2026-12-25 の見込み）

見込みなので、次の棚卸で確かめ直す。C4 の後は、`match-snapshot` のウェーブと v0.1.0 のリリースが残る。

| ウェーブ | spec | 入る条件 | 要件定義 |
|---|---|---|---|
| C3 | `rule-matching`・`aozora-import` | `rule-language` が `main` に入った後 | Opus |
| C4 | `rule-context`・`html-output` | `rule-matching` が `main` に入った後 | Opus |

```
Wave C3（見込み）2本（v0.1.0 2本）
【本来の次の版 v0.1.0】
Opus
/kiro-start rule-matching
/kiro-start aozora-import
```

```
Wave C4（見込み）2本（v0.1.0 2本）
【本来の次の版 v0.1.0】
Opus
/kiro-start rule-context
/kiro-start html-output
```

#### クラウドでは進めない spec

なし。残りの8本とも、文書づくりも実装も Linux で進められる。

#### 直列の列

- `crates/kotomaki-rules/`: `rule-language` → `rule-matching` → `rule-context` → `match-snapshot` → `incremental-engine`
- `crates/kotomaki-core/`: `project-layout`（`report/`・`project/`・完了） → `document-model`（`model/`・`markdown/`・`lint/`・完了） → `incremental-engine`
- `crates/kotomaki/`（CLI）: `project-layout` が土台を作った（完了）。その後の spec は、受け持つフォルダに検査やコマンドを足し、登録の行だけが重なる（`document-model` は `check/body`・完了、`rule-language` は注釈の検査）。C3 と C4 では、後から実装する側が `main` を取り込んで登録を足す

### 棚卸1の裁定（2026-12-25・main `c06c5d7`）

- 初回の棚卸。10本の brief は同じ日に、ソースのない同じ `main` をもとに書いたので、brief の中身と crate のひな形を見比べて、規模・触るファイル・モデルを見積もった。規模は、実績のない見込みである。
- 分割・まとめ・新しい起票はなし。`rule-matching` は30タスクを超えるおそれがあるので、`rule-language` の後に測り直す。
- `document-model` のリンターが `project-layout` の報告の形式を使うことが分かり、C1 に実装の順番の約束を置いた。
- 棚卸の後、`project-layout` の要件ディスカッションで分担をサブフォルダの単位に変えた。C1 の「相手の crate は触らない」という約束は取り消し、上の表を直した。
- 版の区切りは、要件定義の段階1の 1 と 2 を v0.1.0、エディタの段階0を v0.2.0 とした。
- v0.2.0 の2本は `rule-context` を待つので、C1 の空いた席には入れられない。
