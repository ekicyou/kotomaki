# Design Document: aozora-import

## Overview

**Purpose**: 青空文庫形式のテキストを、記号のない本文（Markdown）と、1か所ずつの注釈に分けて書き出す `kotomaki import` を作る。注釈の評価の開発者に、著作権の切れた実際の小説をテストのデータとして渡す。

**Users**: 手元の青空文庫のテキストを言巻で扱いたい原稿の書き手。ゴールデンテスト（`match-snapshot`）と、引用＋文脈の評価（`rule-context`）を作る開発者。

**Impact**: `kotomaki` に、原稿のファイルを作る最初のコマンドが加わる。リポジトリの直下に `corpus/` ができる。`crates/kotomaki-core/` と `crates/kotomaki-rules/` は変えない。外部の依存も足さないので、`Cargo.lock` は変わらない。

### Goals

- 1つのコマンドで、`kotomaki list` と `kotomaki check` がそのまま動く作品のフォルダを作る
- 元のファイルのルビと注記を1つも黙って捨てず、変換・情報・報告のどれかに分けて数を出す
- どの個別の指定も、本文の1か所だけに当たる
- コーパスの7作品の取り込みと確認を、最適化しない `cargo test` で 10 秒以内に終える

### Non-Goals

- 青空文庫形式の書き出し、小説家になろう形式、XHTML 版、ダウンロードと zip の展開
- 個別の指定の評価（`rule-context`）と、付けたクラスの CSS（`html-output` 以降）
- 変換の処理をほかの crate から使える公開の API。使う側ができたときに crate へ分ける

## Boundary Commitments

### This Spec Owns

- `crates/kotomaki/src/import/`：青空文庫形式の読み取り、変換、作品のフォルダの書き出し
- `kotomaki import` の引数、出力、終了コードと、区分 `import` の報告の種別
- 取り込みが付けるクラス（`aozora-…`）、情報（`aozora_note`・`aozora_remark`）、定義名（`aozora.…`）、front matter の項目の名前
- 面区点番号とアクセント分解の表（`crates/kotomaki/src/import/` の中のデータ）
- `doc/言巻_青空文庫の注記の対応表.md`
- `corpus/`：元のファイル、取り込んだ作品、一覧

### Out of Boundary

- 本文の読み方、注釈の文法、`check` の検査。食い違いが見つかったら、`kotomaki-core` と `kotomaki-rules` を直さずに申し送る
- 前後の文字列が段落をまたぐ指定の評価。`.kiro/specs/rule-context/brief.md` に申し送りを書いた
- コーパスを使うゴールデンテストと性能の測定（`match-snapshot`）
- ページに依存する見せ方
- `kotomaki-core` の `Position::offset` の説明の修正。説明は「UTF-8 のバイト数」だが、取り込みの報告では元のファイルのバイト数になる。core を変えないので、完了のときに申し送る

`rule-matching` と同じファイルを触らず、`Cargo.lock` も変えないので、実装は `rule-matching` を待たずに進める。

### Allowed Dependencies

- `import/` → `kotomaki-core` の `report`（`Report`・`Code`・`ProjectPath`・`Position`・`TextRange`・`sort_reports`）、`kotomaki-rules` の `model` と `writer::format_definition`、同じ crate の `cli`・`output`
- 単体テストと `tests/corpus.rs` では、`kotomaki-core` の `markdown`・`lint` と、`kotomaki-rules` の `syntax::parse_file` も使う
- 禁止：外部の crate を足すこと。`import/` から `check/`・`list.rs`・`target.rs` を使うこと。実行中にネットワークか、パッケージの外のファイルを読むこと

### Revalidation Triggers

- 小説の読み方（1行1段落、空行、空白、見出し）かエスケープの扱いが変わったとき：本文の読み直しのテストを動かす
- `format_definition`、引用＋文脈、`has=`、`body.block` の書き方が変わったとき：注釈の書き出しを直し、保存した4作品を作り直す
- `aozora-…` のクラス名、情報の名前、定義名の付け方が変わったとき：`html-output`・`match-snapshot`・段階4の書き出しに知らせる
- `corpus/` の場所か作品が変わったとき：`match-snapshot` に知らせる
- JSON の `counts` の形が変わったとき：JSON を読む道具に知らせる

## Architecture

### Existing Architecture Analysis

- `kotomaki` は、`cli.rs` に引数、`main.rs` に振り分け、コマンドごとのモジュールに処理、`output.rs` に2つの形式の出力を置く。`Outcome` が、エラーの報告の有無から終了コード 0 と 1 を決め、処理を実行できない理由は `Err(String)` で返して 2 にする。この形をそのまま使う
- 本文の読み直しと `kotomaki check` が、書き出した結果の検査になる。取り込みの中では、もう一度読み直さない（テストで確かめる）
- `writer::append_line` は、1行足すたびに全体を写す。1万行では使わず、`format_definition` の結果を改行でつなぐ

### Architecture Pattern & Boundary Map

```mermaid
graph LR
    Bytes[source bytes] --> Decode[decode]
    Decode --> Parts[parts]
    Parts --> Convert[convert]
    Scan[scan] --> Convert
    Notes[notes] --> Convert
    Tables[jis and accent tables] --> Decode
    Tables --> Scan
    Convert --> Context[context]
    Convert --> Render[render]
    Context --> Render
    Render --> Folder[folder]
    Run[import run] --> Decode
    Run --> Folder
    Run --> Output[output]
```

**Architecture Integration**:

- **選んだ形**：バイト列から作品のファイルの中身までを、入力だけで結果が決まる1つの関数 `import` にする。ファイルを読み書きするのは `run` と `folder` だけである。同じ入力から同じ結果になること（8.6、11.10）が、この形で決まる
- **置き場所**：`crates/kotomaki/src/import/` に置く。新しい crate にすると、最初の版だけ手元の PC から公開する手作業が増える。今の利用者は CLI だけである
- **外の crate**：`aozora`（crates.io）は使わない。直接の依存が9つあり、すべての注記を分類できるかも確かめていない。照合の相手にもしない。面区点の表は、出どころの違う3つの表と比べて確かめた
- **依存の向き**：`tables`（`jis`・`accent`）→ `decode` → `parts`・`notes`・`scan` → `convert` → `context` → `render` → `folder` → `mod`。右の層は左の層だけを使う
- **残す既存の形**：日本語の `//!` と1行目の説明、報告の並べ方、終了コードの意味、JSON の `version`

### Technology Stack

