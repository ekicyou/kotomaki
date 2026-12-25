# Requirements Document

## Project Description (Input)
- **困っている人**：複数のファイルとフォルダに分けて原稿を書く人と、その原稿を読む機能（注釈の評価、HTML の出力、リンター、エディタ）を作る開発者。
- **現状**：ファイルの並べ方、注釈とスタイルの継承の規則は要件文書にあるが、実装と CLI はない。どのファイルをどの順に読み、どの注釈とスタイルを効かせるかを1か所で決めないと、CLI・リンター・エディタで結果が食い違う。
- **変えること**：フォルダを指定すると、本文のファイルの並びと、ファイルごとに効く `_kotomaki.rules`・`_kotomaki.css` の列が、どの環境でも同じ順で得られるようにする。その一覧を CLI で表示できるようにし、後の spec が使う CLI の土台と報告の形式を決める。

詳細は [brief.md](./brief.md) にある。

## Introduction
この spec は、言巻のプロジェクト（原稿のフォルダ）を読むときの、ファイルの探し方と順番を定める。あわせて、すべてのリンターが使う報告の形式と、`kotomaki` コマンドの共通の動作を定める。

元になる要件は、`doc/言巻_本文要件.md` の「本文のファイルの並べ方」「検証（リンター）」、`doc/言巻_注釈ルール要件.md` の「注釈ファイルの構成と重ね方」、`doc/言巻_スタイル要件.md` の「CSS の書き方」、`doc/言巻_要件定義.md` の「開発と動作の環境」「検証（リンター）」である。

`kotomaki` は CLI の名前とし、コマンド名と crate 名の両方に使う。GUI のエディタは製品名を「言巻」とし、別の crate に作る（2026-12-25 開発者が決定）。この spec はエディタを扱わない。

これらの文書と brief だけでは決まらない点は、仮の案で書き、`【仮定N】` を付けた。N は末尾の「未決事項」の番号である。

### 用語
| 語 | 意味 |
|---|---|
| 根 | `kotomaki.toml` があるフォルダ |
| 本文のファイル | 要件2の規則で本文に含まれるファイル |
| 継承の列 | 1つの本文のファイルに効く `_kotomaki.rules` または `_kotomaki.css` を、根に近い順に並べたもの。最後に出力の設定の層が加わることがある |
| 出力の設定 | 判型などの出力の種類ごとに名前を付け、最後に重ねる注釈と CSS を決める設定 |
| 報告 | リンターなどが見つけた問題の1件 |

## Boundary Context
- **In scope**：
  - `kotomaki.toml` による根の判定と、出力の設定の読み込み
  - 本文のファイルの列挙と順番
  - `_kotomaki.rules` と `_kotomaki.css` の継承の列と、出力の設定で選ぶ層
  - CLI の共通の動作、効くファイルの一覧を表示するコマンド、検査のコマンド
  - 報告の共通の形式と、ファイルの名前についての報告
- **Out of scope**：
  - 本文・注釈・CSS の中身の解釈
  - 注釈の include と CSS の `@import` の解決
  - 重ねた後の定義や CSS の優先の判定
  - ファイルの変更の監視
  - 本文のファイルを列挙する構成ファイル（要件文書が、書かないと定めている）
- **Adjacent expectations**：
  - `rule-language`：上の階層から継承しない指定の文法を決め、注釈ファイルから読み取って渡す。この spec は、受け取った指定で継承の列を切る。include で取り込んだファイルを一覧に足すのも `rule-language` が受け持つ
  - `document-model`：この spec が渡す本文のファイルを読む。本文のリンターの結果は、要件9の形式で報告する
  - `html-output`：継承の列の順に CSS を `@layer` に入れる
  - `lsp-server`：要件9の位置を LSP の位置に変換する
  - 報告の種別、設定の項目、サブコマンドは、それぞれの機能の spec が足す

## Requirements

### Requirement 1: プロジェクトの根と設定
**Objective:** As a 原稿の書き手, I want `kotomaki.toml` を置いた場所がプロジェクトの根になってほしい, so that どのフォルダから実行しても同じ範囲が読まれる

