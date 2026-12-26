# [見出しのリンク](a.md) と `code` <b>

リンクは[文字](他のファイル.md "題")、[定義]、[名前][定義]、[定義][]、<https://example.com/a_b_c?x=1#y>、<who@example.com>。

[文書の中](#intro)と[](#fig-図)と[定義で指す][参照]は参照、[ほかのファイル](010.md#intro)と[先頭](#)はリンク。

[\*端の*エスケープ*\*](x.md)\*と、[a
b](y.md)
c。

`` 中の`記号` ``と` 空白 `、`行を
またぐ code`、日本
`code`
word。

図は![*強調*と`code`と\*と[文字](x.md)と<b>タグ</b>と
続く行](../img/%E5%9B%B3%201.png "画像の題")の位置、![][絵]、![絵][]、![](https://example.com/a.png)、![](/a.png)、![](..\\a.png)。

[<i>前![図](a.png)</i>](b.md)[![図](a.png)](#fig)

word
<br>
<!-- 注 -->
word<span
class="a">和文</span>

- 項目の[リンク](a.md)<br/>
  ![図](a.png)

| `a\|b` | [c\|d](e.md) |
|--------|--------------|
| <u>f</u> | ![g\|h](i.png)j |

[定義]: ref.md '定義の題'
[参照]: #intro
[絵]: <img/a b.png>
