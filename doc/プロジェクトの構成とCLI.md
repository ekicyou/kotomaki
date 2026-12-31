# プロジェクトの構成と CLI

言巻が原稿のフォルダを読む規則と、`kotomaki` コマンドの使い方を定める。原稿を書く人と、`kotomaki` の出力を読む道具を作る人に向けた文書である。

今のコマンドにできるのは、本文の並びと効く注釈・CSS の一覧（`list`）、原稿の検査（`check`）、青空文庫のテキストの取り込み（`import`）である。組版の出力は、まだできない。本文の中身を読むのは `check` だけである。注釈ファイルは `list` と `check` が読む。CSS の中身はどのコマンドも読まない。注釈を本文に当てはめる処理は、まだない。`list` と `check` の動作は Linux と Windows で、`import` の動作は Linux で確かめた。

crates.io の 0.0.3 までの版には、このコマンドがない。リポジトリを取得して、次のようにインストールする。

```sh
cargo install --path crates/kotomaki --locked
```

## プロジェクトの根

`kotomaki.toml` があるフォルダを、プロジェクトの根とする。`list` と `check` は、対象のフォルダ（対象がファイルなら、それを含むフォルダ）から上へ順に探し、最初に見つかった `kotomaki.toml` のあるフォルダを根にする。名前は大文字と小文字まで一致するものだけを認める。

根の下のすべての本文のファイルが、1つの文書になる。対象を指定しても文書の範囲は変わらず、表示と報告が絞られるだけである。1つの根に複数の巻を置くと、全巻で1つの文書になる。巻を分けるときは、巻のフォルダごとに `kotomaki.toml` を置く。

次の構成を、この文書の例に使う。`共通` は根の外のフォルダである。

```text
共通/
  文庫.css
作品/              ← 根
  kotomaki.toml
  _kotomaki.rules
  _kotomaki.css
  人物.rules
  010_序章-2.md
  010_序章.md
  020_第一章/
    _kotomaki.rules
    010_出会い.md
  判型/
    文庫.rules
```

根の `_kotomaki.rules` は、`@include "人物.rules"` で `人物.rules` を取り込んでいる。

## kotomaki.toml

空のファイルでもよい。UTF-8 で書く。

```toml
[body]
reading = "technical"

[[edition]]
name = "文庫"
rules = "判型/文庫.rules"
css = "../共通/文庫.css"
```

| 項目 | 内容 | 省いたとき |
|---|---|---|
| `[body]` の `reading` | 本文の読み方。`"technical"`（技術文書）か `"novel"`（小説）。文書の全体で1つ指定する | `"technical"` |
| `[[edition]]` | 出力の設定。何個でも書ける | 出力の設定がない |
| `name` | 出力の設定の名前。必須で、空にできない。ほかの出力の設定と同じ名前は使えない | − |
| `rules` | 継承の列の最後に加える注釈のファイル。1つまで | 加えない |
| `css` | 継承の列の最後に加える CSS のファイル。1つまで | 加えない |

`rules` と `css` のパスは、次の規則で読む。

