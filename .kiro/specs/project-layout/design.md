# Design Document

## Overview
**Purpose**: この機能は、`kotomaki.toml` のあるフォルダから、本文のファイルの並びと、ファイルごとに効く注釈と CSS の列を、どの環境でも同じ順で返す。結果を確かめる `kotomaki list` と、問題を報告する `kotomaki check` も用意する。

**Users**: 原稿の書き手は、組む前に並びと継承を確かめ、CI で原稿を検査する。`document-model`・`rule-language`・`html-output`・`lsp-server` の開発者は、`kotomaki-core` の関数と報告の型を使う。

**Impact**: 今の4つの crate は `//!` の見出しだけのひな形である。この機能で、`kotomaki-core` に報告とプロジェクトの構成を足し、`kotomaki` を CLI の実行ファイルに変え、crate の間に最初の依存を作る。

### Goals
- 同じ名前と中身のファイルの集まりから、Linux と Windows で同じ並び、同じ継承の列、同じ報告を返す。
- すべてのリンターが使う報告の型と JSON の形式を、1か所で決める。
- 後の spec が、行を1つ足すだけで検査を加えられるようにする。

### Non-Goals
- 本文・注釈・CSS の中身の解釈、include と `@import` の解決
- 重ねた後の定義や CSS の優先の判定
- ファイルの変更の監視、読み込みの結果のキャッシュ
- 本文から除くファイルを書く設定（足せる場所だけを決める）

## Boundary Commitments

### This Spec Owns
- `crates/kotomaki-core/src/report/`：根からの相対パス、位置と範囲、報告の型、報告の並べ方、形式の版
- `crates/kotomaki-core/src/project/`：根の判定、`kotomaki.toml` の読み込み、本文のファイルの列挙、継承の列、出力の設定の層
- `crates/kotomaki/src/`：引数、出力、終了コード、一覧、検査の土台（`check/body` を除く）
- `kotomaki.toml` の `[body]` の `reading` と、`[[edition]]`
- 区分が `layout` の報告の種別
- ルートの `Cargo.toml` の `[workspace.dependencies]` と、公開の前に動かす Windows のテスト

### Out of Boundary
- 本文のファイルを開いて読むことと、読めないときや UTF-8 でないときの報告（`document-model`）
- 継承しない指定の文法と読み取り、include で取り込んだファイルの一覧、注釈の検査（`rule-language`）
- 選ばれた注釈と CSS のファイルの中身の検査（`rule-language`・`html-output`）
- 報告の位置から LSP の位置への変換（`lsp-server`）

### Allowed Dependencies
- `report/` は、この crate のほかのモジュールを使わない。`project/` は `report/` だけを使う。
- `kotomaki` は `kotomaki-core` を使う。`kotomaki-core` は、ほかの言巻の crate を使わない。
- `clap` を使えるのは `kotomaki` だけとする。`kotomaki-lsp` が CLI の依存を持たずに `kotomaki-core` を使えるようにするためである。
- 外部の crate は「Technology Stack」の表のものに限る。

### Revalidation Triggers
- 「ほかの spec に渡す契約」の節にある型、関数、JSON の項目を変えるとき
- 並び順、本文に含める規則、継承の列の規則を変えるとき
- `kotomaki.toml` の項目の名前か値、サブコマンドかオプションの名前、終了コードを変えるとき
- 対象を絞ったときに報告を残す規則を変えるとき

## Architecture

### Existing Architecture Analysis
- crate の間の依存も外部の依存もないので、置き換える処理はない。
- 版は `[workspace.package]` で全 crate にそろえる。公開は `.github/workflows/crates-io.yml` が行う。
- `.gitattributes` が改行を LF にそろえるので、CRLF や単独の CR を含むテストのデータは、テストの中で作る。

### Architecture Pattern & Boundary Map

```mermaid
graph TB
    subgraph CliCrate[kotomaki]
        Main[main and cli]
        Target[target]
        List[list]
        Check[check]
        CheckText[check body by document model]
        Output[output]
    end
    subgraph CoreCrate[kotomaki core]
        Project[project]
        Report[report]
        Lint[model markdown lint by document model]
    end
    Lsp[kotomaki lsp]
    Main --> List
    Main --> Check
    List --> Target
    Check --> Target
    Check --> CheckText
    List --> Output
    Check --> Output
    Target --> Project
    Output --> Report
    Project --> Report
    CheckText --> Lint
    CheckText --> Project
    Lint --> Report
    Lsp --> Project
```

**Architecture Integration**:
- **分け方**：環境に触る処理（フォルダの読み取り）と、名前だけで決まる処理（順番、除外、報告）を分ける。列挙は、フォルダを読む関数を引数で受け取る。大文字と小文字だけが違う名前のように、Windows のディスクに置けない組み合わせも、どの OS でもテストできる。
- **依存の向き**：`report` → `project` → `kotomaki` の `target` → `list`・`check` の順とし、右から左だけを使う。
- **新しい trait は作らない**。フォルダを読む処理は関数の引数、検査は関数の配列で足りる。

### Technology Stack

| Layer | Choice / Version | Role in Feature | ライセンス |
|-------|------------------|-----------------|-------|
| CLI | `clap` 4.6（既定の機能を切り、`std`・`derive`・`help`・`usage`・`error-context` を使う） | 引数、サブコマンド、ヘルプ | MIT OR Apache-2.0 |
| 設定 | `toml` 1.2（既定の機能を切り、`parse` だけを使う） | 値とキーの位置を付けて TOML を読む | MIT OR Apache-2.0 |
| JSON | `serde` 1（`derive`）、`serde_json` 1 | 報告と一覧の出力、報告の付加の情報 | MIT OR Apache-2.0 |
| 文字 | `unicode-normalization` 0.1.26 | NFC の判定 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| 開発用 | `tempfile` 3 | テスト用のフォルダ | MIT OR Apache-2.0 |
| CI | GitHub Actions `windows-latest` | 公開の前のテスト | − |