#### Acceptance Criteria
1. When 対象のファイルかフォルダが指定されたとき, the kotomaki CLI shall 対象のフォルダ（ファイルなら、それを含むフォルダ）から上へ順に探し、最初に見つかった `kotomaki.toml` のあるフォルダを根とする
2. The kotomaki CLI shall 根より上のフォルダにある `_kotomaki.rules` と `_kotomaki.css` を継承の列に入れない
3. If 対象からファイルシステムの最上位までに `kotomaki.toml` が見つからない, then the kotomaki CLI shall 探し始めたフォルダを示すメッセージを出し、処理を実行できなかったときの終了コードで終わる
4. When 中身が空の `kotomaki.toml` が見つかったとき, the kotomaki CLI shall 出力の設定がないプロジェクトとして処理を続ける
5. If `kotomaki.toml` が TOML として読めないか、項目の値の型が違う, then the kotomaki CLI shall その位置をエラーとして報告し、本文のファイルを列挙せずに終わる
6. If `kotomaki.toml` に言巻が知らない項目がある, then the kotomaki CLI shall その項目を警告として報告し、処理を続ける
7. If 対象のフォルダより下のサブフォルダに別の `kotomaki.toml` がある, then the kotomaki CLI shall そのサブフォルダを別のプロジェクトとみなして本文に含めず、警告として報告する【仮定1】

### Requirement 2: 本文のファイルの並べ方
**Objective:** As a 原稿の書き手, I want ファイルの名前だけで本文の順番が決まってほしい, so that 構成ファイルを書かずに章を並べ、差し込める

#### Acceptance Criteria
1. When 対象のフォルダが指定されたとき, the kotomaki CLI shall そのフォルダの下の本文のファイルを1つの文書として並べる【仮定2】
2. The kotomaki CLI shall 同じフォルダにあるファイルとサブフォルダを、拡張子を含む名前の Unicode のコードポイント順に並べる
3. When 本文のフォルダの中にサブフォルダがあるとき, the kotomaki CLI shall サブフォルダの名前の位置に、その中身を同じ規則で展開する
4. When 一方の名前がもう一方の名前の先頭と一致するとき, the kotomaki CLI shall 短い名前を先に並べる（例：フォルダ `010_序章` は、ファイル `010_序章.md` より先になる）
5. The kotomaki CLI shall 拡張子が `.md`（大文字と小文字は区別しない）のファイルだけを本文のファイルとする【仮定3】
6. The kotomaki CLI shall 名前が `_` で始まるファイルを本文に含めない
7. The kotomaki CLI shall 名前が `_` で始まるサブフォルダを、中身ごと本文に含めない【仮定4】
8. The kotomaki CLI shall 名前が `.` で始まるファイルとサブフォルダを本文に含めない【仮定4】
9. When 対象のフォルダに本文のファイルが1つもないとき, the kotomaki CLI shall 空の並びを返し、エラーにしない
10. If 列挙の途中で読めないフォルダがある, then the kotomaki CLI shall そのフォルダをエラーとして報告し、読めるフォルダの列挙を続ける

### Requirement 3: 環境によらない順番と名前
**Objective:** As a Linux と Windows の両方で原稿を扱う書き手, I want どちらでも同じ並びと同じ継承の列になってほしい, so that 環境を変えても組んだ結果が変わらない

#### Acceptance Criteria
1. The kotomaki CLI shall 同じ名前と中身のファイルの集まりに対して、OS、言語の設定、ファイルシステムが返す順によらず、同じ並びと同じ継承の列を返す
2. The kotomaki CLI shall 名前を Unicode 正規化形式 C（NFC）にそろえてから比べる【仮定5】
3. If 同じフォルダに、NFC にそろえると同じになる名前が2つ以上ある, then the kotomaki CLI shall それらをエラーとして報告し、元の名前のコードポイント順に並べる【仮定5】
4. If 同じフォルダに、大文字と小文字だけが違う本文のファイルかサブフォルダの名前がある, then the kotomaki CLI shall Windows で共存できない名前として警告する
5. The kotomaki CLI shall `kotomaki.toml`、`_kotomaki.rules`、`_kotomaki.css` を、大文字と小文字まで一致する名前のときだけ認識する
6. If `_kotomaki.rules` か `_kotomaki.css` と大文字と小文字だけが違う名前のファイルがある, then the kotomaki CLI shall そのファイルを継承の列に入れず、警告として報告する
7. If Unicode の文字列として表せない名前がある, then the kotomaki CLI shall それを本文に含めず、それを含むフォルダのパスでエラーとして報告する
8. If 列挙の途中でシンボリックリンク（Windows のジャンクションを含む）が見つかった, then the kotomaki CLI shall リンク先をたどらず、本文にも継承の列にも含めず、警告として報告する【仮定6】
9. The kotomaki CLI shall 出力するパスを、根からの相対パスとし、区切りを `/` にそろえ、ディスク上の名前のとおりの文字で書く