| Layer | Choice / Version | Role in Feature | Notes |
|-------|------------------|-----------------|-------|
| CLI | `kotomaki`、`clap` 4.6（既存） | サブコマンド `import` | 依存は足さない |
| 本文・注釈 | `kotomaki-core`、`kotomaki-rules`（既存） | 報告の型、注釈の1行の書き出し | 変えない |
| データ | 面区点の表（約 50 KB の TSV） | Shift_JIS と外字の変換 | RubyGems の `aozora2html` 3.0.1（CC0）から作り、`include_str!` で組み込む |
| テストのデータ | `corpus/`（元のファイル 約 2.2 MB、取り込んだ作品 約 0.3 MB） | 取り込みのテスト | 公開のパッケージに入れない |

## File Structure Plan

### Directory Structure

```
crates/kotomaki/src/import/
├── mod.rs          # run（コマンドの実行）、import（バイト列から作品への変換）
├── codes.rs        # import/… の種別と、報告を作る関数
├── jis.rs          # 面区点から文字を引く表
├── jisx0213.tsv    # 面区点の表のデータ
├── accent.rs       # アクセント分解の表と置き換え
├── decode.rs       # 文字コードの判別と変換、元のファイルの位置（Source）
├── parts.rs        # 冒頭の記載・記号の説明・本文・末尾の情報に分ける
├── notes.rs        # 注記の書式を読む（対応表のコード側）
├── scan.rs         # 1行を、文字とルビと注記に分ける。外字・くの字点・アクセント分解を置き換える
├── convert.rs      # 行から段落と指定を作る。範囲の対応、対象の決定、報告、数（Counts）
├── context.rs      # 前後の文字列を求める
├── render.rs       # 本文・front matter・注釈・kotomaki.toml の文字列を作る
└── folder.rs       # 出力先の確認、書き出し、失敗したときの後始末

crates/kotomaki/tests/
├── import.rs       # コマンドの引数・出力・終了コード・約束
└── corpus.rs       # 7作品の取り込みと、保存した4作品との比較（パッケージに入れない）

corpus/
├── README.md       # 作品の一覧、著作権の根拠、変えた内容、作り直し方
├── source/         # 配られたままのテキスト（*.txt、7つ）
└── imported/       # 取り込んだ作品（4つのフォルダ）

doc/言巻_青空文庫の注記の対応表.md
```

`corpus/source/` のファイル名は、配られた zip の中の名前のままとする（`wagahaiwa_nekodearu.txt`・`kokoro.txt`・`gingatetsudono_yoru.txt`・`rashomon.txt`・`sangetsuki.txt`・`chumonno_oi_ryoriten.txt`・`dogura_magura.txt`）。`corpus/imported/` のフォルダ名は、`.txt` を除いた同じ名前とする。

### Modified Files

- `crates/kotomaki/src/cli.rs` — `Command::Import(ImportArgs)`、全体の使い方の文、必須の引数がないときと値が空のときの日本語の説明
- `crates/kotomaki/src/main.rs` — `mod import;` と振り分けの1行、先頭の説明
- `crates/kotomaki/src/output.rs` — `import_json` と、数を出す行
- `crates/kotomaki/Cargo.toml` — `exclude = ["tests/corpus.rs"]`
- `crates/kotomaki/tests/cli.rs` — ヘルプの全文の定数、`import` のヘルプ
- `crates/kotomaki/tests/promises.rs` — 先頭の説明の「サブコマンドが守る約束」を、`list` と `check` の約束に直す
- `.gitattributes` — `/corpus/source/*.txt -text`
- `doc/プロジェクトの構成とCLI.md`、`doc/言巻_本文要件.md`、`README.md`、`.kiro/steering/structure.md` — 「UserDocs」を参照

## System Flows

### コマンドの流れ

```mermaid
flowchart TD
    Start[引数を読む] --> SourceExists{元のファイルがあるか}
    SourceExists -- ない --> Two[理由を出して 2]
    SourceExists -- ある --> Empty{出力先が空か ないか}
    Empty -- 中身がある --> Two
    Empty -- 空かない --> Read{開けて 文字として読めるか}
    Read -- 読めない --> One[エラーを報告して 1]
    Read -- 読める --> Convert[メモリの上で作品を作る]
    Convert --> Write{書き出せたか}
    Write -- 失敗 --> Clean[作ったものを消す] --> Two
    Write -- 成功 --> Zero[警告と数を出して 0]
```

- 読めない元のファイルでは、出力先のフォルダも作らない。
- 元のファイルがフォルダのときは、終了コード 2 にする。権限などで開けないときは、`import/unreadable-file` を報告して 1 にする（`check` の `body/unreadable-file` と同じ扱い）。

### 1行の変換

```mermaid
flowchart TD
    Line[本文の1行] --> Scan[scan 文字とルビと注記に分ける]
    Scan --> Blank{文字が残るか}
    Blank -- 空白だけで注記もない --> BlankLine[空行を1つ数える]
    Blank -- 注記だけ --> Apply[範囲の開始と終了 次の段落への指定を覚える]
    Blank -- 文字がある --> Paragraph[段落か見出しを1つ作る]
    Paragraph --> Marks[ルビと注記の対象を決め 指定にする]
```

## 変換の規則

この章の表が、対応表の文書の元になる。要件に書かれている規則はくり返さず、設計で決めたことだけを書く。

### 文字コードと位置

- UTF-8 の BOM があれば UTF-8 とする。なければ、全体が UTF-8 として読めれば UTF-8、だめなら Shift_JIS とする。
- Shift_JIS は、1バイトの ASCII と半角カタカナ、2バイトの文字（面区点の表の第1面）として読む。第2面に当たるバイト（`0xF0` 以上）と、表に文字がない区点は、読めない文字とする。NUL も読めない文字とする。
- どちらでも読めないときは、2つの読み方のうち、先まで読めたほうの、最初に読めなかったバイトの位置を示す。行と列は、そこまでを読めたほうの読み方で数える。
- 改行は、CRLF・LF・単独の CR をそれぞれ1つと数える。`offset` は、文字ごとに覚えておいた元のファイルのバイトの位置から出す。

### 冒頭と末尾

- **記号の説明**：`-` だけが10個以上続く行が2つあり、あいだに「テキスト中に現れる記号について」があるとき、2つの線とそのあいだを捨てる。冒頭の記載は1つ目の線より前、本文は2つ目の線の後ろから始まる。
- **説明がないとき**：最初の空行より前を冒頭の記載とする。それが7行以上続くか、空行がないときは、冒頭の記載がないものとする。
- **末尾**：`［＃本文終わり］` の行があればその後ろ、なければ `底本：` で始まる最初の行からファイルの終わりまでを、末尾の情報とする。
- **冒頭の記載の分け方**（空行を除いた行に、上から順に当てる）：

| 行 | 項目 |
|---|---|
| 1行目 | `title` |
| 最後の行から上へ、`訳`・`編`・`校訂`・`編訳` で終わる行が続くあいだ | `translator`（`訳` で終わる。`編訳` を含む）、`editor`（それ以外） |
| その上の1行 | `author` |
| 2行目で、ひらがな・カタカナ・漢字を含まない行が、まだ残っているとき | `original_title` |
| 残りが1行のとき | `subtitle` |
| 残りが2行以上のとき | `aozora_header` に並べ、1行につき1件 `import/unknown-header` を報告する |

