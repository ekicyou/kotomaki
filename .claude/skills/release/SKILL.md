---
name: release
description: 'Run one release of kotomaki without stopping for approval: version bump (+0.0.1 or the given version) → local checks → version-bump PR → squash merge → start the GitHub Actions run that publishes every crate to crates.io and tags v{version} → watch it → confirm on crates.io → report. Resumes a release that stopped halfway. Stops only on a failed check, a red run, a state the procedure does not cover, or a refused command. Use when: /release, /release 0.1.0, リリースを打つ, crates.io に新しい版を公開する, 途中で止まったリリースを続ける. DO NOT USE FOR: changing the publish workflow, publishing the first version of a new crate (doc/crates-io-publish.md), completing an ordinary spec (kiro-complete).'
disable-model-invocation: true
argument-hint: '[X.Y.Z] (省略すると、今の版の3つ目の数字に1を足す)'
---

# release — 言巻のリリース1回分

版を上げて main に入れ、GitHub Actions（`.github/workflows/crates-io.yml`）の公開を起動する。公開と `v{版}` のタグ付けは Actions が行う。仕組みと crates.io 側の設定は `doc/crates-io-publish.md` にある。

開発者が `/release` を打ったことを、版上げの PR のマージと公開の起動の承認とみなす。順調に進む間は承認を求めない。

## 約束

- 手元から `cargo publish` しない（予行の `--dry-run` は除く）。
- 手元からタグを push しない。付いたタグを消さない、動かさない。`--force` を使わない。main に直接 push しない。
- リリースの途中で、版以外のコード、ワークフロー、スクリプトを直さない。直す必要が見つかったら止まって報告する。
- push、PR の作成、マージ、公開の起動は、1回の呼び出しに1つのコマンドだけを書く。
- 許可の判定にコマンドを断られたら、言い換えも迂回もせず、コマンドと理由を示して止まる。
- 各段の「判定」に当たらなければ、そこで止まる。確かめていないことを成功と書かない。

コマンドは REST（`gh api`）で書いてあり、クラウドでも PC でも同じものを使う。`{repo}` は `ekicyou/kotomaki`、`{枝}` は `git branch --show-current`、`{版}` は出す版に置き換える。シェルは Bash を使い、`.github/scripts/unpublished-crates.sh` のために `jq` が要る。無ければ、入れるよう頼んで止まる。

## 段1：始める場所を決める

1. `{枝}` が `main` なら止まる。`git status --porcelain` が0行でなければ止まる。ただし、版上げの途中（`Cargo.toml` と `Cargo.lock` の版だけの変更）なら、段2の判定から続ける。
2. `git fetch origin main` の後、`git merge --no-edit origin/main` で取り込む。衝突したら `git merge --abort` して止まる。
3. この枝の開いている PR を読む。題が `chore(release): v{版}` なら、段3の検査からやり直して段4へ進む。別の PR なら止まる。
   ```bash
   gh api 'repos/{repo}/pulls?head=ekicyou:{枝}&state=open' --jq '.[] | [.number, .title, .head.sha] | @tsv'
   ```
4. `git diff --stat origin/main HEAD` が空でなければ、main に無い変更が枝にある。版上げのコミットだけなら段3から続け、ほかの変更があれば止まる。
5. main の版が公開済みかを確かめる。
   ```bash
   .github/scripts/unpublished-crates.sh
   ```
   終了コードが0でなければ止まる。crates.io に無い crate があるときは、`doc/crates-io-publish.md` の「crate を増やすとき」を案内する。
6. 出力とタグの有無（`git ls-remote --tags origin 'refs/tags/v{main の版}'`）から、始める段を決める。

   | 未公開の crate | main の版のタグ | 始める段 |
   |---|---|---|
   | なし | どちらでも | 段2（新しいリリース）。引数が無く、main の版がこの会話で出した版なら、すでに終わっているので段6の報告だけを行う |
   | あり | なし | main に `chore(release): v{main の版}` のコミットがあれば段5。無ければ止まる |
   | あり | あり | 段6（公開の実行を見る。タグの push で始まった実行は `event=push` で探す） |

   `{main の版}` と違う版が引数で指定されていて、始める段が5か6になるときは、前のリリースが終わっていないことを示して止まる。

## 段2：版を上げる

1. 版を決める。引数があればその版（頭の `v` は外す）、無ければ今の版の3つ目の数字に1を足す。数字3つを点でつないだ形で、今の版より大きいこと。`v{版}` のタグがすでにあれば止まる。
2. ルートの `Cargo.toml` の `[workspace.package]` の `version` を直す。`[workspace.dependencies]` に言巻の crate の `version` があれば、それも同じ版に直す。
3. `cargo update --workspace` で `Cargo.lock` をそろえる。

判定：`git diff --name-only` が `Cargo.toml` と `Cargo.lock` だけで、差分が版の行だけ。`cargo metadata --no-deps --format-version 1 --locked` で読んだ、公開する全 crate の版が `{版}`。

## 段3：手元で確かめる