### Requirement 4: 番号の桁数の報告
**Objective:** As a 原稿の書き手, I want 桁数のそろっていない番号に気づきたい, so that `10_` が `2_` より前に並ぶ誤りを直せる

#### Acceptance Criteria
1. If 同じフォルダにある本文のファイルとサブフォルダのうち、名前の頭に番号の付いたものの桁数がそろっていない, then the kotomaki CLI shall フォルダごとに1件の警告として報告する
2. The kotomaki CLI shall 名前の頭から続く半角数字（`0`〜`9`）を番号とみなし、その文字数を桁数とする【仮定7】
3. The kotomaki CLI shall この警告に、桁数ごとの名前の例を少なくとも1つずつ含める
4. The kotomaki CLI shall 本文に含めないファイルとサブフォルダ、および番号で始まらない名前を、桁数の比較に入れない
5. The kotomaki CLI shall 別のフォルダにある名前どうしの桁数を比べない
6. When 桁数がそろっていないとき, the kotomaki CLI shall 並び順を番号の大小で補正せず、要件2の順のままにする

### Requirement 5: 継承の列
**Objective:** As a 原稿の書き手, I want 本文のファイルごとに効く注釈とスタイルが、置いたフォルダだけで決まってほしい, so that シリーズ全体の設定と章ごとの調整を分けて書ける

#### Acceptance Criteria
1. The kotomaki CLI shall 本文のファイルごとに、根からそのファイルのあるフォルダまでの各フォルダの `_kotomaki.rules` を、根に近い順に並べた継承の列を返す
2. The kotomaki CLI shall `_kotomaki.css` について、`_kotomaki.rules` とは別に、同じ規則で並べた継承の列を返す
3. When 途中のフォルダに `_kotomaki.rules` か `_kotomaki.css` がないとき, the kotomaki CLI shall そのフォルダを飛ばし、報告しない
4. The kotomaki CLI shall 継承の列のそれぞれの要素に、ファイルのパスと、フォルダの継承と出力の設定のどちらで加わったかを付ける
5. When 根より下のフォルダを対象に指定したとき, the kotomaki CLI shall 対象より上で根までの各フォルダのファイルも継承の列に入れる
6. Where あるフォルダに上の階層から継承しない指定がある, the kotomaki CLI shall そのフォルダより上のフォルダの `_kotomaki.rules` を継承の列から除き、そのフォルダ自身のものは残す
7. Where 継承しない指定が、根から本文までの複数のフォルダにある, the kotomaki CLI shall 本文に最も近い指定で列を切る
8. The kotomaki CLI shall 継承しない指定で `_kotomaki.css` の継承の列を切らない【仮定8】
9. The kotomaki CLI shall `人物.rules` のように `_kotomaki.rules` と `_kotomaki.css` 以外の名前のファイルを、フォルダの継承では列に入れない

### Requirement 6: 出力の設定で選ぶ層
**Objective:** As a 同じ本文を複数の判型で組む書き手, I want 判型ごとの調整を出力の設定で選びたい, so that 本文のフォルダに手を加えずに判型を切り替えられる

#### Acceptance Criteria
1. The kotomaki CLI shall `kotomaki.toml` から、名前の付いた出力の設定を0個以上読み込む【仮定9】
2. The kotomaki CLI shall 1つの出力の設定に、最後に重ねる注釈のファイルと CSS のファイルを、それぞれ1つまで指定できるようにする【仮定9】
3. When 出力の設定の名前が指定されたとき, the kotomaki CLI shall その設定の注釈のファイルと CSS のファイルを、すべての本文のファイルのそれぞれの継承の列の最後に加える
4. When 出力の設定の名前が指定されないとき, the kotomaki CLI shall フォルダの継承だけの列を返す
5. Where 継承しない指定がある, the kotomaki CLI shall 出力の設定で加えた層を除かない
6. The kotomaki CLI shall 出力の設定に書かれたパスを、根からの `/` 区切りの相対パスとして読む
7. If 指定された名前の出力の設定がない, then the kotomaki CLI shall 使える名前の一覧を示し、処理を実行できなかったときの終了コードで終わる
8. If 選ばれた出力の設定のパスが絶対パスであるか、大文字と小文字まで一致するファイルがない, then the kotomaki CLI shall `kotomaki.toml` の該当する位置をエラーとして報告する

