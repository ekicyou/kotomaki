//! 根からの相対パスと、その順番。

use std::cmp::Ordering;

use serde::Serialize;

const ROOT: &str = ".";
const UP: &str = "..";

/// 根からの相対パス。区切りは `/`、根そのものは `.`、根の外は `../` で始まる。
///
/// 要素ごとに、名前をコードポイント順で比べて並べる。根が最初になる。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct ProjectPath(String);

impl ProjectPath {
    /// 根そのもの。
    pub fn root() -> Self {
        Self(ROOT.to_owned())
    }

    /// `/` 区切りの相対パスから作る。空の要素と `.` を除き、`..` は前の要素と打ち消す。
    ///
    /// `/` で始まる文字列は渡さない。絶対パスかどうかは、呼ぶ側が先に調べる。
    pub fn new(path: &str) -> Self {
        let mut elements: Vec<&str> = Vec::new();
        for element in path.split('/') {
            match element {
                "" | ROOT => {}
                UP if elements.last().is_some_and(|last| *last != UP) => {
                    elements.pop();
                }
                _ => elements.push(element),
            }
        }
        if elements.is_empty() {
            Self::root()
        } else {
            Self(elements.join("/"))
        }
    }

    /// 下の名前をつないだパス。`new` と同じく、`..` は最後の要素と打ち消す。
    pub fn join(&self, name: &str) -> Self {
        Self::new(&format!("{}/{name}", self.0))
    }

    /// 親のフォルダ。根の親は `None`。`..` で終わるパスは、親の名前がないので `None`。
    pub fn parent(&self) -> Option<Self> {
        self.file_name()?;
        Some(match self.0.rsplit_once('/') {
            Some((parent, _)) => Self(parent.to_owned()),
            None => Self::root(),
        })
    }

    /// 最後の要素の名前。根と、`..` で終わるパスは `None`。
    pub fn file_name(&self) -> Option<&str> {
        self.elements().next_back().filter(|name| *name != UP)
    }

    /// `self` が `folder` そのものか、その下にあるか。
    ///
    /// 根より上のフォルダの名前は分からないので、`本文` は `../作品` の下とみなさない。
    pub fn is_in(&self, folder: &ProjectPath) -> bool {
        let (ups, names) = self.split_ups();
        let (folder_ups, folder_names) = folder.split_ups();
        if folder_names.is_empty() {
            ups <= folder_ups
        } else {
            ups == folder_ups && names.starts_with(&folder_names)
        }
    }

    /// `/` 区切りの文字列。
    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn elements(&self) -> impl DoubleEndedIterator<Item = &str> {
        self.0.split('/').filter(|element| *element != ROOT)
    }

    fn split_ups(&self) -> (usize, Vec<&str>) {
        let ups = self.elements().take_while(|element| *element == UP).count();
        (ups, self.elements().skip(ups).collect())
    }
}

impl Ord for ProjectPath {
    fn cmp(&self, other: &Self) -> Ordering {
        self.elements().cmp(other.elements())
    }
}

impl PartialOrd for ProjectPath {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(text: &str) -> ProjectPath {
        ProjectPath::new(text)
    }

    fn sorted(texts: &[&str]) -> Vec<String> {
        let mut paths: Vec<ProjectPath> = texts.iter().map(|text| path(text)).collect();
        paths.sort();
        paths.iter().map(|path| path.as_str().to_owned()).collect()
    }

    #[test]
    fn new_normalizes_elements() {
        for (input, expected) in [
            ("", "."),
            (".", "."),
            ("./", "."),
            ("本文/010.md", "本文/010.md"),
            ("./本文//./010.md/", "本文/010.md"),
            ("本文/../共通/文庫.css", "共通/文庫.css"),
            ("本文/..", "."),
            ("..", ".."),
            ("../共通/文庫.css", "../共通/文庫.css"),
            ("本文/../../共通", "../共通"),
            ("../共通/../別", "../別"),
            ("../../共通", "../../共通"),
            ("..a/...", "..a/..."),
        ] {
            assert_eq!(path(input).as_str(), expected, "{input:?}");
        }
    }