間接の依存も MIT、Apache-2.0、Unlicense、Zlib、Unicode-3.0 のどれかで、MIT の crate から使える（2026-12-25 に `cargo tree` で確かめた）。フォルダの列挙には標準ライブラリを使う。

## File Structure Plan

### Directory Structure
```
crates/kotomaki-core/src/
├── lib.rs                # pub mod report; pub mod project; を足す
├── report/
│   ├── mod.rs            # Code, Severity, Report, Related, FORMAT_VERSION, 並べ方
│   ├── path.rs           # ProjectPath（根からの相対パスと、その順番）
│   └── position.rs       # Position, TextRange, LineIndex
└── project/
    ├── mod.rs            # Project（開く、本文の並び、対象の選択、実際のパス）
    ├── codes.rs          # 区分 layout の Code の定数
    ├── locate.rs         # 対象のパスから根を探す
    ├── config.rs         # kotomaki.toml の読み込みと報告
    ├── names.rs          # 名前だけで決まる規則（本文に含めるか、NFC、大文字と小文字、桁数）
    ├── scan.rs           # フォルダの読み取りと、列挙
    ├── inherit.rs        # 継承の列
    └── edition_layers.rs  # 出力の設定のパスの確認
crates/kotomaki-core/tests/
└── project_fs.rs         # 実際のフォルダを使うテスト（リンク、Windows だけのテストを含む）

crates/kotomaki/src/
├── main.rs               # 入口。サブコマンドの呼び出しと終了コード
├── cli.rs                # 引数の定義と、引数の誤りの日本語の説明
├── target.rs             # 対象からプロジェクトを開く処理と、対象による報告の絞り込み
├── output.rs             # 人が読む形式と JSON の書き出し
├── list.rs               # 一覧のコマンド
└── check/
    ├── mod.rs            # 検査の登録（CHECKS）と実行
    ├── layout.rs         # この spec の検査
    └── body/             # document-model が作る（この spec では作らない）
crates/kotomaki/tests/
├── cli.rs                # 引数、終了コード、標準出力と標準エラー出力の分け方
├── list.rs
├── check.rs
├── promises.rs          # 終了コード 2 の出し先など、CLI の全体の約束
└── common/mod.rs        # テスト用の原稿を作る共通の処理

doc/プロジェクトの構成とCLI.md   # 利用者向けの説明
```

利用者向けの説明には、`kotomaki.toml` の項目、並び順、継承、コマンド、終了コード、JSON の項目、`layout` の種別の一覧を書く。`010_序章-2.md` が `010_序章.md` より前に並ぶことも、例を挙げて書く。

### Modified Files
- `Cargo.toml` — `[workspace.dependencies]` に `kotomaki-core = { path = "crates/kotomaki-core", version = "0.0.3" }` を足す（版は、そのときの `[workspace.package]` と同じ値）
- `crates/kotomaki-core/Cargo.toml`、`crates/kotomaki/Cargo.toml` — 依存を足す。`kotomaki` からは `kotomaki-core.workspace = true` と書く
- `Cargo.lock` — 作り直す
- `crates/kotomaki/src/lib.rs` — 削除する。`//!` の見出しは、CLI の説明に直して `main.rs` に移す
- `.github/workflows/crates-io.yml` — `test-windows` の job を足し、`publish` の `needs` に加える
- `README.md`、`.kiro/steering/structure.md` — `kotomaki` の役割を「CLI」に、`kotomaki-core` の役割に報告とプロジェクトの構成を加える
- `doc/crates-io-publish.md`、`.claude/skills/release/SKILL.md`（段6の失敗の表） — 公開の前の検査に `test-windows` が加わったことを書く

## System Flows

```mermaid
flowchart TD
    Start[引数を読む] -->|誤り| Exit2[理由を標準エラー出力に書き 2]
    Start --> Locate[対象から根を探す]
    Locate -->|見つからない 読めない リンクを通る| Exit2
    Locate --> Config[設定を読む]
    Config -->|権限がない| Exit2
    Config -->|誤りがある| Reject[設定の報告だけを出力し 1]
    Config --> Scan[根の下の全体を列挙する]
    Scan --> Select[出力の設定の名前と対象を確かめる]
    Select -->|名前がない 本文に含まれない| Exit2
    Select --> Collect[一覧か検査の結果を集める]
    Collect --> Filter[対象で報告を絞り 並べる]
    Filter --> Write[書き出す]
    Write -->|エラーの報告あり| Exit1[1]
    Write -->|エラーの報告なし| Exit0[0]
```

- 終了コードは、絞った後の報告で決める。
- 何も書き出していない段階で終了コード 2 に決まるので、標準出力は空になる。

## Requirements Traceability