### Requirement 7: CLI の共通の動作
**Objective:** As a CLI を使う書き手と、サブコマンドを足す開発者, I want すべてのサブコマンドが同じ約束で動いてほしい, so that 使い方を覚え直さず、CI からも同じ方法で呼べる

#### Acceptance Criteria
1. The kotomaki CLI shall `kotomaki <サブコマンド>` の形で実行できる
2. When ヘルプが求められたとき, the kotomaki CLI shall 使えるサブコマンドと、それぞれの説明と引数を表示する
3. When 版の表示が求められたとき, the kotomaki CLI shall `kotomaki` の版を表示する
4. When 対象のパスが省略されたとき, the kotomaki CLI shall 現在のフォルダを対象とする
5. When 処理が終わり、エラーの報告が1件もないとき, the kotomaki CLI shall 警告の有無によらず終了コード 0 で終わる【仮定10】
6. When 処理が終わり、エラーの報告が1件以上あるとき, the kotomaki CLI shall 終了コード 1 で終わる【仮定10】
7. If 引数の誤りや、対象または根が見つからないことで処理を実行できない, then the kotomaki CLI shall 理由を標準エラー出力に書き、標準出力には何も書かず、終了コード 2 で終わる【仮定10】
8. The kotomaki CLI shall 人が読む形式を既定とし、オプションで機械で読む形式を選べるようにする
9. While 機械で読む形式が選ばれている間, when 処理を実行できたとき, the kotomaki CLI shall 標準出力に1つの JSON の値だけを UTF-8 で書く
10. The kotomaki CLI shall この spec のコマンドで、プロジェクトのファイルを作成も変更もしない
11. The kotomaki crate shall 本文のファイルの列挙、継承の列、出力の設定の読み込みを、コマンドを実行せずにほかのプログラム（LSP サーバー、エディタ）から呼べるようにする

### Requirement 8: 効くファイルの一覧の表示
**Objective:** As a 原稿の書き手, I want 本文の並びと、効いている注釈とスタイルを一目で確かめたい, so that 意図しない順番や継承に、組む前に気づける

#### Acceptance Criteria
1. When 一覧のコマンドにフォルダが指定されたとき, the kotomaki CLI shall 本文のファイルを要件2の順に並べ、それぞれに効く注釈と CSS の継承の列を表示する
2. When 一覧のコマンドに本文のファイルが1つ指定されたとき, the kotomaki CLI shall そのファイルに効く注釈と CSS の継承の列だけを表示する
3. When 一覧のコマンドで出力の設定の名前が指定されたとき, the kotomaki CLI shall 要件6の層を加えた継承の列を表示する
4. If 指定されたファイルかフォルダが、要件2と要件3の規則で本文に含まれない, then the kotomaki CLI shall 含まれない理由を示し、終了コード 2 で終わる
5. While 人が読む形式で表示している間, the kotomaki CLI shall 一覧を標準出力に、報告を標準エラー出力に書く
6. While 機械で読む形式で表示している間, the kotomaki CLI shall 一覧と、要件9の形式の報告を、1つの JSON の値に入れて標準出力に書く
7. The kotomaki CLI shall 人が読む形式の一覧で、注釈と CSS を区別し、出力の設定で加わったファイルを見分けられるように示す

### Requirement 9: 報告の共通の形式
**Objective:** As a 報告を出す機能と、報告を読む道具（CI、エディタ）の開発者, I want すべてのリンターの報告が1つの形式にそろってほしい, so that 本文・注釈・スタイルの問題を同じ方法で読み、表示できる

機械で読む形式の項目は次のとおりとする【仮定11】。`document-model` などの後の spec は、この表を前提にしてよい。