- 同じ項目に2行以上が当たるときは、値を並び（YAML の配列）にする。
- 末尾の情報は `aozora_colophon` に入れる。値は、どれも文字コードと改行だけを直した元の文字列で、中の注記も書いたまま残す。

### 文字の置き換え

| 書き方 | 結果 |
|---|---|
| `※［＃…、面-区-点］`（`第3水準` などが前に付くものを含む） | 面区点の表の文字。面は 1 と 2 |
| `※［＃…、U+16進、…］` | その番号の文字。制御文字、行の区切り（U+2028・U+2029）、文字でない番号は、決まらないものとする |
| 上の2つにならない `※［＃…］` | `〓` を置き、`import/unknown-gaiji` を報告する |
| `／＼`、`／″＼` | `〳〵`（U+3033 U+3035）、`〴〵`（U+3034 U+3035） |
| `〔…〕`（中に `〔` を含まない、1行の中の組） | 中にアクセント分解の表の書き方が1つでもあれば、すべて置き換えて括弧を除く。なければ何も変えない |

- `※` の後ろが `［＃` でないときは、`※` を文字として残す。
- 面区点の表は、4つの文字だけを元のデータから変える。Shift_JIS では ASCII の文字と別にあるので、1-1-17 を U+FFE3、1-1-32 を U+FF3C、1-1-79 を U+FFE5、1-2-18 を U+FF5E にする。くの字点の `＼` は 1-1-32 である。
- **アクセント分解の表**は、青空文庫の「アクセント分解」のページの 114 の組のうち 96 を使う。使わない 18 は、`c l m n r s z`（大文字も）の後ろの `'` と、`s t`（大文字も）の後ろの `,` である。アポストロフィーと読点に見分けが付かないためである（`l'existence`、`Fu:hlen,`）。青空文庫の公開用の変換プログラムも、この18を置き換えない。元のファイルに残った書き方は、そのまま文字になる。報告はしない。
- 注記の中で引用された文字列にも、注記のある場所と同じ置き換えをしてから、本文と比べる。

### ルビの範囲

- 文字種は、置き換えた後の文字で決める。`・`、数字、句読点、`〓`（外字の `〓` を除く）は、どの文字種でもない。注記が `「` で始まる外字は、文字が決まらなくても漢字とみなす。
- `｜` のないルビの範囲は、すぐ前のルビの付いた文字か、行の頭で止める。`折角《せっかく》剥《む》いた` の `剥` のルビは、`折角` に延ばさない。
- ルビのない `｜` は、文字として残す。

### 注記の書式

`N` と `M` は、全角か半角の数字（1〜3桁）である。「語」は `［＃「…」に傍点］` のように前を引用する形、「組」は `［＃傍点］…［＃傍点終わり］`、「段」は `［＃ここから…］…［＃ここで…終わり］` を表す。

| 注記 | 形 | 指示・クラス | 定義名の種類 |
|---|---|---|---|
| ルビ | 記号 | `ruby="読み"` | `ruby` |
| 傍点 | 語・組 | `kenten` | `kenten` |
| 白ゴマ・丸・白丸・黒三角・白三角・二重丸・蛇の目・ばつ傍点 | 語・組 | `kenten` と `aozora-kenten-`＋`sesame-open`・`circle`・`circle-open`・`triangle`・`triangle-open`・`double-circle`・`fisheye`・`cross` | `kenten` |
| 傍線・二重傍線・鎖線・破線・波線 | 語・組 | `aozora-line-`＋`solid`・`double`・`chain`・`dashed`・`wavy` | `line` |
| 「の左に」「左に」の付く傍点・傍線 | 語・組 | 上に `aozora-left` を足す | 同じ |
| 縦中横 | 語・組 | `tcy` | `tcy` |
| 太字、斜体 | 語・組・段 | `aozora-bold`、`aozora-italic` | `style` |
| N段階大きな文字、N段階小さな文字 | 語・組・段 | `aozora-larger-N`、`aozora-smaller-N` | `style` |
| 上付き小文字、下付き小文字、行右小書き、行左小書き | 語・組 | `aozora-superscript`、`aozora-subscript`、`aozora-small-right`、`aozora-small-left` | `style` |
| 横組み（`横書き` も）、中央揃え、罫囲み | 語・組・段 | `aozora-horizontal`、`aozora-center`、`aozora-box` | `style` |
| N字詰め | 段 | `aozora-width-N` | `style` |
| N字下げ | 行・段 | `aozora-indent-N` | `indent` |
| N字下げ、折り返してM字下げ | 段 | `aozora-indent-N-M`（`改行天付き` は N を 0 とする） | `indent` |
| 地付き、地からN字上げ | 行・行の途中・段 | `aozora-bottom-0`、`aozora-bottom-N` | `bottom` |
| 改丁、改ページ、改見開き、改段 | 行 | `aozora-break-`＋`leaf`・`page`・`spread`・`column` | `break` |
| ページの左右中央 | 行 | `aozora-page-middle` | `break` |
| 大見出し、中見出し、小見出し | 語・組・段 | 本文の `#`・`##`・`###` | − |
| 外字、アクセント分解、くの字点 | − | 本文の文字 | − |
| `［＃本文終わり］` | 行 | 本文の終わり | − |
| 底本との違い、ママ | 語・ルビの・その他 | 情報 `aozora_remark` | `remark` |
| 同行見出し、窓見出し、左のルビ、注記付き、割り注、割り注の中の改行、返り点、訓点送り仮名、画像、キャプション | すべて | 変換しない。情報 `aozora_note` | `note` |

- 底本との違いとママは、ほかの書式に当てはまらない注記のうち、引用の外に `底本` を含むもの、`はママ` で終わるもの、`「ママ」の注記` で終わるものである。`［＃「ママ」に傍点］` は傍点として読む。
- 上のどれにも当てはまらない注記は、書式を読めない注記として `aozora_note` に残す。

### 対象の決め方

