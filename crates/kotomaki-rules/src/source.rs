//! 注釈ファイルを読む口と、include のパスの解決。

use std::fs;
use std::io;

use kotomaki_core::project::Project;
use kotomaki_core::report::ProjectPath;

pub use kotomaki_core::project::ResolveError;

/// 注釈ファイルを読み、include のパスを解決する口。
pub trait RuleSource {
    /// ファイルの中身を読む。
    fn read(&self, path: &ProjectPath) -> io::Result<Vec<u8>>;

    /// `folder` からの相対パスが指すファイルを探す。
    fn resolve(&self, folder: &ProjectPath, relative: &str) -> Result<ProjectPath, ResolveError>;
}

/// プロジェクトのファイルを読む口。
pub struct FsRuleSource<'a> {
    project: &'a Project,
}

impl<'a> FsRuleSource<'a> {
    /// `project` のファイルを読む口を作る。
    pub fn new(project: &'a Project) -> Self {
        Self { project }
    }
}

impl RuleSource for FsRuleSource<'_> {
    fn read(&self, path: &ProjectPath) -> io::Result<Vec<u8>> {
        fs::read(self.project.real_path(path))
    }

    fn resolve(&self, folder: &ProjectPath, relative: &str) -> Result<ProjectPath, ResolveError> {
        self.project.resolve_file(folder, relative)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_inside_and_outside_the_root_are_resolved_and_read() {
        let temp = tempfile::tempdir().unwrap();
        let base = fs::canonicalize(temp.path()).unwrap();
        let root = base.join("作品");
        fs::create_dir_all(root.join("本文")).unwrap();
        fs::create_dir(base.join("共通")).unwrap();
        fs::write(root.join("kotomaki.toml"), "").unwrap();
        fs::write(root.join("人物.rules"), "根の中").unwrap();
        fs::write(base.join("共通").join("用語.rules"), "根の外").unwrap();
        let project = Project::open(&root).unwrap();
        let source: &dyn RuleSource = &FsRuleSource::new(&project);
        let folder = ProjectPath::new("本文");

        for (relative, path, content) in [
            ("../人物.rules", "人物.rules", "根の中"),
            ("../../共通/用語.rules", "../共通/用語.rules", "根の外"),
        ] {
            let resolved = source.resolve(&folder, relative).unwrap();
            assert_eq!(resolved.as_str(), path);
            assert_eq!(source.read(&resolved).unwrap(), content.as_bytes());
        }

        let absolute = base.join("共通").join("用語.rules");
        for (relative, error) in [
            ("ない.rules", ResolveError::Missing),
            (absolute.to_str().unwrap(), ResolveError::Absolute),
            ("..\\人物.rules", ResolveError::Backslash),
        ] {
            assert_eq!(source.resolve(&folder, relative), Err(error), "{relative}");
        }
        let missing = source.read(&ProjectPath::new("ない.rules")).unwrap_err();
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
    }
}