| Requirement | Summary | Components | Interfaces・Flows |
|---|---|---|---|
| 1.1, 1.2, 1.3 | 根の判定 | Locate, Inherit, Target | `locate`、`LocateError` |
| 1.4, 1.5, 1.6 | 設定の読み込みと誤り | Config | `Config`、`OpenError::Config` |
| 1.7 | 下にある別のプロジェクト | Scan | `layout/nested-project` |
| 1.8, 1.9, 1.10 | 本文の読み方 | Config | `ReadingMode`、`layout/config-value` |
| 2.1, 2.2, 2.3, 2.4 | 並び順 | Scan, ProjectPath | `Project::text_files` |
| 2.5, 2.6, 2.7, 2.8 | 本文に含める規則 | Names, Scan | `Exclusion` |
| 2.9, 2.10 | 空の並び、読めないフォルダ | Scan | `layout/unreadable-folder` |
| 3.1, 3.2 | 環境によらない順番 | ProjectPath, Scan | `Ord for ProjectPath` |
| 3.3, 3.4 | NFC、大文字と小文字だけの違い | Names | `layout/not-nfc`、`layout/case-conflict` |
| 3.5, 3.6 | 決まった名前の一致 | Names, Locate, Scan | `layout/misnamed-file` |
| 3.7, 3.8 | 文字列にできない名前、リンク | Scan, Locate | `layout/not-unicode`、`layout/link` |
| 3.9 | 出力するパス | ProjectPath | `ProjectPath` |
| 3.10 | Linux と Windows のテスト | ReleaseWorkflow | `test-windows` |
| 4.1, 4.2, 4.3, 4.4, 4.5, 4.6 | 桁数の報告 | Names | `layout/uneven-digits` |
| 5.1, 5.2, 5.3, 5.4, 5.5, 5.9 | 継承の列 | Scan, Inherit | `Project::inheritance` |
| 5.6, 5.7, 5.8 | 継承しない指定 | Inherit | 引数 `stops` |
| 6.1, 6.2 | 出力の設定の読み込み | Config | `EditionSetting` |
| 6.3, 6.4, 6.5 | 層を加える | Inherit | 引数 `edition` |
| 6.6, 6.8 | パスの解釈と確認 | EditionLayers | `Project::edition_layers` |
| 6.7 | 名前がない | Target, List | 終了コード 2 |
| 7.1, 7.2, 7.3, 7.4 | サブコマンド、ヘルプ、版、既定の対象 | Cli | 「サブコマンド」の表 |
| 7.5, 7.6, 7.7 | 終了コード | Main, Target | System Flows |
| 7.8, 7.9 | 2つの形式 | Cli, Output | `--format` |
| 7.10 | ファイルを変えない | 全体 | 読み取りの関数だけを使う |
| 7.11 | ほかのプログラムから使う | Project, Report | 「ほかの spec に渡す契約」 |
| 8.1, 8.2, 8.3, 8.7 | 一覧の内容 | List, Output | 一覧の JSON、人が読む形式 |
| 8.4 | 本文に含まれない対象 | Project, Target | `Project::select` |
| 8.5, 8.6 | 一覧と報告の出し先 | Output | 出し先の表 |
| 9.1, 9.5, 9.11, 9.12 | JSON の項目と版 | Report, Output | `FORMAT_VERSION`、報告の JSON |
| 9.2, 9.3, 9.4 | 位置の数え方 | LineIndex | `LineIndex::position` |
| 9.6, 9.7 | 種別の書き方 | Report, Codes | `Code::new` |
| 9.8 | 報告の並び | Report | `sort_reports` |
| 9.9 | 環境によらない説明 | Report, Codes | 「説明の文の作り方」 |
| 9.10 | 人が読む報告 | Output | 人が読む形式 |
| 9.13 | UTF-8 でないファイル | Config | `layout/config-not-utf8` |
| 10.1, 10.2, 10.3, 10.4 | 検査の実行と追加 | Check, Output | `CHECKS` |
| 10.5 | 本文に含まれない対象 | Target | 8.4 と同じ |
| 10.6 | 対象による絞り込み | Target | `in_scope` |
| 10.7 | すべての出力の設定の検査 | Check | `check/layout.rs` |

## Components and Interfaces

| Component | 場所 | Intent | Req Coverage | Key Dependencies | Contracts |
|---|---|---|---|---|---|
| ProjectPath | core `report/path.rs` | 相対パスと順番 | 2, 3, 9 | なし | Service |
| LineIndex | core `report/position.rs` | バイト位置から行と列を求める | 9 | なし | Service |
| Report | core `report/mod.rs` | 報告の型と並べ方 | 9 | ProjectPath, LineIndex (P0) | Service |
| Codes | core `project/codes.rs` | `layout` の種別の一覧 | 9 | Report (P0) | − |
| Locate | core `project/locate.rs` | 根を探す | 1, 3 | ProjectPath (P0) | Service |
| Config | core `project/config.rs` | 設定を読む | 1, 6, 9 | Report, toml (P0) | Service |
| Names | core `project/names.rs` | 名前の規則 | 2, 3, 4 | Report, unicode-normalization (P0) | − |
| Scan | core `project/scan.rs` | 列挙 | 1〜5 | Names (P0) | − |
| Inherit | core `project/inherit.rs` | 継承の列 | 1, 5, 6 | Scan (P0) | Service |
| EditionLayers | core `project/edition_layers.rs` | 出力の設定の層 | 6 | Config (P0) | Service |
| Project | core `project/mod.rs` | 外から使う入口 | 7, 8 | 上のすべて (P0) | Service |
| Cli・Main | `cli.rs`・`main.rs` | 引数と終了コード | 7 | clap (P0) | API |
| Target | `target.rs` | プロジェクトを開き、報告を絞る | 1, 6, 7, 8, 10 | Project (P0) | − |
| Output | `output.rs` | 書き出し | 7, 8, 9, 10 | Report, serde_json (P0) | API |
| List | `list.rs` | 一覧 | 6, 8 | Target, Output (P0) | − |
| Check | `check/` | 検査の登録と実行 | 10 | Target, Output (P0) | Service |
| ReleaseWorkflow | `.github/workflows/crates-io.yml` | Windows のテスト | 3 | − | Batch |