- **語**：注記より前の、同じ行の文字から、注記に最も近い一致を探す。
- **組**：開始と終了のあいだの文字を、段落ごとに分けて対象にする。文字が1つもなければ、対象が決まらないものとする。段の開始と終了が同じ行にあり、開始の注記の前か終了の注記の後ろに文字があるときも、組として扱う（`詩［＃ここから横組み］…［＃ここで横組み終わり］を`）。
- **段**：開始の注記の行の次（同じ行に文字があり、注記がその前にあれば、その行）から、終了の注記の行の前まで（同じ行の、終了の注記の前に文字があれば、その行まで）の段落と見出しを対象にし、段落の全体に付ける。文字の全文を引用に書かずに済む。
- **行**：注記より前に文字がなければその行の段落、注記だけの行の改丁の類は、次の段落か見出しに付ける。改丁の類は、前に文字があれば次の段落か見出しに付ける。N字下げは、注記だけの行か、前に文字があるときは、対象が決まらないものとする。地付きと字上げは、前に文字があれば、注記の後ろから行の終わりまでの文字に付ける。
- **範囲の対応**：開いている範囲を1つの列で持つ。終了の注記は、対応の鍵が同じで、最後に開いたものと対応させる。鍵は、形（組か段）と「注記の書式」の表の指定で、定義名の種類は使わない。傍点・傍線の種類、左かどうか、太字と斜体、大きな文字と小さな文字、見出しのレベルは、別の鍵にする。N と M は終了の注記に書かれないので、鍵に入れない。折り返しのある字下げとない字下げは、同じ鍵にする。`［＃太字］甲［＃斜体終わり］` は対応せず、どちらも `import/unpaired-note` になる。段の字下げが始まると、開いている字下げをその手前で閉じる。閉じたときに初めて指定を作るので、終わりのない範囲は指定を作らない。
- **1つの注記に並ぶ指定**：`、` で分けてそれぞれを読む（`折り返して` は、前の字下げと1つに読む）。終了の注記は、先頭の指定の鍵で対応させる（`［＃ここから４字下げ、横書き、中央揃え、罫囲み］` は `［＃ここで字下げ終わり］` で閉じる）。
- **1行だけの字下げと段の字下げ**：段の字下げの中で、行に付く字下げがあるときは、その段落には行のほうだけを付ける。段の字下げは、次の段落から続く。地付きと字上げも同じにする。
- **見出し**：引用した文字列と行の文字を、前後の空白を除いて比べる。同じなら見出しにする。本文の行の文字は、空白も残す。同じでなければ、対象が決まらないものとする。
- **1つの注記から作る定義**：対象の段落ごとに1つにする。クラスは1つの `class` にまとめ、定義名の種類は先頭の指定で決める。
- **情報の付け先**：要件 9 の 3 の順に決める。文字が決まらない外字では `〓` に、ルビについての注記では、同じ行の前にある最も近いルビの付いた文字に付ける。本文に文字が1つもないときだけ、付けられないので報告だけにする。同じ範囲に付く同じ名前の情報は、元の順につないで1つの定義にする（`噛［＃（テ）］［＃二］` は `aozora_note="［＃（テ）］［＃二］"`）。数は、つなぐ前の注記ごとに数える。
- 空白だけの行は、半角の空白とタブだけの行も含めて、空行とする。注記を除くと空白だけになる行は、注記だけの行とする。

### 書き出すもの

- **`kotomaki.toml`**：`[body]` と `reading = "novel"` の2行。
- **`010_本文.md`**：front matter、本文の順。本文は、ASCII の記号をすべて `\` 付きで書き、行の頭と末尾の半角の空白・タブ・U+000B・U+000C・U+FEFF を文字参照（`&#32;` など）で書く。見出しは、`#` と空白の後ろを行の頭とみなす。
- **front matter の値**：ふつうは `"…"` で書く。改行を含む値は、読みやすいように `|2-`・`|2`・`|2+` のブロックで書く。ただし、改行だけの値と、改行以外の制御文字・U+2028・U+2029・U+FEFF を含む値は `"…"` で書く。
- **`_kotomaki.rules`**：定義を、対象の開始の位置（段落、文字の順）で並べる。同じ位置では、元のファイルで注記が現れる順とする。
- **定義名**：`aozora.<種類>.<番号>`。番号は、種類をまたいで1から付け、4桁か、最後の番号の桁数の大きいほうにそろえる。段落の全体に付くクラスは、範囲を選ぶ `aozora.indent.0003.at` と、クラスを付ける `aozora.indent.0003` の2行にする。

```text
aozora.indent.0001.at : <"" "一" "、午后の"> :
aozora.indent.0001 : body.block has=aozora.indent.0001.at : class="aozora-indent-3"
aozora.ruby.0002 : <"一、" "午后" "の授"> : ruby="ごご"
```

- `.at` は、段落の最初の1文字を引用する。

### 前後の文字列

- 段落と見出しの文字を改行1つでつないだものを、検索の対象にする。
- 引用した文字列が現れる位置をすべて候補とし、後ろに1文字、前に1文字、と交互に延ばして、延ばした文字が違う候補を除く。候補が1つになったら終える。片側が本文の端に着いたら、もう片側だけを延ばす。
- 最初の候補は、文字ごとの位置の表から引く。本文を検索し直さないので、最適化しなくても速い（「Performance & Scalability」）。作品の全体まで延ばせば必ず1か所になるので、失敗はない。

## Requirements Traceability