- 根からの相対パスを `/` 区切りで書く。`../` で根の外のファイルも指せる。
- `/` か `\` で始まるパスと、`C:` のように英字1文字と `:` で始まるパスは、どの OS でも絶対パスとして扱い、エラーにする。
- ファイルとフォルダの名前は、大文字と小文字まで比べる。
- 途中か最後がシンボリックリンクかジャンクションのパスと、最後がファイルでないパスは、ファイルがないものとする。

上の表にない項目は、警告になる。TOML として読めないとき、UTF-8 でないとき、値の型が違うとき、`reading` か `name` の値が正しくないときはエラーになり、本文の一覧も検査も行われない。`rules` か `css` のパスが絶対パスのときと、そのファイルがないときもエラーになるが、一覧と検査は行われる。

`check` は、すべての本文のファイルを `reading` の読み方で読む。`"novel"` では1行を1段落とするので、`"technical"` とは報告が変わることがある。`list` の出力は、`reading` の値で変わらない。

## 本文のファイル

根の下のファイルのうち、拡張子が `.md`（大文字と小文字は区別しない）のものが本文になる。次のものは含めない。

| 含めないもの | 報告 |
|---|---|
| 名前が `_` か `.` で始まるファイルとフォルダ（フォルダは中身ごと） | なし |
| 拡張子が `.md` でないファイル | なし |
| シンボリックリンクと Windows のジャンクション。リンク先はたどらない | 警告（名前が `_` か `.` で始まるリンクは報告しない。ただし、`_kotomaki.rules`、`_kotomaki.css` と、大文字と小文字だけがこの2つと違う名前のリンクは報告する） |
| 中に別の `kotomaki.toml` があるサブフォルダ（別のプロジェクトとみなし、中身ごと除く） | 警告（名前が `_` か `.` で始まるサブフォルダの中では報告しない） |
| Unicode の文字列にできない名前のもの | エラー |

読めないフォルダがあるとエラーになり、ほかのフォルダの列挙は続く。本文のファイルが1つもなくても、エラーにはならない。

### 並び順

同じフォルダのファイルとサブフォルダを、拡張子を含む名前の Unicode のコードポイント順に並べる。サブフォルダの中身は、そのサブフォルダの名前の位置に、同じ規則で並べる。言語の設定や、OS がファイルを返す順には左右されない。名前は Unicode の正規化をせず、ディスク上の名前のまま比べる。

拡張子まで比べるので、`010_序章-2.md` は `010_序章.md` より前に並ぶ。2つの名前は `010_序章` まで同じで、次の文字が `-`（U+002D）と `.`（U+002E）であり、`-` のほうが小さいためである。差し込んだ章を後ろに置きたいときは、`011_序章の続き.md` のように番号を変える。

片方の名前がもう片方の先頭と一致するときは、短いほうが先になる。たとえばフォルダ `010_序章` は、ファイル `010_序章.md` より前に並ぶ。

番号は文字として比べるので、`10_` は `2_` より前に並ぶ。番号は桁数をそろえて付ける。`010`、`020` のように間を空けておくと、差し込むときにほかの名前を変えずに済む。桁数がそろっていないときは警告になるが、並び順は変わらない。

## 注釈と CSS の継承

注釈は `_kotomaki.rules`、CSS は `_kotomaki.css` に書き、各フォルダに1つずつ置ける。本文のファイルごとに、根からそのファイルのあるフォルダまでのものが、根に近い順に並ぶ。これを継承の列と呼び、注釈と CSS で別々に作る。

- ファイルがないフォルダは飛ばす。
- 根より上のフォルダのファイルは、列に入らない。
- 根より下のフォルダを対象にしても、根から対象までのファイルは列に入る。
- `人物.rules` のような別の名前のファイルは、取り込むか、出力の設定で選んだときだけ効く。
- 名前は大文字と小文字まで一致するものだけを認める。`_Kotomaki.css` のように大文字と小文字だけが違うファイルは、列に入れず警告になる。

出力の設定を `--edition` で選ぶと、その `rules` と `css` が、すべての本文のファイルの列の最後に加わる。同じファイルがフォルダの継承でも列に入っているときは、列に2回現れる。

注釈ファイルでは、次の2つの指定で、効くファイルを変えられる。書き方は [言巻_注釈ルール文法.md](./言巻_注釈ルール文法.md) にある。

- `@include` は、ほかの注釈ファイルを取り込む。取り込んだファイルは、取り込む側と一緒に効く。
- `@no-inherit` を `_kotomaki.rules` に書くと、そのフォルダとその下の本文のファイルに、それより上のフォルダの `_kotomaki.rules` と、そこから取り込むファイルが効かなくなる。出力の設定の層と CSS の継承は止まらない。

`list` が出すのは効くファイルの並びだけで、定義を重ねた結果は出さない。重ねた結果の誤りは `check` が報告する。

## コマンド

| 書き方 | 内容 |
|---|---|
| `kotomaki list [対象] [--edition <名前>] [--format <形式>]` | 本文の並びと、効く注釈と CSS を表示する |
| `kotomaki check [対象] [--format <形式>]` | 問題を報告する |
| `kotomaki import <元のファイル> <出力先> [--format <形式>]` | 青空文庫のテキストを、言巻の作品として取り込む |
| `kotomaki --help`、`kotomaki <サブコマンド> --help` | ヘルプを表示する（短い形は `-h`） |
| `kotomaki --version` | 版を表示する（短い形は `-V`） |

- `[対象]` は、フォルダか本文のファイルを指定する。省くと、現在のフォルダが対象になる。
- `--format` は、`text`（人が読む形式。既定）か `json`（機械で読む形式）を指定する。
- `--edition` は、`kotomaki.toml` の出力の設定の名前を指定する。

`list` と `check` はファイルを読むだけで、何も作らず、書き換えない。`import` は、出力先に作品のファイルを新しく書き出す。元のファイルと、すでにあるファイルは書き換えない。

`list` と `check` では、次の対象は指定できず、終了コード 2 で終わる。

- 本文に含まれないファイルとフォルダ
- 根より下にあるシンボリックリンクかジャンクションと、それを通るパス（根のフォルダと、根より上のフォルダは、リンクでもよい）

`kotomaki.toml` 自体がリンクになっているときも、終了コード 2 で終わる。

### list

根の `作品` で実行した例を示す。

```console
$ kotomaki list
010_序章-2.md
  注釈  _kotomaki.rules
  注釈  人物.rules（_kotomaki.rules から取り込み）
  CSS   _kotomaki.css
010_序章.md
  注釈  _kotomaki.rules
  注釈  人物.rules（_kotomaki.rules から取り込み）
  CSS   _kotomaki.css
020_第一章/010_出会い.md
  注釈  _kotomaki.rules
  注釈  人物.rules（_kotomaki.rules から取り込み）
  注釈  020_第一章/_kotomaki.rules
  CSS   _kotomaki.css