    #[test]
    fn new_keeps_characters_as_written() {
        let decomposed = "か\u{3099}.md";
        assert_eq!(path(decomposed).as_str(), decomposed);
        assert_ne!(path(decomposed), path("が.md"));
        assert_eq!(path("a\\b.md").as_str(), "a\\b.md");
    }

    #[test]
    fn root_is_dot() {
        assert_eq!(ProjectPath::root().as_str(), ".");
        assert_eq!(ProjectPath::root(), path(""));
    }

    #[test]
    fn join_appends_a_name() {
        assert_eq!(ProjectPath::root().join("本文").as_str(), "本文");
        assert_eq!(path("本文").join("010.md").as_str(), "本文/010.md");
        assert_eq!(path("..").join("共通").as_str(), "../共通");
        assert_eq!(path("本文").join("..").as_str(), ".");
        assert_eq!(ProjectPath::root().join("..").as_str(), "..");
        assert_eq!(path("..").join("..").as_str(), "../..");
    }

    #[test]
    fn parent_and_file_name() {
        for (input, parent, name) in [
            (".", None, None),
            ("010.md", Some("."), Some("010.md")),
            ("本文/序/010.md", Some("本文/序"), Some("010.md")),
            ("../文庫.css", Some(".."), Some("文庫.css")),
            ("..", None, None),
            ("../..", None, None),
        ] {
            let target = path(input);
            assert_eq!(target.parent(), parent.map(path), "{input:?}");
            assert_eq!(target.file_name(), name, "{input:?}");
        }
    }

    #[test]
    fn is_in_compares_whole_elements() {
        for (target, folder, expected) in [
            (".", ".", true),
            ("本文/010.md", ".", true),
            ("本文", "本文", true),
            ("本文/序/010.md", "本文", true),
            ("本文2/010.md", "本文", false),
            ("本文.md", "本文", false),
            (".", "本文", false),
            ("本文", "本文/010.md", false),
        ] {
            assert_eq!(
                path(target).is_in(&path(folder)),
                expected,
                "{target} in {folder}"
            );
        }
    }

    #[test]
    fn is_in_handles_folders_outside_the_root() {
        for (target, folder, expected) in [
            ("..", ".", false),
            ("../共通/文庫.css", ".", false),
            ("../共通/文庫.css", "../共通", true),
            ("../共通/文庫.css", "..", true),
            ("../../共通", "..", false),
            ("../..", "..", false),
            (".", "..", true),
            ("本文/010.md", "..", true),
            ("..", "../..", true),
            ("本文", "../本文", false),
        ] {
            assert_eq!(
                path(target).is_in(&path(folder)),
                expected,
                "{target} in {folder}"
            );
        }
    }

    #[test]
    fn order_puts_shorter_name_first() {
        assert_eq!(
            sorted(&["010_序章.md", "010_序章/020.md", "010_序章"]),
            ["010_序章", "010_序章/020.md", "010_序章.md"]
        );
    }

    #[test]
    fn order_compares_elements_before_separators() {
        assert_eq!(
            sorted(&[
                "010_序章.md",
                "010_序章-2.md",
                "010_序章-2/a.md",
                "010_序章/z.md"
            ]),
            [
                "010_序章/z.md",
                "010_序章-2/a.md",
                "010_序章-2.md",
                "010_序章.md"
            ]
        );
    }

    #[test]
    fn order_follows_code_points() {
        assert_eq!(
            sorted(&["𠮷.md", "！.md", "a.md", "B.md"]),
            ["B.md", "a.md", "！.md", "𠮷.md"]
        );
        assert_eq!(sorted(&["2_a.md", "10_b.md"]), ["10_b.md", "2_a.md"]);
    }

    #[test]
    fn order_puts_root_first() {
        assert_eq!(
            sorted(&["本文", "!.md", "../共通", "-.md", ".", ".."]),
            [".", "!.md", "-.md", "..", "../共通", "本文"]
        );
    }

    #[test]
    fn serializes_as_string() {
        assert_eq!(
            serde_json::to_value(path("本文/010.md")).unwrap(),
            serde_json::json!("本文/010.md")
        );
    }
}