| Requirement | Summary | Components | Interfaces | Flows |
|-------------|---------|------------|------------|-------|
| 1.1, 1.2, 1.3, 1.5 | 注記一覧の全要素と、層・書き方・変換の有無・理由・出典 | MappingDoc | 「注記の書式」の表 | − |
| 1.4 | クラスと情報の名前 | MappingDoc、Notes | 「注記の書式」の表 | − |
| 1.6 | 対応表のとおりに変換する | Notes、Convert | `parse_note` | 1行の変換 |
| 2.1, 2.2, 2.4, 2.9 | 文字コードの判別、改行、`〜` と `−` | Decode、Tables | `decode`、`jis::lookup` | コマンドの流れ |
| 2.3 | 読めなかった位置 | Decode、ImportCommand | `Undecodable` | コマンドの流れ |
| 2.5, 2.6, 2.7, 2.8 | 記号の説明、末尾の情報、本文の終わり、見つからないものの警告 | Parts | `split` | − |
| 3.1, 3.3, 3.7, 3.8 | 記号のない本文、読み直しの一致、属性を書かない | Render | `body` | − |
| 3.2, 3.4, 3.5, 3.6 | 1行1段落、行の頭の空白、空行 | Convert、Render | `Paragraph` | 1行の変換 |
| 4.1, 4.2, 4.3, 4.4, 4.5, 4.6 | ルビの範囲、読み、付けられないルビ | Scan、Convert | 「ルビの範囲」 | 1行の変換 |
| 4.7 | 左のルビ | Notes、Convert | 「注記の書式」 | − |
| 5.1, 5.2, 5.3 | 見出し | Notes、Convert | `Paragraph::level` | 1行の変換 |
| 5.4, 5.5, 5.6, 5.7 | 字下げ、地付き、字上げ | Notes、Convert | 「対象の決め方」 | 1行の変換 |
| 5.8, 5.9 | 改丁の類、左右中央 | Notes、Convert | 「対象の決め方」 | 1行の変換 |
| 5.10 | 対応しない開始と終了 | Convert | 「範囲の対応」 | − |
| 6.1, 6.2, 6.3, 6.4, 6.5, 6.6 | 傍点、傍線、左、縦中横、そのほかのクラス | Notes | 「注記の書式」 | − |
| 6.7, 6.8, 6.9 | 前を引用する形、囲む形、見つからない引用 | Convert | 「対象の決め方」 | − |
| 6.10, 6.11 | 重なる指定、入れ子 | Convert | `Mark` を重ねて持つ | − |
| 7.1, 7.2, 7.3, 7.6, 7.7 | 外字、`〓`、くの字点、組み込みの表 | Tables、Scan | 「文字の置き換え」 | − |
| 7.4, 7.5 | アクセント分解 | Tables、Scan | `accent::compose` | − |
| 7.8 | 表の入手先と条件 | MappingDoc | 「Tables」 | − |
| 8.1, 8.4, 8.5, 8.8 | 1行の定義、順、名前、正規化 | Render | `rules`、`format_definition` | − |
| 8.2, 8.3 | 1か所に決まる前後の文字列 | Context | `Contexts::quote` | − |
| 8.6 | 同じ入力から同じ結果 | ImportCommand | `import` | − |
| 8.7 | `check` で `rules` の報告が出ない | Render | `format_definition` | − |
| 9.1, 9.2 | 警告、位置、理由 | Codes、Convert | 「報告の種別」 | − |
| 9.3, 9.4, 9.5, 9.6 | 情報としての保存、底本との違い、文章を残す | Notes、Convert | `aozora_note`・`aozora_remark` | − |
| 9.7 | 閉じていない `［＃` と `《` | Scan | `import/unclosed-mark` | − |
| 9.8 | 3つの数 | Convert、ImportCommand | `Counts` | − |
| 9.9 | 1つの注記に並ぶ指定 | Notes | `parse_note` | − |
| 10.1, 10.2, 10.3, 10.4, 10.5 | 冒頭と末尾の front matter | Parts、Render | `FrontMatter` | − |
| 11.1, 11.2, 11.6, 11.10, 11.11 | 3つのファイル、そのまま検査できる、元のファイルを変えない、OS で同じ、CSS を書かない | ImportCommand、Folder、Render | `import`、`write_new` | コマンドの流れ |
| 11.3, 11.4, 11.5 | 空でない出力先、フォルダの作成、後始末 | Folder | `prepare`、`write_new` | コマンドの流れ |
| 11.7, 11.8, 11.9 | 2つの形式、区分 `import`、終了コード | ImportCommand、Codes | `ImportOutput` | コマンドの流れ |
| 12.1, 12.2, 12.5, 12.6 | 作品の選定と一覧 | Corpus | `corpus/README.md` | − |
| 12.3, 12.4 | 元のバイト列、取り込んだ作品 | Corpus | `.gitattributes`、`corpus/imported/` | − |
| 12.7, 12.8 | 取り込み直しと1か所の確認 | CorpusTest | `tests/corpus.rs` | − |
| 12.9 | パッケージに入れない | Corpus、CorpusTest | リポジトリの直下、`exclude` | − |
| 13.1, 13.2, 13.3, 13.4 | 使い方、既存の説明の修正、対応表への道、配るときの注意 | UserDocs | − | − |

## Components and Interfaces

| Component | Domain/Layer | Intent | Req Coverage | Key Dependencies (P0/P1) | Contracts |
|-----------|--------------|--------|--------------|--------------------------|-----------|
| ImportCommand（`mod.rs`・`cli.rs`・`output.rs`） | コマンド | 実行、出力、終了コード | 8.6, 9.8, 11.1, 11.2, 11.6〜11.11 | すべての部品 (P0) | Service, API |
| Codes（`codes.rs`） | 変換 | 種別と報告 | 9.1, 9.2, 11.8 | core report (P0) | Service |
| Tables（`jis.rs`・`accent.rs`） | データ | 文字の表 | 2.9, 7.1, 7.4, 7.7 | − | Service |
| Decode（`decode.rs`） | 読み取り | バイト列から文字と位置へ | 2.1〜2.4, 2.9 | Tables (P0) | Service |
| Parts（`parts.rs`） | 読み取り | 冒頭・本文・末尾に分ける | 2.5〜2.8, 10 | Decode (P0) | Service |
| Notes（`notes.rs`） | 読み取り | 注記の書式を読む | 1.6, 5, 6, 9.4, 9.9 | − | Service |
| Scan（`scan.rs`） | 読み取り | 1行を文字・ルビ・注記に分ける | 4, 7, 9.7 | Tables, Notes (P0) | Service |
| Convert（`convert.rs`） | 変換 | 段落・指定・報告・数を作る | 3〜6, 9 | Scan, Notes, Codes (P0) | Service |
| Context（`context.rs`） | 変換 | 前後の文字列 | 8.2, 8.3 | − | Service |
| Render（`render.rs`） | 書き出し | 4種類の文字列を作る | 3, 8, 10.5 | Context, rules writer (P0) | Service |
| Folder（`folder.rs`） | 書き出し | 出力先の確認と書き込み | 11.3〜11.6 | − | Service |
| Corpus・CorpusTest | テスト | 作品と、その確認 | 12 | ImportCommand (P0) | − |
| MappingDoc・UserDocs | doc | 対応表と使い方 | 1, 7.8, 13 | Notes (P1) | − |

型と関数は、どれも crate の中だけで使う（`pub(crate)` か `pub(super)`）。

### コマンド

#### ImportCommand

| Field | Detail |
|-------|--------|
| Intent | 元のファイルを読み、作品を書き出し、報告と数を出す |
| Requirements | 8.6, 9.8, 11.1, 11.2, 11.6, 11.7, 11.8, 11.9, 11.10, 11.11 |

**Contracts**: Service [x] / API [x]

書き方は `kotomaki import <元のファイル> <出力先> [--format <形式>]` とする。2つの引数は、どちらも省けない。

##### Service Interface

```rust
pub(crate) fn run(args: &ImportArgs) -> Result<Outcome, String>;

/// `name` は報告に出すファイル名。環境を読まない。
fn import(name: &str, bytes: &[u8]) -> Imported;

struct Imported {
    /// 書き出すファイルの名前と中身。文字として読めなければ `None`。
    files: Option<[(&'static str, String); 3]>,
    reports: Vec<Report>,
    counts: Counts,
}

// convert.rs に置く
#[derive(Default, Serialize)]
pub(crate) struct Counts { converted: usize, kept_as_info: usize, reported_only: usize }
```

- 事後条件：本文にあるルビと注記の数は、`Counts` の3つの和に等しい。`《…》` と `［＃…］` をそれぞれ1つと数え、組と段の開始と終了も1つずつ数える。注記の中の注記と、冒頭・記号の説明・末尾の情報の中の注記は数えない
- 分け方：指示・クラス・見出し・文字になったものは `converted`、`aozora_note` か `aozora_remark` に残したものは `kept_as_info`（警告の有無によらない）、情報にも残せなかったものは `reported_only`。文字が決まらない外字は `kept_as_info`、閉じていない `［＃` と `《` は `reported_only` とする