```

取り込まれたファイルは、取り込む側のファイルの後に「（… から取り込み）」を付けて並ぶ。「…」は、直接取り込んでいるファイルである。出力の設定の層で取り込まれたファイルには、「（出力の設定、判型/文庫.rules から取り込み）」のように付く。

ファイルを1つ指定すると、そのファイルの列だけが出る。`--edition` を付けると、出力の設定で加わったファイルに「（出力の設定）」が付く。

```console
$ kotomaki list 020_第一章/010_出会い.md --edition 文庫
020_第一章/010_出会い.md
  注釈  _kotomaki.rules
  注釈  人物.rules（_kotomaki.rules から取り込み）
  注釈  020_第一章/_kotomaki.rules
  注釈  判型/文庫.rules（出力の設定）
  CSS   _kotomaki.css
  CSS   ../共通/文庫.css（出力の設定）
```

本文のファイルがないときは「本文のファイルはありません」と出る。

開けない注釈ファイルと、UTF-8 として読めない注釈ファイルは、一覧に載らない。`list` は `_kotomaki.rules`、`--edition` で選んだ出力の設定の `rules`、それらが取り込むファイルを読み、次の6種だけを報告する。定義の行の誤りと `@no-inherit` の警告は、`check` が報告する。

- `rules/invalid-utf8`
- `rules/unreadable-file`
- `rules/directive-syntax`
- `rules/include-cycle`
- `rules/include-missing`
- `rules/include-path`

### check

`check` は、対象の問題を集めて報告する。選んでいないものも含め、すべての出力の設定のパスを調べる。本文は、対象を絞ったときも、根の下のすべてのファイルを読んで調べる。そのため、対象の外のファイルにある固定ID への参照は、参照切れにならない。

注釈ファイルは、すべての `_kotomaki.rules`、すべての出力の設定の `rules`、それらが取り込むファイルを調べる。定義の名前の参照は、本文のファイルごとに、出力の設定なしと、出力の設定のそれぞれで定義を重ねて調べる。同じ誤りは1件にまとめる。重ね方で結果が変わる誤りには、その誤りが起きる最初の本文のファイルを付ける。本文のファイルがないフォルダの `_kotomaki.rules` は、文法と取り込みだけを調べる。

次は、`030_第二章` に `2_再会.md` と `10_別れ.md` を足し、`判型/文庫.rules` を消してから検査した例である。

```console
$ kotomaki check
030_第二章: 警告: 番号の桁数がそろっていません（1桁: 2_再会.md、2桁: 10_別れ.md） [layout/uneven-digits]
  030_第二章/2_再会.md: 1桁の番号
  030_第二章/10_別れ.md: 2桁の番号
kotomaki.toml:6:9: エラー: 注釈のファイル「判型/文庫.rules」がありません [layout/edition-file-missing]
エラー 1 件、警告 1 件
```

報告は、`パス:行:列: 重要度: 説明 [種別]` の形で1行に出る。ファイルの中の範囲がない報告では、行と列を省く。関係するほかの場所は、字下げした行で続く。名前に改行などの制御文字があるときは、`\n` のような形で表す。

報告は、パス、範囲の開始、範囲の終了、種別、説明の順に並ぶ。パスは根（`.`）が最初で、ほかは本文と同じ順である。同じパスでは、範囲のない報告が先に出る。

対象を根より下に絞ったときは、次の報告だけが残る。

- 対象と、対象の下についての報告
- 根から対象までの各フォルダにある `kotomaki.toml`、`_kotomaki.rules`、`_kotomaki.css` についての報告（名前の大文字と小文字が違うファイルの警告も含む）
- 根を読めないという報告
- 対象の本文に効く注釈ファイルと、そこから取り込むファイルについての報告。`check` はすべての出力の設定で、`list` は `--edition` で選んだ出力の設定で、効くファイルを決める。対象の外の本文でだけ起きる誤りも、そのファイルについての報告なら残る

`list` の報告も同じ規則で絞る。根を対象にしたときは、根の外のファイルについての報告もすべて残る。

### import

`import` は、ルビと注記の付いた青空文庫のテキストを読み、本文と注釈に分けて、言巻の作品のフォルダを書き出す。`<元のファイル>` と `<出力先>` は、どちらも省けない。元のファイルは、UTF-8（BOM はあってもなくてもよい）か Shift_JIS で読む。改行は CRLF、LF、単独の CR のどれでもよい。

次の `雨の駅.txt` を例にする。

```text
雨の駅
言巻　花子

［＃３字下げ］一［＃「一」は中見出し］

　｜終列車《しゅうれっしゃ》を待つあいだ、雨はやまなかった。
　駅員［＃「駅員」の左に「えきいん」のルビ］は「まだ来ない」と言った。
　まだ［＃「まだ」に傍点］、来ない。

