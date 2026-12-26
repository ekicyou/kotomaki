//! 図：画像だけの行を図にし、続く行をキャプションにする。画像のパスを解決する。

use std::borrow::Cow;

use super::Draft;
use crate::model::ResolvedImagePath;

/// 画像だけの行で始まる段落を、図とキャプションに作り直す。
pub(super) fn read(_source: &str, _draft: &mut Draft) {}

/// 本文のファイル file に書いた画像のパスを解決する。ファイルがあるかどうかは確かめない。
pub(super) fn resolve_path(file: &str, path: &str) -> ResolvedImagePath {
    if path.split_once(':').is_some_and(|(scheme, _)| {
        scheme.len() >= 2 && scheme.bytes().all(|byte| byte.is_ascii_alphanumeric())
    }) {
        return ResolvedImagePath::Url;
    }
    match path.as_bytes() {
        [b'/' | b'\\', ..] => return ResolvedImagePath::Absolute,
        [drive, b':', ..] if drive.is_ascii_alphabetic() => return ResolvedImagePath::Absolute,
        _ => {}
    }
    let folder = file.rsplit_once('/').map_or("", |(folder, _)| folder);
    let decoded = decode_percent(path);
    let mut names: Vec<&str> = Vec::new();
    for name in folder.split('/').chain(decoded.split('/')) {
        match name {
            "" | "." => {}
            ".." if names.last().is_some_and(|last| *last != "..") => {
                names.pop();
            }
            _ => names.push(name),
        }
    }
    ResolvedImagePath::Relative(names.join("/"))
}

/// `%XX` を復号する。UTF-8 にならないときは、書いたとおりの文字列を返す。
fn decode_percent(path: &str) -> Cow<'_, str> {
    if !path.contains('%') {
        return Cow::Borrowed(path);
    }
    let hex = |byte: u8| char::from(byte).to_digit(16);
    let mut decoded = Vec::with_capacity(path.len());
    let mut rest = path.as_bytes();
    while let [first, after @ ..] = rest {
        if let [b'%', high, low, after @ ..] = rest
            && let (Some(high), Some(low)) = (hex(*high), hex(*low))
        {
            decoded.push((high * 16 + low) as u8);
            rest = after;
        } else {
            decoded.push(*first);
            rest = after;
        }
    }
    String::from_utf8(decoded).map_or(Cow::Borrowed(path), Cow::Owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_relative(file: &str, path: &str, expected: &str) {
        assert_eq!(
            resolve_path(file, path),
            ResolvedImagePath::Relative(expected.to_owned()),
            "{file:?} {path:?}"
        );
    }

    #[test]
    fn a_relative_path_starts_from_the_folder_of_the_file() {
        for (file, path, expected) in [
            ("a.md", "x.png", "x.png"),
            ("本文/010.md", "x.png", "本文/x.png"),
            ("本文/010.md", "img/x.png", "本文/img/x.png"),
            ("本文/010.md", "./img/./x.png", "本文/img/x.png"),
            ("本文/010.md", "img//x.png", "本文/img/x.png"),
            ("本文/010.md", "../img/x.png", "img/x.png"),
            ("本文/第1部/010.md", "../../x.png", "x.png"),
            ("本文/010.md", "a/b/../../../x.png", "x.png"),
            ("本文/010.md", "X.PNG", "本文/X.PNG"),
        ] {
            assert_relative(file, path, expected);
        }
    }

    #[test]
    fn a_path_out_of_the_root_starts_with_parent_folders() {
        assert_relative("a.md", "../x.png", "../x.png");
        assert_relative("本文/010.md", "../../../共有/x.png", "../../共有/x.png");
        assert_relative("本文/010.md", "../../a/../../x.png", "../../x.png");
    }

    #[test]
    fn percent_codes_are_decoded_once() {
        for (path, expected) in [
            ("a%20b.png", "a b.png"),
            ("%E5%9b%B3.png", "図.png"),
            ("図%2e%70ng", "図.png"),
            ("%2E%2E/x.png", "../x.png"),
            ("a%2Fb.png", "a/b.png"),
            ("a%2520b.png", "a%20b.png"),
            ("100%.png", "100%.png"),
            ("a%2", "a%2"),
            ("a%G0%+1%図", "a%G0%+1%図"),
            ("%%41", "%A"),
        ] {
            assert_relative("a.md", path, expected);
        }
    }

    #[test]
    fn a_path_that_does_not_decode_to_utf_8_stays_as_written() {
        for path in ["%90%7D.png", "a%20%FF.png"] {
            assert_relative("a.md", path, path);
        }
    }

    #[test]
    fn a_scheme_of_two_or_more_characters_makes_a_url() {
        for path in [
            "https://a.b/c.png",
            "HTTP://a.b/../c.png",
            "data:image/png;base64,AA",
            "x1:y",
        ] {
            assert_eq!(resolve_path("本文/a.md", path), ResolvedImagePath::Url);
        }
        for path in ["図版:1.png", "a-b:c.png", ":x.png", "1:x.png", "a%3Ab.png"] {
            assert!(
                matches!(resolve_path("a.md", path), ResolvedImagePath::Relative(_)),
                "{path:?}"
            );
        }
    }

    #[test]
    fn absolute_paths_are_the_same_on_every_os() {
        for path in [
            "/x.png",
            "//a/x.png",
            "\\\\a\\x.png",
            "\\x.png",
            "C:/x.png",
            "c:x.png",
        ] {
            assert_eq!(
                resolve_path("本文/a.md", path),
                ResolvedImagePath::Absolute,
                "{path:?}"
            );
        }
    }

    #[test]
    fn a_backslash_does_not_separate_folders() {
        assert_relative("本文/a.md", "img\\..\\x.png", "本文/img\\..\\x.png");
        assert_relative("本文/a.md", "..\\x.png", "本文/..\\x.png");
    }
}