##### API Contract

| 形式 | 標準出力 |
|---|---|
| `text` | 報告（`reports_text`）、`変換 N 件、情報として残した注記 N 件、報告だけの注記 N 件`、`エラー N 件、警告 N 件` |
| `json` | `{ "version": 1, "counts": { "converted", "kept_as_info", "reported_only" }, "reports": [ … ] }` |

- `reports` の要素は `check` と同じ `Report` である。`path` は元のファイルのファイル名だけとする
- 元のファイルを読めないときも、`counts` は 0 で出す

### 読み取り

#### Tables

| Field | Detail |
|-------|--------|
| Intent | 面区点とアクセント分解の文字を引く |
| Requirements | 2.9, 7.1, 7.4, 7.7, 7.8 |

```rust
/// 面・区・点はどれも 1 から数える。文字は1つか2つの符号からなる。
fn lookup(plane: usize, row: usize, cell: usize) -> Option<&'static str>;   // jis.rs
/// 先頭がアクセント分解の書き方なら、置き換える文字と、読んだ文字の数を返す。
fn compose(chars: &[char]) -> Option<(char, usize)>;                         // accent.rs
```

- `jisx0213.tsv` は 188 行（2面 × 94区）で、1行に94の文字をタブで区切って並べる。文字のない点は空にする
- 入手先は、RubyGems の `aozora2html` 3.0.1（SHA-256 `4dc1106f2e911ad096f061bc8c3214079e4b5280d2bcfded5fde417d6dceb841`）の `yml/jis2ucs.yml` である。パッケージに CC0 1.0 の全文があり、表の README にも CC0 と書いてある。対応表の文書に、入手先・版・条件・変えた4文字を書く。変換は1回だけなので、変換のスクリプトは置かない
- アクセント分解の表は、同じパッケージの `yml/accent_table.yml` の 70（ページにない `!@` と `?@` を除く）と、青空文庫のページにだけある 26 の組からなる

#### Decode

| Field | Detail |
|-------|--------|
| Intent | バイト列を、元の位置の付いた文字の列にする |
| Requirements | 2.1, 2.2, 2.3, 2.4, 2.9 |

```rust
struct Source { chars: Vec<char>, offsets: Vec<usize> }   // offsets は chars より1つ多い
struct Undecodable { at: Position }
fn decode(bytes: &[u8]) -> Result<Source, Undecodable>;
impl Source {
    fn lines(&self) -> &[Range<usize>];                    // 改行を含まない、文字の番号の範囲
    fn range(&self, chars: Range<usize>) -> TextRange;
}
```

- 不変条件：BOM は `chars` に入れず、`offsets` には数える

#### Parts

| Field | Detail |
|-------|--------|
| Intent | 冒頭の記載・本文・末尾の情報に分け、冒頭を項目にする |
| Requirements | 2.5, 2.6, 2.7, 2.8, 10.1, 10.2, 10.3, 10.4 |

```rust
struct Parts { front: FrontMatter, body: Range<usize> /* 行の番号 */, reports: Vec<Report> }
struct FrontMatter { entries: Vec<(&'static str, Vec<String>)> }   // 書き出す順
```

- 見つからない表題・著者・末尾の情報は、`import/missing-title`・`import/missing-author`・`import/missing-colophon` を範囲なしで報告する

#### Notes

| Field | Detail |
|-------|--------|
| Intent | 注記の中の文字列を、対応表の分類に読み替える |
| Requirements | 1.4, 1.6, 4.7, 5.1〜5.8, 6.1〜6.6, 9.4, 9.9 |

```rust
fn parse_note(text: &str) -> Note;   // `［＃` と `］` のあいだ

enum Note {
    Apply { form: Form, styles: Vec<Style> },   // 指定。2つ以上並ぶことがある
    Heading { form: Form, level: u8 },
    Close { block: bool, key: PairKey },        // 終了の注記。値（N・M）を持たない
    EndOfBody,
    Remark { target: Option<Target> },          // 底本との違い、ママ
    Unsupported { target: Option<Target>, reason: &'static str },
    Unknown,
}
enum Form { Quoted(String), Open, OpenBlock, Line }
enum Target { Quoted(String), Ruby }
```

- `Style` は「注記の書式」の表の行を値に持ち、種類（`kind`）と、`ContentItem` の並びを返す。範囲の対応には、`Style` と見出しのレベルから求める `PairKey`（「対象の決め方」の「範囲の対応」）を使い、`kind` は使わない
- 注記の文字列だけで決まり、本文と位置を知らない。表の行ごとに単体テストを書く

#### Scan

| Field | Detail |
|-------|--------|
| Intent | 1行を、置き換えた文字と、ルビと注記の出現に分ける |
| Requirements | 4.3, 4.5, 7.1〜7.6, 9.7 |

```rust
/// `accent` は、アクセント分解の括弧の中とみなして読むか（括弧の中の注記が引用した文字列に使う）。
fn scan(line: &[char], accent: bool) -> Line;

struct Line { cells: Vec<Cell>, events: Vec<Event> }
struct Cell { c: char, class: CharClass }                 // 文字種。漢字の外字をここで決める
struct Event { at: usize /* 前にある cells の数 */, source: Range<usize> /* 行の中の文字の番号 */, in_accent: bool, in_reading: bool /* ルビの読みの中 */, kind: EventKind }
enum EventKind {
    Bar, Ruby { reading: String }, AccentGroup { from: usize },
    Note(Note), Gaiji { known: bool }, Unclosed,
}
```

- 注記の終わりは、`［` と `］` の数を数えて決める
- 閉じていない `［＃` か `《` があれば、そこから行の終わりまでを文字にして、`Unclosed` を1つ置く
- 引用した文字列も同じ関数で読み、`cells` の文字だけを使う

### 変換と書き出し

#### Convert

| Field | Detail |
|-------|--------|
| Intent | 行を順に読み、段落・指定・報告・数を作る |
| Requirements | 3.2, 3.4, 3.5, 3.6, 4.1, 4.2, 4.4, 4.6, 4.7, 5, 6, 9.1〜9.6, 9.8 |

**Contracts**: Service [x] / State [x]

```rust
struct Work { paragraphs: Vec<Paragraph>, marks: Vec<Mark>, reports: Vec<Report>, counts: Counts }
struct Paragraph { level: u8 /* 0 は段落 */, text: String, blanks_before: usize }
struct Mark { source: usize /* 注記の始まりの、元のファイルでの文字の番号 */, paragraph: usize, chars: Range<usize>, whole: bool, kind: &'static str, items: Vec<ContentItem> }
```

##### State Management