底本：「雨の駅」自作の例
```

```console
$ kotomaki import 雨の駅.txt 雨の駅
雨の駅.txt:7:4: 警告: 注記［＃「駅員」の左に「えきいん」のルビ］は変換できません。文字の左に付くルビの注釈がありません。元の書き方は、情報 aozora_note として残しました [import/unsupported-note]
変換 4 件、情報として残した注記 1 件、報告だけの注記 0 件
エラー 0 件、警告 1 件
```

終了コードは 0 である。報告の行の形は `check` と同じで、並び順も「check」の節の規則による。パスは、元のファイルのファイル名だけである。件数の行は、本文にあるルビ `《…》` と注記 `［＃…］` を1つずつ数え、次の3つに分ける。開始と終了で囲む注記は、開始と終了を別に数える。冒頭の記載、記号の説明、末尾の情報の中のものと、注記の中の注記は数えない。

| 件数 | JSON の項目 | 数えるもの |
|---|---|---|
| 変換 | `converted` | 指示、クラス、見出し、本文の文字、本文の終わりになったもの |
| 情報として残した注記 | `kept_as_info` | 情報 `aozora_note` か `aozora_remark` に残したもの。文字が決まらない外字も含む |
| 報告だけの注記 | `reported_only` | 情報にも残せなかったもの |

#### 書き出されるファイル

出力先には、次の3つのファイルを UTF-8（BOM なし、改行は LF）で書き出す。出力先がないときは、上のフォルダごと作る。

`010_本文.md`：冒頭の記載と末尾の情報を front matter にし、その後に本文を置く。

```markdown
---
title: "雨の駅"
author: "言巻　花子"
aozora_colophon: |2
  底本：「雨の駅」自作の例
---
## 一

