# crates.io への公開

GitHub Actions（`.github/workflows/crates-io.yml`）が全 crate を crates.io に公開し、`v{版}` のタグを付ける。認証には crates.io の Trusted Publishing を使うので、トークンを GitHub に保存しない。

## 最初の設定

crate ごとに、crates.io で1回だけ設定する。crate の Settings にある Trusted Publishing で GitHub を選び、次の値を入れる。

| 項目 | 値 |
|---|---|
| Repository owner | `ekicyou` |
| Repository name | `kotomaki` |
| Workflow filename | `crates-io.yml` |
| Environment | `crates-io` |

GitHub の Environment `crates-io` は、最初の公開のときに自動で作られる。公開の前に承認を挟みたいときは、リポジトリの Settings → Environments で `crates-io` に Required reviewers を設定する。

## 公開の手順

Claude Code で `/release` を打つと、次の手順をまとめて実行する。版を指定するときは `/release 0.1.0` のように打つ。

1. `Cargo.toml` の `[workspace.package]` の `version` を上げ、`Cargo.lock` も更新して、PR で main に入れる。
2. Actions の画面で `crates.io` を main に対して手動実行し、`publish` をオンにする。公開が終わると、そのコミットに `v{版}` のタグが付く。

main のコミットに版と同じ名前のタグ（版が `0.0.2` なら `v0.0.2`）を付けて push しても、同じように公開される。Claude Code のクラウドのセッションからはタグを push できないので、`/release` は手動実行を使う。

Actions は公開の前に、コミットが main の履歴にあること、全 crate の版がそろっていてタグと食い違わないこと、整形・clippy・テスト・公開の予行が成功することを確かめる（job `verify`、Linux）。job `test-windows` は、Windows でも同じテストを動かす。どちらかが失敗すると公開しない。

公開せずに検査だけを試すときは、`publish` をオフにして手動実行する。このときも `verify` と `test-windows` の両方が動く。

## 途中で失敗したとき

失敗した job を再実行する。公開済みの crate は飛ばし、残りだけを公開する。コードや設定の誤りが原因なら、直してから次の版で公開する。

## crate を増やすとき

Trusted Publishing では、新しい名前の最初の版を公開できない。最初の版だけを手元の PC から `cargo publish -p <crate 名> --locked` で公開し、上の「最初の設定」を行う。設定しないまま新しい crate を含む版を公開しようとすると、公開の前に失敗する。crates.io に公開しない crate には、`Cargo.toml` に `publish = false` を書く。
