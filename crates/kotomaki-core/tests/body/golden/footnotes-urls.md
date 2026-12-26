# 脚注 {#notes}[^注]

複数の参照[^注]と[^Note]、*強調の中[^注]*、続けて[^注][^無い]。英語 word[^注]
next と、[リンクの中[^無い2]](a.md)と![代替[^無い]](a.png)。

参照の後の波括弧[^注]{読み=x}と[^無い]{読み=x}と[^注]{#after}は、語の属性にしない。

参照でないもの：\[^注]、`[^注]`、[^注](a.md)、[^]、[^改
行]、[^注][ない定義]。

| セル[^注] | [^a\|b] | [^無い3] |
|-----------|---------|----------|

全角で終わる：https://example.com/a?b=c&d=e#fです。https://example.com/、（https://example.com/b）「http://example.com」。

半角で終わる：(https://example.com/a_(b)), "https://example.com/c"; https://example.com/d... https://example.com/e
<https://example.com/f> <b>https://example.com/g</b>

記号を含む：https://example.com/_a_/\*b?c&amp;d と **https://example.com/h** と https://example.com/{id}/x と[https://example.com/i]{読み=れい}とhttps://example.com/j{#url}とhttps://example.com/k[^無い4]。

URL にしないもの：`https://example.com`、[https://example.com](b.md)、「https://」、xhttps://example.com、https\://example.com。

[^注]: 最初の本文 https://example.com/l。[^注]
[^note]: 大文字と小文字は同じ名前
[^a|b]: セルから参照

> [^注]: 2つ目の本文