### ほかの spec に渡す契約

`document-model` などの後の spec は、この節だけを前提にしてよい。型の項目は `pub` とする。

#### 報告（`kotomaki_core::report`）

```rust
/// 報告の JSON の形式の版。
pub const FORMAT_VERSION: u32 = 1;

/// 報告の種別。`<区分>/<名前>` の形。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct Code(&'static str);
impl Code {
    /// 書き方が誤っていれば panic する。定数に入れると、ビルドの時点で誤りが見つかる。
    pub const fn new(code: &'static str) -> Self;
    pub const fn as_str(&self) -> &'static str;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity { Error, Warning }

/// 報告の1件。
#[derive(Clone, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Report {
    pub code: Code,
    pub severity: Severity,
    pub message: String,
    pub path: ProjectPath,
    pub range: Option<TextRange>,                       // None なら JSON で省く
    pub related: Vec<Related>,                          // 空なら省く
    pub data: serde_json::Map<String, serde_json::Value>, // 空なら省く
}
impl Report {
    pub fn error(code: Code, path: ProjectPath, message: impl Into<String>) -> Self;
    pub fn warning(code: Code, path: ProjectPath, message: impl Into<String>) -> Self;
    pub fn with_range(self, range: TextRange) -> Self;
    pub fn with_related(self, related: Related) -> Self;
    pub fn with_data(self, key: &str, value: serde_json::Value) -> Self;
}

/// 報告に関係するほかの場所。
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Related {
    pub path: ProjectPath,
    pub message: String,
    pub range: Option<TextRange>,                       // None なら JSON で省く
}

/// 報告を決まった順に並べる。
pub fn sort_reports(reports: &mut [Report]);
```

- `data` は、機械が使う付加の情報を入れる JSON のオブジェクトである。キーの名前と意味は、`code` を定めた spec が決めて文書に書く。人が読む形式には出さない。
- `sort_reports` の比べ方は 9.8 のとおりとする。どの項目も同じ報告は、渡された順のままにする。

#### パス（`kotomaki_core::report::ProjectPath`）

```rust
/// 根からの相対パス。区切りは `/`、根そのものは `.`、根の外は `../` で始まる。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProjectPath(String);
impl ProjectPath {
    pub fn root() -> Self;
    /// `/` 区切りの相対パスから作る。空の要素と `.` を除き、`..` は前の要素と打ち消す。
    pub fn new(path: &str) -> Self;
    pub fn join(&self, name: &str) -> Self;
    /// 根の親は `None`。
    pub fn parent(&self) -> Option<Self>;
    pub fn file_name(&self) -> Option<&str>;
    /// `self` が `folder` そのものか、その下にあるか。
    pub fn is_in(&self, folder: &ProjectPath) -> bool;
    pub fn as_str(&self) -> &str;
}
impl Ord for ProjectPath { /* 要素ごとに、コードポイント順で比べる。根が最初 */ }
impl Serialize for ProjectPath { /* 文字列として書く */ }
```

`ProjectPath::new` は、`/` で始まる文字列を渡さないことを前提とする。絶対パスかどうかは、呼ぶ側が先に調べる。

#### 位置と範囲（`kotomaki_core::report`）

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct Position { pub offset: usize, pub line: usize, pub column: usize }

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct TextRange { pub start: Position, pub end: Position }