| 場所 | 項目 | 必須 | 内容 |
|---|---|---|---|
| 出力の全体 | `version` | ○ | 形式の版。整数で、最初の版は `1` |
| 出力の全体 | `reports` | ○ | 報告の配列。報告がなければ空の配列 |
| 報告 | `code` | ○ | 報告の種別。`<区分>/<名前>` の形（例：`layout/uneven-digits`） |
| 報告 | `severity` | ○ | `error` か `warning` |
| 報告 | `message` | ○ | 人が読む日本語の説明 |
| 報告 | `path` | ○ | 問題のあるファイルかフォルダ。根からの `/` 区切りの相対パス。根そのものは `.` |
| 報告 | `range` | − | ファイルの中の範囲。`start` と `end` を持ち、`end` の位置の文字は範囲に含まない。ファイルやフォルダの全体についての報告では省く |
| 報告 | `related` | − | 関係するほかの場所の配列。要素は `path`、`message` と、省略できる `range` を持つ |
| `start`・`end` | `offset` | ○ | ファイルの先頭からの UTF-8 のバイト数。0 から数える |
| `start`・`end` | `line` | ○ | 行の番号。1 から数える |
| `start`・`end` | `column` | ○ | 行の中の Unicode スカラー値の番号。1 から数える |

#### Acceptance Criteria
1. While 機械で読む形式が選ばれている間, the kotomaki CLI shall すべての報告を上の表の項目と値で出力する
2. The kotomaki CLI shall `offset` を、改行コードと BOM を含む、ディスク上のファイルのバイト列に対する値とする
3. The kotomaki CLI shall `line` を、LF、CRLF、単独の CR のそれぞれを1つの改行として数える
4. When 報告が文字の範囲ではなく1つの位置を指すとき, the kotomaki CLI shall `start` と `end` を同じ位置にする
5. When 1件の問題が複数の場所にまたがるとき（ID の重複、取り込みの循環など）, the kotomaki CLI shall ほかの場所を `related` に入れる
6. The kotomaki CLI shall `code` の区分と名前を、半角の英小文字、数字、`-` だけで書く
7. The kotomaki CLI shall この spec が定める報告の `code` の区分を `layout` とし、報告の種類ごとに違う `code` を付ける
8. The kotomaki CLI shall 報告を、`path`、`range` の開始、`range` の終了、`code`、`message` の順に比べて並べ、`path` は根（`.`）を最初とし、ほかは要件2と同じ順で比べ、`range` のない報告を同じ `path` の中で先に置く
9. The kotomaki CLI shall 同じ入力に対して、OS と言語の設定によらず、`message` を含めて同じ内容の報告を出力する
10. While 人が読む形式が選ばれている間, the kotomaki CLI shall 報告ごとに、パス、行と列（`range` があるとき）、重要度、`code`、`message` を示す
11. When 形式に項目を足すとき, the 報告の形式 shall `version` を変えず、読む側が知らない項目を無視することを前提にする
12. When 項目を削るか、名前か意味を変えるとき, the 報告の形式 shall `version` を1つ増やす

### Requirement 10: 検査のコマンド
**Objective:** As a 原稿の書き手, I want 問題の報告だけを1つのコマンドで得たい, so that CI で原稿を検査できる

#### Acceptance Criteria
1. When 検査のコマンドが実行されたとき, the kotomaki CLI shall 対象について要件1から要件6で定めた問題を集め、要件9の形式で標準出力に書く【仮定12】
2. When 問題が1件も見つからないとき, the kotomaki CLI shall 終了コード 0 で終わり、機械で読む形式では空の `reports` を出力する
3. When 1つのファイルかフォルダに問題が見つかったとき, the kotomaki CLI shall そこで止めず、残りの対象の検査を続ける
4. Where 後の spec が検査の項目を加えた, the kotomaki CLI shall 同じコマンドの1回の実行で、加わった項目の報告も同じ並びに含める【仮定12】
5. If 検査のコマンドに指定されたファイルかフォルダが、要件2と要件3の規則で本文に含まれない, then the kotomaki CLI shall 一覧のコマンドと同じく、含まれない理由を示し、終了コード 2 で終わる

## 未決事項
要件ディスカッションで決める。番号は本文の `【仮定N】` に対応する。13 と 14 は、受け入れ基準には仮の案を書いていない。