- 行をまたいで持つのは、開いている範囲の列、次の段落を待つ指定と情報、たまった空行の数だけである
- 最後まで残った範囲は `import/unpaired-note` にし、待っている指定は `import/no-target` にして、直前の段落に情報を残す
- すべてのイベントを1回だけ `Counts` に数える。数える所は、イベントを処理する関数の1か所にまとめる

#### Context

| Field | Detail |
|-------|--------|
| Intent | 対象の文字が本文の1か所に決まる、前後の文字列を求める |
| Requirements | 8.2, 8.3 |

```rust
struct Contexts { chars: Vec<char>, starts: HashMap<char, Vec<usize>> }
impl Contexts {
    fn new(text: &str) -> Self;
    fn quote(&self, exact: Range<usize>) -> Atom;   // exact は空でない
}
```

- 事後条件：つないだ文字列は、重なりも数えて、本文に1か所だけ現れる
- `HashMap` は引くだけで、順に取り出さない。結果は、表の並びによらない

#### Render

| Field | Detail |
|-------|--------|
| Intent | 作品の3つのファイルの中身を作る |
| Requirements | 3.1, 3.3, 3.7, 3.8, 8.1, 8.4, 8.5, 8.7, 8.8, 10.1, 10.2, 10.5, 11.1, 11.11 |

- `body(&FrontMatter, &[Paragraph]) -> String` と `rules(&[Paragraph], &[Mark]) -> String` を持つ
- `format_definition` が断るのは、対象が空のときと、読みが空か `|` を含むときである。どちらも `Convert` が先に報告に回すので、ここで断られたら変換の誤りである。`expect` で止める
- 本文が空の作品では、`_kotomaki.rules` を空のファイルにする

#### Folder

| Field | Detail |
|-------|--------|
| Intent | 空の出力先にだけ書き、失敗したら作ったものを消す |
| Requirements | 11.3, 11.4, 11.5, 11.6 |

```rust
/// 中身があれば理由を返す。ないフォルダは、空と同じに扱う。何も作らない。
fn prepare(folder: &Path) -> Result<(), String>;
/// フォルダを作り、渡された順に書く。
fn write_new(folder: &Path, files: &[(&str, String)]) -> Result<(), String>;
```

- ファイルは `create_new` で作る。確認の後にほかのプログラムが作ったファイルも、上書きしない
- `kotomaki.toml` を最後に書く。途中で強制終了されても、`kotomaki.toml` のないフォルダが残るだけで、言巻の作品にならない
- 失敗したら、自分が作ったファイルを消す。出力先のフォルダを自分が作ったときは、フォルダも消す。消せなかったときは、理由の文に残ったパスを足す
- 隣に作ってから名前を変える方法は使わない。空のフォルダがすでにあるときの動きが、Linux と Windows で違うためである。Windows での動きは、GitHub Actions の `test-windows` で確かめる

### コーパスと文書

#### Corpus

- `corpus/README.md` の一覧に、作品ごとに、作品名、著者、没年、図書カードの URL、元のファイルの名前、zip の URL、取得日、著作権が切れていると判断した根拠、確かめた日を書く
- 根拠は、著者の没年と、青空文庫の公開の一覧（`list_person_all_extended_utf8.zip`）の「作品著作権フラグ」「人物著作権フラグ」が「なし」であることの2つとする。7作品の著者（夏目漱石 1916、芥川龍之介 1927、宮沢賢治 1933、夢野久作 1936、中島敦 1942）は、どれもこの条件を満たす。翻訳された作品は含まない
- 判断は日本の著作権法による。ほかの国での扱いは、一覧に「確かめていない」と書く
- 変えた内容（文字コードの変換、本文と注釈への分割、記号の説明の削除）と、作り直すコマンドも書く。作り直しは、`corpus/imported/<名前>` を消してから `cargo run -p kotomaki -- import` を実行する

#### CorpusTest

- `tests/corpus.rs` は、実行ファイルを呼んで7作品を一時フォルダに取り込む。保存した4作品とは、3つのファイルをバイト単位で比べる
- 1か所の確認は、取り込みの処理を使わずに書く。書き出したファイルを `read_file` と `parse_file` で読み、論理テキストを改行でつないで、引用と前後の文字列を検索する
- `Cargo.toml` の `exclude` で、公開のパッケージから外す。コーパスはパッケージの外にあるので、パッケージの中では動かないためである

#### MappingDoc

- 表の1行を、注記一覧の1つの要素にする。傍点のように種類だけが違うものも、1行ずつ書く。列は、要素、書式、層、結果、変換、変換しない理由とする
- 注記一覧の URL、更新日（2022年1月1日）、CC BY 4.0、面区点の表の入手先と条件、アクセント分解で使わない18の組と理由を書く

#### UserDocs

- `doc/プロジェクトの構成とCLI.md`：`import` の節（例、書き出されるファイル、出力、終了コード）、区分 `import` の種別の表を足す。冒頭のコマンドの説明、「どのコマンドも、原稿のファイルを作らず、書き換えない」、終了コードの表、標準出力の表、`offset` の説明、JSON の項目の表、「種別の区分は…3つである」を直す。作品を配るときに末尾の情報を残すことと、著作権は利用者が確かめることを書く
- `doc/言巻_本文要件.md`：「成果物」の対応表の行から、対応表の文書にリンクする
- `README.md`：コマンドの説明に `import` を足す
- `.kiro/steering/structure.md`：`kotomaki` の役割に取り込みを、リポジトリの構成に `corpus/` を足し、「青空文庫形式の変換などを別の crate にするか」の文を直す

## Data Models

### 報告の種別

| 種別 | 重さ | 意味 |
|---|---|---|
| `import/undecodable` | エラー | UTF-8 としても Shift_JIS としても読めない |
| `import/unreadable-file` | エラー | 元のファイルを開けない |
| `import/missing-title`・`import/missing-author`・`import/missing-colophon` | 警告 | 表題・著者・末尾の情報が見つからない |
| `import/unknown-header` | 警告 | 冒頭の記載の項目が決まらない |
| `import/unsupported-note` | 警告 | 対応表で変換しないと定めた注記（2行以上の見出しを含む） |
| `import/unknown-note` | 警告 | 書式を読めない注記 |
| `import/no-target` | 警告 | 対象を決められない注記 |
| `import/unpaired-note` | 警告 | 開始と終了が対応しない注記 |
| `import/unknown-gaiji` | 警告 | 文字が決まらない外字 |
| `import/ruby` | 警告 | 付けられないルビ（読みが空、`\|` を含む、付ける文字がない、前が記号か数字） |
| `import/unclosed-mark` | 警告 | 閉じていない `［＃` か `《` |

