#!/usr/bin/env bash
# 公開する版がまだ crates.io に無い crate の名前を、1行に1つ出力する。
# crates.io に名前が無い crate があれば失敗する。Trusted Publishing では最初の版を公開できないため。
set -euo pipefail

crates=$(cargo metadata --no-deps --format-version 1 --locked |
  jq -r '.packages[] | select(.publish != []) | "\(.name) \(.version)"')

missing=0
while read -r name version; do
  if ((${#name} < 4)); then
    echo "::error::$name: 3文字以下の名前には対応していない" >&2
    exit 1
  fi
  body=$(mktemp)
  status=$(curl -sS --retry 3 -o "$body" -w '%{http_code}' \
    "https://index.crates.io/${name:0:2}/${name:2:2}/$name")
  case $status in
    200)
      if jq -e --arg v "$version" 'select(.vers == $v)' "$body" >/dev/null; then
        echo "$name $version は公開済み" >&2
      else
        echo "$name"
      fi
      ;;
    404 | 410 | 451)
      echo "::error::$name は crates.io に無い。最初の版は手元から公開し、Trusted Publishing を設定する（doc/crates-io-publish.md）" >&2
      missing=1
      ;;
    *)
      echo "::error::$name: crates.io の索引が $status を返した" >&2
      exit 1
      ;;
  esac
done <<<"$crates"
exit "$missing"