/// ファイルの中身の、バイトの位置から行と列を求める表。
pub struct LineIndex<'a> { /* 非公開 */ }
impl<'a> LineIndex<'a> {
    /// `text` は、BOM と改行コードを含む、ファイルの中身そのもの。
    pub fn new(text: &'a str) -> Self;
    pub fn position(&self, offset: usize) -> Position;
    pub fn range(&self, bytes: std::ops::Range<usize>) -> TextRange;
}
```

- `offset` は、BOM を除いたり改行をそろえたりする前のバイト列の位置とする。`document-model` が BOM を除いてからパースするときは、3 を足してから渡す。
- `offset` がファイルの長さを超えるときは、ファイルの終わりとする。文字の途中を指すときは、その文字の頭とする。
- 行の区切りの文字は、その前の行に属する。CRLF の LF の位置も、前の行とする。
- 先頭の BOM の `offset` は 0、直後の文字は 3 で、`column` はどちらも 1 とする。

#### プロジェクト（`kotomaki_core::project`）

```rust
pub struct Location { pub root: PathBuf, pub target: ProjectPath }
/// 対象のファイルかフォルダから、根を探す。
pub fn locate(target: &Path) -> Result<Location, LocateError>;

#[derive(Debug)]
pub enum LocateError {
    TargetNotFound,
    TargetUnreadable(std::io::Error),
    TargetNotUnicode,
    /// 根の下のリンクを通っている。
    TargetThroughLink { link: PathBuf },
    /// 探し始めたフォルダ。
    RootNotFound { start: PathBuf },
    /// `kotomaki.toml` がリンクになっている。
    ConfigIsLink { path: PathBuf },
}

pub struct Project { /* 非公開 */ }
impl Project {
    /// `root` は `locate` が返したフォルダ。
    pub fn open(root: &Path) -> Result<Project, OpenError>;
    pub fn root(&self) -> &Path;
    pub fn config(&self) -> &Config;
    /// 本文のファイル。文書の中の順。
    pub fn text_files(&self) -> &[ProjectPath];
    /// 設定と列挙で見つかった報告。出力の設定のパスの報告は含まない。
    pub fn reports(&self) -> &[Report];
    /// 相対パスを、OS に渡せるパスに直す。
    pub fn real_path(&self, path: &ProjectPath) -> PathBuf;
    /// 対象の中にある本文のファイル。対象が本文に含まれなければ、その理由。
    pub fn select(&self, target: &ProjectPath) -> Result<Vec<&ProjectPath>, Exclusion>;
    /// 出力の設定のパスを確かめる。見つからない層は `None` にし、報告に入れる。
    pub fn edition_layers(&self, setting: &EditionSetting) -> (EditionLayers, Vec<Report>);
    /// 本文のファイル1つに効く注釈と CSS。
    pub fn inheritance(
        &self,
        file: &ProjectPath,
        edition: Option<&EditionLayers>,
        stops: &BTreeSet<ProjectPath>,
    ) -> Inheritance;
}

#[derive(Debug)]
pub enum OpenError {
    /// `kotomaki.toml` を読めない。
    Unreadable(std::io::Error),
    /// `kotomaki.toml` に誤りがある。警告も含む、設定の報告のすべて。
    Config(Vec<Report>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exclusion { Underscore, Dot, NotMarkdown, Link, OtherProject, UnreadableFolder, NotListed }

pub struct Config { pub reading: ReadingMode, pub editions: Vec<EditionSetting> }

/// 本文の読み方。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReadingMode { #[default] Technical, Novel }

pub struct EditionSetting { pub name: String, pub rules: Option<LayerSetting>, pub css: Option<LayerSetting> }
pub struct LayerSetting { pub path: String, pub range: TextRange }

#[derive(Default)]
pub struct EditionLayers { pub rules: Option<ProjectPath>, pub css: Option<ProjectPath> }

pub struct Inheritance { pub rules: Vec<Layer>, pub css: Vec<Layer> }
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Layer { pub path: ProjectPath, pub origin: LayerOrigin }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LayerOrigin { Folder, Edition }
```

**継承しない指定の受け取り方**：`stops` は、継承しない指定が書かれた `_kotomaki.rules` のパスの集合とする。`inheritance` は、フォルダの継承で加わった要素の中で本文に最も近い `stops` の要素より前にある、`LayerOrigin::Folder` の要素を `rules` から除く。`css` と `LayerOrigin::Edition` の要素は変えない。

`rule-language` は、空の集合で得た列から読むファイルを集め、指定を読み取ってから、もう一度 `inheritance` を呼ぶ。この spec の CLI は空の集合を渡す。

#### 検査を足す場所（`crates/kotomaki/src/check/mod.rs`）

```rust
/// 検査の1つ。文書の全体を調べ、見つけた報告をすべて返す。
pub(crate) type Check = fn(&Project) -> Vec<Report>;

/// 検査の一覧。検査を足すときは、ここに1行足す。
const CHECKS: &[Check] = &[layout::check];
```

`document-model` は `check/body/mod.rs` に `pub(crate) fn check(project: &Project) -> Vec<Report>` を作り、`mod body;` と `CHECKS` の `body::check` の2行を足す。

- 検査は、対象の指定を見ずに文書の全体を調べる。並べ替え、対象による絞り込み、終了コードは `check/mod.rs` が受け持つ。
- 対象による絞り込みは、`Report::path` だけで決める。ID の重複のように複数のファイルにまたがる問題は、ファイルごとに1件ずつ報告し、残りの場所を `related` に入れる。そうすると、どのファイルを対象にしても報告が残る。
- 検査は途中で止まらない。読めないファイルがあれば、エラーの報告を1件返して残りを続ける。
- 種別の区分は、`document-model` が `body`、`rule-language` が `rules`、`html-output` が `css` とする。

### core：report

**Responsibilities & Constraints**
- `Report` は `kotomaki-core` の `Serialize` で JSON になる。CLI と LSP サーバーは、同じ項目の名前を使う。
- **説明の文の作り方**：`message` は、このリポジトリの中の日本語の文と、名前・数・位置だけから作る。OS のエラーの文と、外部の crate のエラーの文は入れない。`std::io::Error` からは `kind()` だけを読み、「読む権限がありません」か「読み込めませんでした」のどちらかにする。
- 終了コード 2 のときの標準エラー出力は報告ではないので、OS のエラーの文をかっこに入れて添えてよい。

### core：project

#### Locate

- 対象を `std::fs::canonicalize` で実際の場所に直してから、上へ順に探す。Windows では、このときにディスク上の大文字と小文字の名前も得られる。
- 各フォルダで `kotomaki.toml` の有無を調べ、あれば、フォルダの一覧に大文字と小文字まで一致する名前があることを確かめる。フォルダの一覧を読む権限がなければ、有無の結果を使う。
- 根が見つかった後、指定されたパスとその上のフォルダを順に調べ、根か根の下に置かれたリンクがあれば `TargetThroughLink` とする。根より上にあるリンクは認める。
- `kotomaki.toml` という名前のフォルダは無視する。リンクなら `ConfigIsLink` とし、上のフォルダを探し続けない。

#### Config

`kotomaki.toml` の項目は次のとおりとする。

```toml
[body]
reading = "novel"            # "technical"（既定）か "novel"

[[edition]]
name = "文庫"                # 必須。空にできない。ほかの出力の設定と同じ名前は使えない
rules = "判型/文庫.rules"    # 省略できる
css = "../共通/文庫.css"     # 省略できる
```

- 項目の表を `config.rs` に1つ置き、読み込みと知らない項目の警告の両方に使う。後の spec は、この表と `Config` に行を足す。
- 本文に関わる設定は `[body]` に置く。本文から除くファイルを書く設定を足すときは、`[body]` の項目と `Exclusion` の種類を足す。
- TOML として読めないときは、最初の誤りだけを報告する。後の誤りは、最初の誤りから続けて起きることが多いためである。`toml` crate の英語の説明は `data.detail` に入れる。
- 型と値の誤りは、見つかったすべてを報告する。

#### Names と Scan

Scan は、フォルダを読む関数を受け取る。実際の読み取りとテスト用の一覧で、同じ列挙の処理を使う。

```rust
pub(crate) enum EntryKind { File, Folder, Link, Other }
/// `name` は、Unicode の文字列にできなければ `None`。
pub(crate) struct Entry { pub name: Option<String>, pub kind: EntryKind }
pub(crate) fn scan(
    read: &mut dyn FnMut(&ProjectPath) -> std::io::Result<Vec<Entry>>,
) -> Listing;
```

`Listing` は、本文のファイルの並び、読んだフォルダごとの `_kotomaki.rules` と `_kotomaki.css` の有無、除いた項目と理由（`Exclusion`）、報告を持つ。`Project::select` は、対象か、それに最も近い上のフォルダの理由を返す。ただし、対象そのものが読めないフォルダのときと、根を読めないときは、空の並びを `Ok` で返す。`layout/unreadable-folder` の報告が残り、終了コードは 1 になる。`Exclusion::UnreadableFolder` は、対象が読めないフォルダの下にあるときだけに使う。

1つの項目は、上の行から順に当てはめ、最初に当てはまった行で決める。

| 順 | 条件 | 扱い |
|---|---|---|
| 1 | 名前を Unicode の文字列にできない | 除く。フォルダごとに1件の `layout/not-unicode` |
| 2 | 名前が `_kotomaki.rules` か `_kotomaki.css` と一致する（大文字と小文字の違いは無視する） | リンクなら `layout/link`。名前が完全に一致するファイルなら継承に使う。大文字と小文字が違うファイルなら `layout/misnamed-file`。フォルダなら除き、報告しない |
| 3 | 名前が `_` か `.` で始まる | 中身ごと除く。報告しない。リンクでも、中に別の `kotomaki.toml` があっても同じ |
| 4 | リンク | 除く。`layout/link` |
| 5 | フォルダで、中に `kotomaki.toml` という名前のファイルかリンクがある | 中身ごと除く。`layout/nested-project` |
| 6 | フォルダ | その位置に中身を展開する。読めなければ `layout/unreadable-folder` |
| 7 | 拡張子が `.md`（ASCII の大文字と小文字を区別しない）のファイル | 本文に含める |
| 8 | それ以外 | 除く。報告しない |

- リンクは `FileType::is_symlink` で見分ける。標準ライブラリのソースで、ジャンクションが含まれ、OneDrive の置き換え用のファイルが含まれないことを確かめた。
- 名前についての3つの警告（NFC、大文字と小文字、桁数）は、7の項目と、6の項目のうち中（下の階層を含む）に本文のファイルが1つ以上あるフォルダだけを調べる。画像だけのフォルダなどに警告を出さないためである。
- 大文字と小文字だけの違いは、文字ごとに大文字にした結果で比べる。大文字にすると2文字以上になる文字は、そのままにする。Windows の変換表とは一部の文字で違うが、結果は警告だけに使う。

#### Inherit と EditionLayers

- include で取り込んだファイルと継承しない指定を一覧に反映する処理は、`rule-language` が `list.rs` に足す。
- 列は、根から本文のファイルのあるフォルダまでの順に、`Listing` の有無を見て作る。最後に `EditionLayers` の層を加える。
- 出力の設定のパスは、どの OS でも同じ規則で調べる。`/` か `\` で始まるか、英字1文字と `:` で始まるものを絶対パスとする。
- 相対パスは `/` で分け、根から1つずつたどる。`..` は上のフォルダに移り、名前はフォルダの一覧と、大文字と小文字まで比べる。途中か最後がリンクのとき、最後がファイルでないときは、ファイルがないものとする。
- `../` で根の外に出てから根の中に戻るパス（`../作品/判型/文庫.rules` など）は、根からのパス（`判型/文庫.rules`）に直す。1つのファイルを、いつも同じ `ProjectPath` で表すためである。
- `Project::real_path` も要素ごとにパスを組み立てる。Windows で `canonicalize` が返す `\\?\` で始まるパスは、`/` と `..` を含む文字列をつなぐと正しく開けないためである。
- 層のファイルがないときは、その層を列に入れずに続ける。

### 報告の種別

| `code` | 重要度 | `path` | `range`・`related`・`data` | 要件 |
|---|---|---|---|---|
| `layout/config-syntax` | error | `kotomaki.toml` | 誤りの位置。`data.detail` に英語の説明 | 1.5 |
| `layout/config-not-utf8` | error | `kotomaki.toml` | なし | 1.5, 9.13 |
| `layout/config-type` | error | `kotomaki.toml` | 値の範囲 | 1.5 |
| `layout/config-value` | error | `kotomaki.toml` | 値の範囲。`reading` の知らない値、`name` がない（範囲は `[[edition]]` の見出し）・空・重複（重複は、先に書かれた場所を `related` に入れる） | 1.10, 6.1 |
| `layout/config-unknown-key` | warning | `kotomaki.toml` | キーの範囲 | 1.6 |
| `layout/edition-path-absolute` | error | `kotomaki.toml` | 値の範囲 | 6.8 |
| `layout/edition-file-missing` | error | `kotomaki.toml` | 値の範囲 | 6.8 |
| `layout/nested-project` | warning | そのサブフォルダ | なし | 1.7 |
| `layout/unreadable-folder` | error | そのフォルダ | なし | 2.10 |
| `layout/not-nfc` | warning | そのファイルかフォルダ | なし | 3.3 |
| `layout/case-conflict` | warning | 名前ごとに1件 | `related` に相手の名前 | 3.4 |
| `layout/misnamed-file` | warning | そのファイル | なし | 3.6 |
| `layout/not-unicode` | error | 含んでいるフォルダ | なし | 3.7 |
| `layout/link` | warning | そのリンク | なし | 3.8 |
| `layout/uneven-digits` | warning | そのフォルダ | `related` に、桁数ごとの最初の名前。`message` にも同じ名前を書く | 4.1, 4.3 |

### kotomaki：CLI

#### サブコマンド

| 書き方 | 内容 |
|---|---|
| `kotomaki list [対象] [--edition <名前>] [--format <形式>]` | 本文の並びと、効く注釈と CSS を表示する |
| `kotomaki check [対象] [--format <形式>]` | 問題を報告する |
| `kotomaki --help`、`kotomaki <サブコマンド> --help` | ヘルプを表示する |
| `kotomaki --version` | 版を表示する |

- `<形式>` は `text`（既定）か `json` とする。
- ヘルプの見出しと説明は日本語で書く。引数の誤りは、`clap` の `ErrorKind` と文脈の値から日本語の文を作る。用意していない種類は「引数が正しくありません」とし、`clap` の文を続ける。`--edition` に値がない場合と、`--format` の値が違う場合は、`clap` の種類が同じなので、オプションの名前と値で見分けて別の文にする。
- `clap` が英語で付ける `[default: …]` と `[possible values: …]` は出さず、同じ内容を日本語の説明に書く。`--help` と `--version` の説明も日本語に替える。
- `kotomaki` だけを実行したときは、ヘルプを標準エラー出力に書き、終了コード 2 で終わる。
- すべてのサブコマンドは、`target.rs` の同じ関数で対象とプロジェクトを読む。

#### 出し先

| 場合 | 標準出力 | 標準エラー出力 |
|---|---|---|
| `list`、`text` | 一覧 | 報告 |
| `list`、`json` | 一覧と報告を入れた1つの JSON | なし |
| `check`、`text` | 報告と件数 | なし |
| `check`、`json` | 報告の JSON | なし |
| 終了コード 2 | なし | 理由 |

出力は1つの文字列にまとめてから書く。`kotomaki list | head` のように相手が先に閉じたときは、エラーにせず、決めた終了コードで終わる。

#### JSON

`check` は `version` と `reports` を、`list` はそれに `files` を加えたものを出力する。

```json
{
  "version": 1,
  "files": [
    {
      "path": "020_第一章/010_出会い.md",
      "rules": [
        { "path": "_kotomaki.rules", "origin": "folder" },
        { "path": "判型/文庫.rules", "origin": "edition" }
      ],
      "css": [{ "path": "_kotomaki.css", "origin": "folder" }]
    }
  ],
  "reports": []
}
```

- `version` は、コマンドの出力の全体を表す。`files` の項目も、9.11 と 9.12 の規則に従う。後の spec が別のコマンドの JSON を作るときも、同じ `version` を使う。`origin` などの値の種類を足すときは、項目を足すときと同じく `version` を変えない。
- `rules` と `css` は、空でも省かない。`kotomaki.toml` に誤りがあるときは、`files` を空の配列にする。

#### 人が読む形式

```text
020_第一章/010_出会い.md
  注釈  _kotomaki.rules
  注釈  判型/文庫.rules（出力の設定）
  CSS   _kotomaki.css
```
```text
kotomaki.toml:4:9: エラー: 注釈のファイル「判型/文庫.rules」がありません [layout/edition-file-missing]
020_第一章: 警告: 番号の桁数がそろっていません（1桁: 2_再会.md、2桁: 10_別れ.md） [layout/uneven-digits]
  020_第一章/2_再会.md: 1桁の番号
  020_第一章/10_別れ.md: 2桁の番号
エラー 1 件、警告 1 件
```

本文のファイルがないときの `list` は「本文のファイルはありません」と書く。

#### Target：報告の絞り込み

`list` と `check` は、同じ規則 `in_scope` で報告を絞る。対象が根のときは絞らない。`../` で始まる、根の外のファイルについての報告もすべて残す。対象が根より下のときは、次のどれかに当てはまる報告を残す。

1. `path` が、対象そのものか、対象の下にある。
2. `path` が、根から対象までのどれかのフォルダの直下にあり、名前が `kotomaki.toml` か、`_kotomaki.rules`・`_kotomaki.css` と大文字と小文字の違いを除いて一致する。
3. `path` が根で、種別が `layout/unreadable-folder` である。根を読めないと本文を1つも調べられないので、終了コードを 1 にするために残す。

`list` は、列挙と設定の報告に、`--edition` で選んだ設定のパスの報告を加える。`check` は、すべての出力の設定のパスの報告と、`CHECKS` のほかの検査の報告を加える。

### CI：ReleaseWorkflow

- **Trigger**：今の `crates-io.yml` と同じで、手動の起動と `v*` のタグの push だけとする。PR と main への push では動かさない。
- **内容**：`test-windows` の job を `windows-latest` で動かし、チェックアウトと `cargo test --workspace --locked` を実行する。Linux の `cargo test` は、今の `verify` が実行する。
- **公開との関係**：`publish` の `needs` を `[verify, test-windows]` にする。Windows のテストが失敗すると公開されない。
- 権限は `contents: read` のままとし、トークンを渡さない。

### 公開の手順への影響

- `kotomaki-core` の版は、`[workspace.package]` と `[workspace.dependencies]` の2か所になる。`/release` の段2は、すでに `[workspace.dependencies]` の版も直すと定めているので、手順を変えずに済む。
- 片方だけを上げると、`cargo update --workspace` が失敗して止まる。写しの中で、両方を上げれば公開の予行が成功することも確かめた。

## Error Handling

| 種類 | 例 | 扱い |
|---|---|---|
| 実行できない | 引数の誤り、対象か根がない、`kotomaki.toml` を読む権限がない、`--edition` の名前がない、対象が本文に含まれない | 理由を標準エラー出力に書き、終了コード 2 |
| 設定の誤り | TOML として読めない、型か値が違う | 設定の報告だけを出力し、終了コード 1 |
| 原稿の一部の問題 | 読めないフォルダ、ない層のファイル | 報告に加えて続ける。エラーがあれば終了コード 1 |
| 書き出しの失敗 | ディスクの空きがない | 理由を標準エラー出力に書き、終了コード 2 |

- `--edition` の名前がないときは、使える名前を `kotomaki.toml` に書かれた順に示す。1つもなければ「出力の設定がありません」と書く。
- 標準エラー出力に絶対パスを書くときは、Windows の `\\?\` を除いて表示する。

## Testing Strategy

### Unit Tests（`kotomaki-core`）
- `ProjectPath`：`010_序章` が `010_序章.md` より先、`010_序章-2.md` が `010_序章.md` より先、`！.md` が `𠮷.md` より先になる。根が最初になる（2.2, 2.4, 9.8）。
- `LineIndex`：BOM、LF、CRLF、単独の CR、`𠮷`、ファイルの終わり、文字の途中の位置（9.2, 9.3, 9.4）。
- `scan` にテスト用の一覧を渡し、返す順を変えても結果が同じになる。大文字と小文字だけが違う名前、NFC でない名前、読めないフォルダ、下にある別のプロジェクト、除く規則の表の各行を確かめる。根、対象そのもの、対象の上のフォルダが読めない3つの場合の `select` の結果も確かめる（1.7, 8.4, 2.3, 2.5〜2.10, 3.1〜3.8）。
- 桁数：`2_` と `10_`、番号のない名前、除かれる名前、別のフォルダ（4.1〜4.6）。
- `Config`：空のファイル、BOM だけのファイル、CRLF、知らない項目、型と値の誤りの範囲、名前の重複（1.4〜1.10, 6.1, 6.2, 9.13）。
- `inheritance`：途中にないフォルダ、複数の `stops`、`stops` があっても CSS と出力の設定の層が残る（5.1〜5.9, 6.3〜6.5）。
- 種別の定数が互いに違い、すべて `layout/` で始まる（9.6, 9.7）。

### Integration Tests
- 実際のフォルダで、根の判定、`../` を含む出力の設定のパス、名前の大文字と小文字だけが違うパス、対象のパスの途中にあるリンクを確かめる（1.1, 1.2, 3.5, 6.6, 6.8）。
- Linux だけ：シンボリックリンクと、UTF-8 でない名前（3.7, 3.8）。
- Windows だけ：ジャンクション（`mklink /J` で作る。管理者の権限が要らない）、大文字と小文字を変えて指定した対象、対になっていないサロゲートを含む名前、`\\?\` のパスからの `real_path`（3.7, 3.8, 3.9, 6.6）。

### E2E Tests（`kotomaki` の実行ファイル）
- `list`：フォルダ、ファイル1つ、`--edition` を付けた場合の2つの形式の出力を、決めた文字列と比べる（8.1〜8.7）。
- `check`：問題がない原稿、エラーと警告が混ざる原稿、対象を絞った場合、選ばれていない出力の設定の誤り（10.1〜10.3, 10.6, 10.7）。`CHECKS` に加えた検査の報告が同じ並びに入ることは、`check/mod.rs` のテストで、検査の配列を引数に渡して確かめる（10.4）。`../` のファイルのエラーを返す検査を渡し、対象が根のときに終了コード 1 になることも確かめる（7.6, 10.6）。
- 終了コード 0・1・2 の各場合と、2 のときに標準出力が空であること（7.5〜7.7, 6.7, 8.4, 10.5）。
- 実行の前後で、原稿のフォルダの一覧と中身が変わらない（7.10）。

`kotomaki.toml` を読む権限がない場合は、クラウドのセッションが root で動くので、実際のファイルでは確かめられない。`OpenError::Unreadable` から終了コード 2 になることを、関数のテストで確かめる。

### Windows の job を動かすまで確かめられないこと
クラウドでは `cargo check --target x86_64-pc-windows-gnu --tests` でコンパイルだけを確かめる。次の点は、`test-windows` を1回動かすまで未確認とする。

- ジャンクションが `layout/link` として報告されること
- 大文字と小文字を変えて指定した対象から、ディスク上の名前が得られること
- `\\?\` で始まる根から、`../` のファイルと日本語の名前のファイルを開けること
- 対になっていないサロゲートを含む名前が `layout/not-unicode` になること
- 標準出力をファイルに送ったときに、JSON が BOM のない UTF-8 になること
- `windows-latest` での job の成功と、かかる時間

ネットワークのフォルダ、OneDrive のフォルダ、権限のないフォルダは、この job でも確かめない。

## Open Questions
なし。設計ディスカッションの結果は `research.md` の11.6にある。