- 注記とルビの報告は、説明の文に元の書き方と理由を入れる（例：`注記［＃割り注］は変換できません。割り注に当たる注釈がありません。元の書き方は、情報 aozora_note として残しました`）。元の書き方は `data.note` にも入れる
- 位置の範囲は、注記かルビの全体（`［＃` から `］`、`《` から `》`）とする

### front matter の項目

`title`、`original_title`、`subtitle`、`author`、`editor`、`translator`、`aozora_header`、`aozora_colophon` の順に書く。値のない項目は書かない。

## Error Handling

### Error Strategy

- **注記とルビの誤り**：警告を1件出し、残りの取り込みを続ける。文章は落とさない
- **読めない元のファイル**：エラーを1件出し、何も書き出さない（終了コード 1）
- **引数、ない元のファイル、中身のある出力先、書き出しの失敗**：標準エラー出力に理由だけを出す（終了コード 2）
- 元のファイルが何であっても、変換は `panic` しない。`Render` の `expect` に届かないことを、乱数の入力のテストで確かめる

### Monitoring

ログは持たない。結果は、報告と `counts` で分かる。

## Testing Strategy

### Unit Tests（`crates/kotomaki/src/import/`）

- `jis`：表の行と点の数、第1面と第2面の文字、2つの符号の文字（1-4-87）、変えた4文字、`0x8160`・`0x817C` が U+301C・U+2212 になること（2.9、7.1）
- `decode`：同じ文章の UTF-8（BOM あり・なし）と Shift_JIS、CRLF と LF が同じ結果になること、Shift_JIS での `offset`、読めないバイトの位置（2.1〜2.4、9.2）
- `parts`：記号の説明のあり・なし、`［＃本文終わり］`、2・3・4・5行の冒頭、著者のない翻訳、7行以上の冒頭（2.5〜2.8、10.1、10.4）
- `notes`：「注記の書式」の表の全行について、注記から指示とクラスを確かめる。`［＃「ママ」に傍点］`、並んだ指定のうち1つが読めない注記も入れる（1.6、5、6、9.4、9.9）
- `scan`：`〔e'tiquette〕`、`〔La pense'e doit remplir toute l'existence.〕` の `l'` が残ること、`〔本全集第一巻所収〕` が変わらないこと、入れ子の `〔〕`、くの字点、閉じていない `［＃` と `《`（7.4〜7.6、9.7）
- `convert`：隣り合うルビ（`折角《せっかく》剥《む》`）、アクセント分解のルビ、記号の後ろのルビ、字下げの切り替え、段の中の1行の字下げ、罫囲みの入れ子、行の途中の字上げ、終わりのない範囲、`［＃太字］甲［＃斜体終わり］` が対応しないこと、2つの範囲が交差しても正しく閉じること、注記だけの行の情報の付け先、同じ文字に付く2つの情報（`噛［＃（テ）］［＃二］`）、1行の中で閉じる段の注記、改丁の後ろに段落がないとき（4、5、6、9.3）
- `context`：重なって現れる文字列（`ああああ`）、同じ文の段落が並ぶときに隣の段落まで延びること、本文の端で片側だけが延びること（8.2、8.3）
- `render`：記号・空白・改行・制御文字を混ぜた乱数の本文を `read_file` で読み直し、文字が一致して `lint_file` の報告がないこと。front matter の値も同じように確かめる（3.3、3.8、10.5）
- `import`：記号と注記の断片をつないだ乱数の入力で `panic` せず、数の和がルビと注記の数に等しく、注釈の読み直しに誤りがないこと（8.7、9.8）
- `folder`：2つ目のファイルを書けないとき（ないフォルダの下の名前を渡す）、自分が作ったものだけが消えること（11.5）

### Integration Tests

- `tests/import.rs`：取り込んだ作品で `list` と `check` が 0 で終わり、報告がないこと（11.2、3.8、8.7）
- `tests/import.rs`：出力先がない・空・ファイルがある・ファイルである場合の終了コードと、中身が変わらないこと（11.3、11.4）
- `tests/import.rs`：ない元のファイルは 2、読めないバイト列は 1 で出力先を作らないこと、警告だけなら 0（2.3、11.9）
- `tests/import.rs`：`text` と `json` の出力の全文、`path` がファイル名だけであること、`counts`（9.2、9.8、11.7）
- `tests/import.rs`：元のファイルのバイト列と更新日時が変わらないこと、言語の環境変数を変えた2回の結果が同じこと（8.6、11.6）

### E2E Tests

- `tests/corpus.rs`：CorpusTest のとおり（12.4、12.7、12.8）。元のファイルに CRLF が残っていることも確かめ、git の改行の変換を見つける（12.3）
- `cargo package -p kotomaki --list` に `corpus` を含む名前がないことを、実装のときに確かめる（12.9）

## Performance & Scalability

試作を、最適化しないビルドで動かした。

| 対象 | 時間 |
|---|---|
| 9作品（コーパスの7作品と、『ごん狐』『走れメロス』）の取り込み。主な注記だけを変換し、Shift_JIS の変換を含まない | 2.0 秒 |
| うち『吾輩は猫である』の前後の文字列（9579 か所） | 0.9 秒 |
| 7作品の、書き出した指定が1か所に決まることの確認 | 2.1 秒 |

前の試作では、延ばすたびに本文を検索し直していたので、同じ9作品に 138 秒かかった。候補を減らす方法に変えても、結果はバイト単位で同じだった。`Cargo.toml` の `[profile]` は変えなくてよい。

## Open Questions / Risks

未決の項目はない。2026-12-31 の設計ディスカッションで、次の9件を決めた。

1. **コーパス**：『走れメロス』を『注文の多い料理店』に替える。米国では、太宰治（1948 年没）の著作権が残っている可能性がある。条文や専門家では確かめていない
2. **同じ範囲に付く情報**：1つの定義につなぐ。`rule-effects` が衝突を検査するようになっても、報告が出ない
3. **アクセント分解で使わない18の組**：置き換えず、報告もしない。対応表と利用者向けの文書に、制限として書く
4. **くの字点**：2文字の `〳〵`・`〴〵` にする
5. **コマンド名と本文のファイル名**：`kotomaki import` と `010_本文.md`
6. **クラス・情報・front matter の項目の名前**：この文書の表のとおり
7. **数の分け方**：警告を出して情報に残した注記も `kept_as_info` に数える。冒頭・記号の説明・末尾の情報の中の注記は数えない
8. **書き方の揺れ**：半角の空白だけの行は空行とする。見出しは前後の空白を除いて比べる。段の字下げの中の1行の字下げは、その行だけに効かせる。1行の中で閉じる段の注記は、囲まれた文字に付ける。定義は、対象の位置の順に並べる
9. **段のクラスの付け先**：段落の全体に付け、2行の定義で書く

そのほかの危険：Windows での `folder` の動きは、クラウドで確かめられない。実装した後、`crates-io.yml` を `publish` なしで動かして `test-windows` で確かめる。