| 番号 | 決めること | 仮の案 | 理由とほかの案 |
|---|---|---|---|
| 1 | サブフォルダに別の `kotomaki.toml` があるときの扱い | 別のプロジェクトとみなして含めず、警告する | 要件文書は、根より上を見ないことだけを定めている。ほかの案：無視して本文に含める、エラーにする |
| 2 | 1つの文書の範囲を何で決めるか | 指定したフォルダの下のすべてを1つの文書とする。シリーズでは巻のフォルダを指定する | 本文要件は「1冊の本文はフォルダの中のファイル」とするが、根の下に複数の巻があるときの区切りは定めていない。ほかの案：`kotomaki.toml` に文書のフォルダを書く |
| 3 | 本文とみなすファイルの種類 | `.md` だけとする。ほかの拡張子は報告せずに除く | 今の段階で読める形式は Markdown だけである。根に置いた `README.md` は本文になるので、除くには `_` を付ける。ほかの案：`.pasta` や `.txt` を見つけたら警告する |
| 4 | `_` や `.` で始まるサブフォルダの扱い | どちらも中身ごと除く。`.` で始まるファイルも除く | 本文要件が除くと定めているのは「`_` で始まるファイル」だけで、フォルダと `.git` などには触れていない |
| 5 | 名前の比較で Unicode の正規化をそろえるか | NFC にそろえて比べ、同じになる名前はエラーとする | brief は正規化の違いへの注意だけを求めている。ほかの案：元の名前のまま比べ、NFC でない名前を警告する |
| 6 | シンボリックリンクをたどるか | たどらず、警告する | git の設定によっては、Windows でリンクがただのテキストファイルになり、Linux と結果が変わる。ほかの案：たどり、循環だけをエラーにする |
| 7 | 番号とみなす範囲 | 名前の頭の半角数字だけとする | 本文要件が、頭に番号を付ける運用を前提にしている。`第1章` と `第10章` の混在や全角数字は報告されない。ほかの案：最初の数字の前が同じ名前どうしで桁数を比べる |
| 8 | 継承しない指定が CSS にも効くか | 注釈だけに効く | 注釈ルール要件は注釈についてだけ定めている。スタイル要件は「注釈と同じくフォルダの階層で継承する」とし、止める指定には触れていない。外伝では CSS も止めたいことが考えられる |
| 9 | 出力の設定の置き場所と数 | `kotomaki.toml` に名前を付けて書き、注釈と CSS を1つずつ指定できる。項目の名前は設計で決める | 要件文書は「出力の設定で選ぶ層」とだけ定めている。1つに限るのは、include と `@import` で分けられるため |
| 10 | 終了コード | エラーなしは 0、エラーありは 1、実行できないときは 2。警告だけなら 0 | CI で警告も失敗にしたいときは、オプションを足す必要がある |
| 11 | 報告の形式の細部 | 独自の JSON とし、表の項目名、2段階の重要度、バイト位置と行・列の併記とする | `document-model` の実装がこの形式を待つので、最初に決める。ほかの案：SARIF にそろえる、1行に1件の JSON Lines にする、重要度に `info` を足す |
| 12 | 検査のコマンドをこの spec で作るか | 作る。後の spec が項目を足す | brief の範囲には報告の形式と桁数の報告があるが、検査のコマンドは書かれていない。`document-model` は `crates/kotomaki/` を触らない約束なので、本文のリンターをこのコマンドにつなぐ spec を決める必要がある |
| 13 | 後の spec が、報告の形式と継承の列をどの crate から使うか | 要件では形式の約束だけを定め、置き場所は設計で決める | この spec が触るのは `crates/kotomaki/` だけと決まっている。`kotomaki` が `kotomaki-core` と `kotomaki-rules` に依存すると、逆に `kotomaki` の型を使えない（crate の依存が循環する）。案：共有の crate を新しく作る（ロードマップの触るファイルの約束を変える）、各 crate が自分の型を持ち `kotomaki` で変換する |
| 14 | 技術文書と小説の読み方の切り替えをどこに書くか | この spec では扱わず、`document-model` が決める | 本文要件は「小説向けの設定」で読むと定めるが、設定の置き場所を定めていない。`kotomaki.toml` に置くなら、項目の追加をどちらの spec が受け持つかも決める |