```bash
cargo fmt --all -- --check
```
```bash
cargo clippy --workspace --all-targets --locked -- -D warnings
```
```bash
cargo test --workspace --locked
```
```bash
cargo publish --workspace --dry-run --locked --allow-dirty
```

判定：すべて終了コード0。`.github/scripts/unpublished-crates.sh` が、公開する全 crate の名前を出す。

## 段4：版上げの PR を main に入れる

1. `Cargo.toml` と `Cargo.lock` を名前を挙げて `git add` し、題 `chore(release): v{版}` でコミットする。
2. `git push -u origin {枝}` で push する。
3. 本文をスクラッチのファイルに書き、PR を作る。本文には版、前の版からの変更の一覧（`git log --first-parent --format='- %s'` で、前の `chore(release)` のコミットか、無ければ前のタグの後から）、段3の結果を書く。
   ```bash
   gh api repos/{repo}/pulls -f title='chore(release): v{版}' -f head='{枝}' -f base=main -F body=@{本文のファイル} --jq .number
   ```
4. PR のファイルが `Cargo.toml` と `Cargo.lock` だけであることを確かめる。
   ```bash
   gh api 'repos/{repo}/pulls/{番号}/files?per_page=100' --jq '.[].filename'
   ```
5. `git fetch origin main` し、段1で取り込んだ後に main が進んでいたら、取り込んで段3をやり直し、push する。
6. PR に付いた検査があれば、すべて成功するまで待つ。失敗したら止まる。
7. squash マージする。題を固定するのは、段1がこの題のコミットを探すため。
   ```bash
   gh api -X PUT repos/{repo}/pulls/{番号}/merge -f merge_method=squash -f sha={HEAD の SHA} -f commit_title='chore(release): v{版} (#{番号})'
   ```

判定：`gh api repos/{repo}/pulls/{番号} --jq '[.merged, .merge_commit_sha] | @tsv'` が `true` で始まる。

## 段5：公開を起動する

1. `git fetch origin main` の後、版上げのコミットを探す。1行だけ見つかること。
   ```bash
   git log origin/main --first-parent --format='%H %s' | grep -F 'chore(release): v{版} '
   ```
2. `git show origin/main:Cargo.toml` の版が `{版}` で、`git ls-remote --tags origin refs/tags/v{版}` が0行であること。
3. `git rev-parse origin/main` を `{sha}` とする。`{sha}` が版上げのコミットでなければ、後から入ったコミットの題を報告に書く（それも含めて公開される）。
4. `{sha}` の公開がすでに起動していないかを、段6の1のコマンドで確かめる。題が `公開` の実行があれば、起動せずに段6へ進む。
5. 起動する。
   ```bash
   gh api -X POST repos/{repo}/actions/workflows/crates-io.yml/dispatches -f ref=main -F 'inputs[publish]=true'
   ```

判定：終了コード0。

## 段6：公開を見届けて報告する

1. 題が `公開` の実行を探す。`{id}` はその番号。起動から数分たっても見つからなければ止まる。
   ```bash
   gh api 'repos/{repo}/actions/workflows/crates-io.yml/runs?event=workflow_dispatch&head_sha={sha}&per_page=10' --jq '.workflow_runs[] | [.id, .display_title, .status, .conclusion, .html_url] | @tsv'
   ```
2. 終わるまで、裏で待つ。
   ```bash
   until [ "$(gh api repos/{repo}/actions/runs/{id} --jq .status)" = completed ]; do sleep 20; done; gh api repos/{repo}/actions/runs/{id} --jq .conclusion
   ```
   `waiting` のまま進まないときは、Environment `crates-io` の承認待ちである。URL を示して、開発者に承認を頼む。
3. 成功したら、main の版が `{版}` の作業木で `.github/scripts/unpublished-crates.sh` を実行する。判定：終了コード0で、出力が0行。`git ls-remote --tags origin refs/tags/v{版}` が `{sha}` を返す。
4. 失敗したら、失敗した job と記録を読み、次の表に当てはめて止まる。再実行するかは開発者が決める。

   | 失敗した所 | 公開の状態 | 次にすること |
   |---|---|---|
   | `verify`、`test-windows` | 何も公開していない | 一時的な失敗なら再実行する。コードや設定の誤りなら、直して次の版を出す |
   | `publish` の認証 | 何も公開していない | crates.io の Trusted Publishing の設定を `doc/crates-io-publish.md` の表と照らし、直してから再実行する |
   | `publish` の公開の途中 | 一部だけ公開済みのことがある | 再実行する。公開済みの crate は飛ばされる |
   | `tag` | 全部公開済み | 再実行する |

   ```bash
   gh api -X POST repos/{repo}/actions/runs/{id}/rerun-failed-jobs
   ```

報告には、版、公開した crate と URL（`https://crates.io/crates/{crate}/{版}`）、PR、タグ、実行の URL、前の版からの変更の一覧を書く。途中で止まったときは、1行目を「リリース未完了: v{版}（止まった段と理由）」とし、公開済みの crate と残っている crate、次に誰が何をするかを書く。続きは同じ枝で `/release {版}` を打てば再開できる。