　終列車を待つあいだ、雨はやまなかった。
　駅員は「まだ来ない」と言った。
　まだ、来ない。
```

front matter の項目は `title`、`original_title`、`subtitle`、`author`、`editor`、`translator`、`aozora_header`（項目が決まらなかった冒頭の行）、`aozora_colophon`（末尾の底本などの情報）で、値のない項目は書かない。

`_kotomaki.rules`：ルビ、傍点、字下げなどの指定と、残した情報を、1行に1つの定義で書く。指定がなければ空のファイルになる。

```text
aozora.indent.0001.at : <"" "一" ""> :
aozora.indent.0001 : body.block has=aozora.indent.0001.at : class="aozora-indent-3"
aozora.ruby.0002 : <"" "終列車" ""> : ruby="しゅうれっしゃ"
aozora.note.0003 : <"" "駅員" ""> : aozora_note="［＃「駅員」の左に「えきいん」のルビ］"
aozora.kenten.0004 : <"" "まだ" "、"> : kenten
```

`kotomaki.toml`：本文を小説の読み方で読む指定である。

```toml
[body]
reading = "novel"
```

どの注記が何になるかは、[言巻_青空文庫の注記の対応表.md](./言巻_青空文庫の注記の対応表.md) にある。取り込んだ作品は CSS を持たないので、`aozora-` で始まるクラスの見た目は、利用者が CSS に書く。

#### JSON の出力

`--format json` を付けると、`version`、`counts`、`reports` を持つ JSON を出す。次は、同じ例をまだない出力先に取り込んだときの出力である。

```console
$ kotomaki import 雨の駅.txt 雨の駅2 --format json
{
  "version": 1,
  "counts": {
    "converted": 4,
    "kept_as_info": 1,
    "reported_only": 0
  },
  "reports": [
    {
      "code": "import/unsupported-note",
      "severity": "warning",
      "message": "注記［＃「駅員」の左に「えきいん」のルビ］は変換できません。文字の左に付くルビの注釈がありません。元の書き方は、情報 aozora_note として残しました",
      "path": "雨の駅.txt",
      "range": {
        "start": {
          "offset": 186,
          "line": 7,
          "column": 4
        },
        "end": {
          "offset": 243,
          "line": 7,
          "column": 23
        }
      },
      "data": {
        "note": "［＃「駅員」の左に「えきいん」のルビ］"
      }
    }
  ]
}
```

#### 出力先と、失敗したとき

出力先には、空のフォルダか、まだないフォルダを指定する。上書きする指定はない。同じ作品を取り込み直すときは、前の出力先を消すか、別のフォルダを指定する。

元のファイルを開けないときと、UTF-8 としても Shift_JIS としても読めないときは、エラーを1件報告し、何も書き出さない（終了コード 1）。件数はどれも 0 になる。書き出しが途中で失敗したときは、そのコマンドが作ったファイルとフォルダを消してから、理由を出して終わる（終了コード 2）。前からあった空のフォルダは残る。消せなかったものがあれば、理由にそのパスを示す。

#### 取り込んだ後に確かめること

- アクセント分解（`〔e'tiquette〕` のような書き方）のうち、`l'` や `s,` などの18組は、アポストロフィーや読点と見分けが付かないので置き換えない。報告もしないので、底本と比べて手で直す。組の一覧は、対応表の「アクセント分解の表」の節にある。
- 取り込んだ作品を配るときは、front matter の `aozora_colophon` にある底本、入力者、校正者などの情報を残す。
- 作品の著作権が残っていないかは、利用者が確かめる。`import` は確かめない。著作権の残っている作品を配れるかどうかも、利用者が確かめる。

### 終了コード

| 終了コード | 意味 |
|---|---|
| `0` | エラーの報告がない（警告はあってもよい） |
| `1` | エラーの報告が1件以上ある |
| `2` | 処理を実行できない |

終了コード 2 になるのは、次の場合である。

- 引数の誤り（`kotomaki` だけで実行した場合を含む）
- 対象がない
- 権限がないなどの理由で、対象か、`kotomaki.toml` を探すフォルダを調べられない
- 対象が根より下のリンクを通るか、根から対象までの名前が Unicode の文字列にできない
- `kotomaki.toml` が見つからないか、読めないか、リンクになっている
- `--edition` の名前の出力の設定がない（使える名前が表示される）
- 対象が本文に含まれない（理由が表示される）
- `import` の元のファイルがないか、フォルダである
- `import` の出力先に中身があるか、出力先がフォルダでないか、調べられない
- `import` が作品のファイルを書き出せない
- 結果を書き出せない

`--help` と `--version` は、終了コード 0 で終わる。`list` と `check` の終了コードは、対象で絞った後の報告で決まる。

次の場合は、終了コード 2 にならない。

- フォルダを開けても、中のファイルの一覧を取得できないときは、`layout/unreadable-folder` のエラーが報告され、終了コード 1 で終わる。ただし、根より下にあるそのフォルダの中のものを対象にしたときは、終了コード 2 で終わる。
- `check` で本文のファイルを開けないときは、`body/unreadable-file` のエラーが報告され、ほかのファイルの検査は続く。`list` は本文の中身を読まないので、本文のファイルに読む権限がなくてもエラーにならない。
- `kotomaki.toml` に `layout/config-` で始まる種別のエラーがあるときは、対象が本文に含まれなくても（リンクを通る対象を除く）、`--edition` の名前の出力の設定がなくても、終了コード 1 で終わる。設定を先に読むためである。

### 標準出力と標準エラー出力

| 場合 | 標準出力 | 標準エラー出力 |
|---|---|---|
| `list`（`text`） | 一覧 | 報告 |
| `list`（`json`） | 一覧と報告を入れた JSON | なし |
| `check`（`text`） | 報告と件数 | なし |
| `check`（`json`） | 報告の JSON | なし |
| `import`（`text`） | 報告、注記の件数、エラーと警告の件数 | なし |
| `import`（`json`） | 件数と報告を入れた JSON | なし |
| 終了コード 2 | なし | 理由 |

`kotomaki` だけで実行したときは、ヘルプが標準エラー出力に出る。

`kotomaki.toml` のエラーが報告されるとき、`list` は終了コード 1 で終わる。一覧を出すかどうかは、エラーの種別で決まる。

- `layout/config-syntax`、`layout/config-not-utf8`、`layout/config-type`、`layout/config-value` のときは、一覧を出さず、`kotomaki.toml` の報告だけを出す。
- `layout/edition-path-absolute` と `layout/edition-file-missing` のときは、問題のあるファイルを列に加えずに一覧を出し、エラーも報告する。`list` が調べるのは `--edition` で選んだ出力の設定のパスだけなので、`--edition` を付けなければ、この2つは報告されない。

## 機械で読む形式（JSON）

`--format json` を付けると、標準出力に1つの JSON の値が UTF-8（BOM なし）で出る。`check` は `version` と `reports` を出し、`list` はそれに `files` を、`import` は `counts` を加えて出す。`import` の例は「import」の節にある。

```console
$ kotomaki list 020_第一章/010_出会い.md --edition 文庫 --format json
{
  "version": 1,
  "files": [
    {
      "path": "020_第一章/010_出会い.md",
      "rules": [
        {
          "path": "_kotomaki.rules",
          "origin": "folder"
        },
        {
          "path": "人物.rules",
          "origin": "folder",
          "included_from": "_kotomaki.rules"
        },
        {
          "path": "020_第一章/_kotomaki.rules",
          "origin": "folder"
        },
        {
          "path": "判型/文庫.rules",
          "origin": "edition"
        }
      ],
      "css": [
        {
          "path": "_kotomaki.css",
          "origin": "folder"
        },
        {
          "path": "../共通/文庫.css",
          "origin": "edition"
        }
      ]
    }
  ],
  "reports": []
}
```

次は、前の節の `check` の例と同じ原稿を JSON で出した例である。

```console
$ kotomaki check --format json
{
  "version": 1,
  "reports": [
    {
      "code": "layout/uneven-digits",
      "severity": "warning",
      "message": "番号の桁数がそろっていません（1桁: 2_再会.md、2桁: 10_別れ.md）",
      "path": "030_第二章",
      "related": [
        {
          "path": "030_第二章/2_再会.md",
          "message": "1桁の番号"
        },
        {
          "path": "030_第二章/10_別れ.md",
          "message": "2桁の番号"
        }
      ]
    },
    {
      "code": "layout/edition-file-missing",
      "severity": "error",
      "message": "注釈のファイル「判型/文庫.rules」がありません",
      "path": "kotomaki.toml",
      "range": {
        "start": {
          "offset": 66,
          "line": 6,
          "column": 9
        },
        "end": {
          "offset": 87,
          "line": 6,
          "column": 22
        }
      }
    }
  ]
}
```

`list` と `check` のパスは、どれも根からの相対パスで、区切りは `/`、文字はディスク上の名前のとおりである。根そのものは `.`、根の外は `../` で始まる。`import` の報告の `path` は、元のファイルのファイル名だけである。

### 項目

| 場所 | 項目 | 必須 | 内容 |
|---|---|---|---|
| 出力の全体 | `version` | ○ | 形式の版。整数で、今は `1` |
| 出力の全体 | `reports` | ○ | 報告の配列。報告がなければ空の配列 |
| 出力の全体 | `counts` | `import` だけ | `converted`、`kept_as_info`、`reported_only` の件数（「import」の節） |
| 出力の全体 | `files` | `list` だけ | 本文のファイルの配列。文書の中の順。`kotomaki.toml` に `layout/config-` で始まる種別のエラーがあるときは空の配列 |
| `files` の要素 | `path` | ○ | 本文のファイル |
| `files` の要素 | `rules`、`css` | ○ | 注釈と CSS の継承の列。空でも省かない |
| 列の要素 | `path` | ○ | 注釈か CSS のファイル |
| 列の要素 | `origin` | ○ | `folder`（フォルダの継承）か `edition`（出力の設定）。取り込まれたファイルは、取り込みの元をたどった先の `_kotomaki.rules` か出力の設定のファイルと同じ値 |
| 列の要素 | `included_from` | − | このファイルを直接取り込んでいるファイル。`rules` の列で、取り込まれたファイルにだけ付く |
| 報告 | `code` | ○ | 報告の種別。`<区分>/<名前>` の形 |
| 報告 | `severity` | ○ | `error` か `warning` |
| 報告 | `message` | ○ | 人が読む日本語の説明 |
| 報告 | `path` | ○ | 問題のあるファイルかフォルダ |
| 報告 | `range` | − | ファイルの中の範囲。`start` と `end` を持つ。ファイルやフォルダの全体についての報告では省く |
| 報告 | `related` | − | 関係するほかの場所の配列。要素は `path`、`message` と、省ける `range` を持つ |
| 報告 | `data` | − | 道具が使う付加の情報のオブジェクト。項目は種別ごとに決まる |

`rules` の列には取り込まれたファイルも要素として入るので、要素の数は層の数（`_kotomaki.rules` と出力の設定の `rules` の数）と一致しないことがある。

### 位置

`start` と `end` は、次の3つの項目を持つ。

| 項目 | 数え方 |
|---|---|
| `offset` | ファイルの先頭からの UTF-8 のバイト数。0 から数える。BOM と改行コードも数える |
| `line` | 行の番号。1 から数える。LF、CRLF、単独の CR を、それぞれ1つの改行とする |
| `column` | 行の中の Unicode スカラー値の番号。1 から数える。ファイルの先頭の BOM は数えない |

`import` の報告の `offset` は、元のファイルのバイト数である。Shift_JIS のファイルでは Shift_JIS のバイトで数える。`line` と `column` の数え方は、上の表と同じである。`import/undecodable` は、読めなかった最初のバイトの位置を指し、`start` と `end` が同じになる。

`end` の位置の文字は、範囲に含まない。1つの位置を指す報告では、`start` と `end` が同じになる。UTF-8 として読めない本文のファイルと `kotomaki.toml` についての報告では、`range` を省く。`rules/invalid-utf8` は、読めなかった最初のバイトの位置を指し、`start` と `end` が同じになる。

### version の規則

- 項目や、`origin`・`code` などの値の種類を足すときは、`version` を変えない。読む側は、知らない項目を無視する。
- 項目を削るか、名前か意味を変えるときは、`version` を1つ増やす。

## 報告の種別

種別の区分は、プロジェクトの構成についての `layout`、本文についての `body`、注釈ファイルについての `rules`、青空文庫の取り込みについての `import` の4つである。

### layout

区分が `layout` の種別は、次の15種である。

| `code` | 重要度 | 意味 | `path` | `related`・`data` |
|---|---|---|---|---|
| `layout/config-syntax` | エラー | `kotomaki.toml` が TOML として読めない。最初の誤りだけを報告する | `kotomaki.toml` | `data.detail` に英語の説明 |
| `layout/config-not-utf8` | エラー | `kotomaki.toml` が UTF-8 でない | `kotomaki.toml` | なし |
| `layout/config-type` | エラー | 値の型が違う | `kotomaki.toml` | なし |
| `layout/config-value` | エラー | `reading` が知らない値。出力の設定の `name` がないか、空か、重複している | `kotomaki.toml` | 重複のとき、`related` に先に書かれた同じ名前の位置 |
| `layout/config-unknown-key` | 警告 | 知らない項目がある | `kotomaki.toml` | なし |
| `layout/edition-path-absolute` | エラー | 出力の設定のパスが絶対パスである | `kotomaki.toml` | なし |
| `layout/edition-file-missing` | エラー | 出力の設定のパスのファイルがない | `kotomaki.toml` | なし |
| `layout/nested-project` | 警告 | サブフォルダに別の `kotomaki.toml` があるので、本文に含めない | そのサブフォルダ | なし |
| `layout/unreadable-folder` | エラー | フォルダを読めない | そのフォルダ | なし |
| `layout/not-nfc` | 警告 | 名前が Unicode 正規化形式 C（NFC）でない。本文には含める | そのファイルかフォルダ | なし |
| `layout/case-conflict` | 警告 | 大文字と小文字だけが違う名前が同じフォルダにあり、Windows では一緒に置けない。名前ごとに1件 | そのファイルかフォルダ | `related` に相手の名前 |
| `layout/misnamed-file` | 警告 | `_kotomaki.rules` か `_kotomaki.css` と大文字と小文字だけが違うので、継承に使わない | そのファイル | なし |
| `layout/not-unicode` | エラー | Unicode の文字列にできない名前がある。フォルダごとに1件 | その名前を含むフォルダ | なし |
| `layout/link` | 警告 | シンボリックリンクかジャンクションをたどらない | そのリンク | なし |
| `layout/uneven-digits` | 警告 | 名前の頭の番号（半角数字）の桁数がそろっていない。フォルダごとに1件 | そのフォルダ | `related` に、桁数ごとの最初の名前 |

`range` が付くのは、`kotomaki.toml` についての種別のうち、`config-not-utf8` を除くものである。

`not-nfc`、`case-conflict`、`uneven-digits` は、本文のファイルと、中に本文のファイルがあるフォルダの名前だけを調べる。

### body

区分が `body` の種別は、次の20種である。`check` だけが報告する。`path` は、どれも問題のある本文のファイルである。

| `code` | 重要度 | 意味 | `related`・`data` |
|---|---|---|---|
| `body/invalid-utf8` | エラー | 本文のファイルを UTF-8 として読めない | `data.offset` に、読めなかった最初のバイトの位置 |
| `body/unreadable-file` | エラー | 権限がないなどの理由で、本文のファイルを開けない | なし |
| `body/front-matter-invalid` | エラー | front matter を読めない。本文は検査する | なし |
| `body/format-emphasis` | 警告 | 強調、太字、打ち消し線がある。`これは**「重要」**です` のように、太字や打ち消し線にならずに文字として残った `**` と `~~` の組も含む | なし |
| `body/format-class` | 警告 | クラスの指定（`{.class}`）がある | なし |
| `body/format-html` | 警告 | HTML ブロックか HTML のタグがある。HTML のコメントと、画像の代替テキストの中のタグも含む | なし |
| `body/format-instruction` | 警告 | `ruby` や `class` のような、見た目を指示する名前の属性がある | なし |
| `body/attribute-malformed` | 警告 | 波括弧の指定を読めない、同じ名前の属性が1つの指定の中で重なっている、1つの図に固定ID が2つ以上ある、のどれか | なし |
| `body/setext-heading` | 警告 | 見出しを、次の行の `=` か `-` の下線で書いている | なし |
| `body/indented-code` | 警告 | コードブロックを、字下げだけで書いている | なし |
| `body/trailing-space-break` | 警告 | 改行を、行末の2つ以上の空白で書いている | なし |
| `body/unknown-alert` | 警告 | 引用の `[!名前]` を注記として読めない。注記の種類は `NOTE`、`TIP`、`IMPORTANT`、`WARNING`、`CAUTION` の5つ | なし |
| `body/undefined-link-reference` | 警告 | 参照リンクの定義がない | なし |
| `body/image-not-found` | エラー | 画像のファイルがない | `data.searched-path` に、探したパス |
| `body/image-absolute-path` | 警告 | 画像のパスが絶対パスである。ファイルがあるかどうかは調べない | なし |
| `body/footnote-undefined` | エラー | 脚注の参照に対応する脚注の本文が、同じファイルにない | なし |
| `body/footnote-unused` | 警告 | 脚注の本文を指す参照が、同じファイルにない。同じ名前の本文が2つ以上あるときは、2つ目からも報告する | なし |
| `body/duplicate-id` | エラー | 同じ固定ID が、文書の中に2つ以上ある。書いた箇所ごとに1件 | `related` に、同じ固定ID を書いたほかの箇所。2つ目の箇所からは、`data.suggestion` に代わりの固定ID の候補 |
| `body/unresolved-reference` | エラー | 参照が指す固定ID が、文書の中にない | なし |
| `body/attribute-conflict` | エラー | 同じ語の宣言で、同じ名前の属性の値が違う。宣言ごとに1件 | `related` に、同じ語のほかの宣言 |

`range` は、`invalid-utf8` と `unreadable-file` を除くすべての種別に付く。`related` に入れる箇所は、文書の順に20件までとする。

`data` の項目の意味は、次のとおりである。

| 項目 | 値 | 内容 |
|---|---|---|
| `offset` | 整数 | ファイルの先頭からのバイト数。0 から数える。説明の文に出る「先頭から何バイト目」は 1 から数えるので、`offset` より 1 大きい |
| `searched-path` | 文字列 | 画像のファイルを探した、根からの相対パス |
| `suggestion` | 文字列 | 文書の中で使われていない固定ID。元の固定ID の末尾に `-2` のような番号を付けたもの。本文は書き換えない |

`invalid-utf8` か `unreadable-file` が報告されたファイルの中身は、文書に入らない。そのファイルにある固定ID への参照は、`unresolved-reference` になる。

画像のファイルは、本文のファイルからの相対パスで探し、名前を大文字と小文字まで比べる。次の画像は、ファイルがあっても `image-not-found` になる。

- 根の外にある画像（`../` で根より上に出るパス）
- 根より下のシンボリックリンクかジャンクションになっている画像と、それを通るパスの画像
- 区切りに `\` を使ったパス（`img\a.png`）の画像。区切りは `/` で書く

URL で書いた画像は調べない。

### rules

区分が `rules` の種別は、次の24種である。`check` はすべてを報告し、`list` は「list」の節の6種だけを報告する。`path` は、問題のある注釈ファイルである。取り込めない行と循環の報告では、取り込みの行があるファイルになる。

| `code` | 重要度 | 意味 |
|---|---|---|
| `rules/invalid-utf8` | エラー | 注釈ファイルを UTF-8 として読めない |
| `rules/unreadable-file` | エラー | 注釈ファイルを開けない |
| `rules/syntax` | エラー | 定義の行が文法に合わない（欄の数、使えない記号、エスケープ、後ろのコメントなど） |
| `rules/directive-syntax` | エラー | 指定の行が文法に合わない |
| `rules/name-invalid` | エラー | 定義名、ラベル、属性の名前に使えない文字がある |
| `rules/name-reserved` | エラー | 定義名が予約語（`when`、`speaker`、指示の名前、`priority`）である |
| `rules/regex-syntax` | エラー | 正規表現の書き方に誤りがある |
| `rules/regex-unsupported` | エラー | 正規表現が、使える範囲の外の機能を使っている |
| `rules/unknown-block` | エラー | 知らないブロックの種類の名前がある |
| `rules/unknown-condition` | エラー | 知らない条件のキーか、予約されたキーがある |
| `rules/condition-value` | エラー | 条件の値が形に合わない、一緒に書く条件や部品がない、同じ条件を2回書いている |
| `rules/label-unknown` | エラー | 注釈内容か、引き継いだ属性が、マッチにないラベルを指している |
| `rules/label-duplicate` | エラー | 同じラベルを2回付けている、または繰り返しの中に付けている |
| `rules/attribute-value` | エラー | 指示、情報、優先度の値が形に合わない |
| `rules/attribute-duplicate` | エラー | 同じ名前の属性を2回書いている |
| `rules/empty-match` | エラー | マッチが空で、注釈内容が空でない |
| `rules/self-reference-without-previous` | エラー | 自分の名前を参照しているが、1つ前の定義がない |
| `rules/undefined-name` | エラー | 参照した名前の定義がなく、組み込みの名前でもない |
| `rules/reference-cycle` | エラー | 定義の参照が循環している |
| `rules/include-path` | エラー | 取り込みのパスが絶対パスか、`\` か制御文字を含むか、`.rules` で終わらない |
| `rules/include-missing` | エラー | 取り込み先のファイルがない |
| `rules/include-cycle` | エラー | 取り込みが循環している |
| `rules/no-inherit-ineffective` | 警告 | `@no-inherit` が、効かないファイルに書かれている |
| `rules/no-inherit-duplicate` | 警告 | 1つのファイルに `@no-inherit` が2回以上ある。2つ目からを報告する |

`range` は、`unreadable-file` を除くすべての種別に付く。`data` はない。`related` が付くのは、次の場合である。

| `code` | `related` |
|---|---|
| `rules/include-cycle` | 循環する取り込みの行 |
| `rules/reference-cycle` | 循環する定義と、この誤りが起きる最初の本文のファイル |
| `rules/undefined-name`、`rules/self-reference-without-previous` | この誤りが起きる最初の本文のファイル |
| `rules/label-unknown`（引き継いだ属性のラベルがないとき） | この誤りが起きる最初の本文のファイル |

### import

区分が `import` の種別は、次の13種である。`import` だけが報告する。`path` は、どれも元のファイルのファイル名である。

| `code` | 重要度 | 意味 | `related`・`data` |
|---|---|---|---|
| `import/undecodable` | エラー | 元のファイルを UTF-8 としても Shift_JIS としても読めない | なし |
| `import/unreadable-file` | エラー | 権限がないなどの理由で、元のファイルを開けない | なし |
| `import/missing-title` | 警告 | 表題が見つからない | なし |
| `import/missing-author` | 警告 | 著者が見つからない | なし |
| `import/missing-colophon` | 警告 | 末尾の底本などの情報が見つからない | なし |
| `import/unknown-header` | 警告 | 冒頭の記載の行の項目が決まらない。`aozora_header` に残す。1行につき1件 | なし |
| `import/unsupported-note` | 警告 | 対応表で変換しないと定めた注記（2行以上の見出しを含む） | `data.note` |
| `import/unknown-note` | 警告 | 書式を読めない注記 | `data.note` |
| `import/no-target` | 警告 | 対象を決められない注記 | `data.note` |
| `import/unpaired-note` | 警告 | 開始と終了が対応しない注記 | `data.note` |
| `import/unknown-gaiji` | 警告 | 文字が決まらない外字。本文には `〓` を置く | `data.note` |
| `import/ruby` | 警告 | 付けられないルビ（読みが空か `\|` を含む、付ける文字がない、前が記号か数字） | `data.note` |
| `import/unclosed-mark` | 警告 | 閉じていない `［＃` か `《` | `data.note` |

`data.note` は、元の注記かルビの書き方（文字列）である。`range` は、`unreadable-file` と `missing-` で始まる3種を除くすべての種別に付く。
