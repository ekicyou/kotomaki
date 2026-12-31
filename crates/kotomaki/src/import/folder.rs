//! 出力先の確認、作品の書き出し、失敗したときの後始末。

use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

const USABLE: &str = "空のフォルダか、まだないフォルダを指定してください";

/// 出力先に中身があるか、フォルダとして使えなければ、理由を返す。
///
/// ないフォルダは、空と同じに扱う。何も作らない。
pub(super) fn prepare(folder: &Path) -> Result<(), String> {
    let shown = folder.display();
    let unreadable =
        |cause: io::Error| format!("出力先「{shown}」を調べられません（{cause}）。{USABLE}");
    match fs::metadata(folder) {
        Ok(found) if !found.is_dir() => Err(format!(
            "出力先「{shown}」はフォルダではありません。{USABLE}"
        )),
        Ok(_) => match fs::read_dir(folder).map_err(unreadable)?.next() {
            None => Ok(()),
            Some(Ok(_)) => Err(format!(
                "出力先「{shown}」に、すでにファイルかフォルダがあります。{USABLE}"
            )),
            Some(Err(cause)) => Err(unreadable(cause)),
        },
        Err(cause) if cause.kind() != ErrorKind::NotFound => Err(unreadable(cause)),
        Err(_) if fs::symlink_metadata(folder).is_ok() => {
            Err(format!("出力先「{shown}」は、先のないリンクです。{USABLE}"))
        }
        Err(_) => Ok(()),
    }
}

/// 出力先のフォルダを、なければ上のフォルダごと作り、渡された順に書く。
///
/// 失敗したら、自分が作ったファイルとフォルダを消してから、理由を返す。
pub(super) fn write_new(folder: &Path, files: &[(&str, String)]) -> Result<(), String> {
    let mut made_folders = Vec::new();
    let mut made_files = Vec::new();
    create_folders(folder, &mut made_folders)
        .map_err(|cause| format!("出力先「{}」を作れません（{cause}）", folder.display()))
        .and_then(|()| write_files(folder, files, &mut made_files))
        .map_err(|reason| reason + &clean_up(&made_files, &made_folders))
}

/// ないフォルダを上から順に作り、作ったものを `made` に足す。
fn create_folders(folder: &Path, made: &mut Vec<PathBuf>) -> io::Result<()> {
    if folder.is_dir() {
        return Ok(());
    }
    // `作品` のような相対パスでは、親が空のパスになる。
    if let Some(parent) = folder.parent().filter(|path| *path != Path::new("")) {
        create_folders(parent, made)?;
    }
    // `ない/../作品` のように、上のフォルダができると、すでにあるフォルダを指すことがある。
    if folder.is_dir() {
        return Ok(());
    }
    fs::create_dir(folder)?;
    made.push(folder.to_owned());
    Ok(())
}

fn write_files(
    folder: &Path,
    files: &[(&str, String)],
    made: &mut Vec<PathBuf>,
) -> Result<(), String> {
    for (name, content) in files {
        let path = folder.join(name);
        let failed =
            |cause: io::Error| format!("「{}」に書き込めません（{cause}）", path.display());
        let mut file = File::create_new(&path).map_err(failed)?;
        made.push(path.clone());
        file.write_all(content.as_bytes()).map_err(failed)?;
    }
    Ok(())
}

/// 自分が作ったものを消し、残ったものがあれば、理由の後ろに足す文を返す。
fn clean_up(files: &[PathBuf], folders: &[PathBuf]) -> String {
    let left = |path: &Path, removed: io::Result<()>| {
        removed
            .is_err_and(|cause| cause.kind() != ErrorKind::NotFound)
            .then(|| format!("「{}」", path.display()))
    };
    let files = files
        .iter()
        .filter_map(|path| left(path, fs::remove_file(path)));
    let folders = folders
        .iter()
        .rev()
        .filter_map(|path| left(path, fs::remove_dir(path)));
    let left: String = files.chain(folders).collect();
    if left.is_empty() {
        return left;
    }
    format!("。作りかけの{left}を消せませんでした。中身を確かめて、不要なら消してください")
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn files(names: &[&'static str]) -> Vec<(&'static str, String)> {
        names
            .iter()
            .map(|name| (*name, format!("{name}の中身\n")))
            .collect()
    }

    /// フォルダの中の名前。名前の順。
    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn missing_and_empty_folders_are_usable_and_nothing_is_made() {
        let temp = tempfile::tempdir().unwrap();
        for folder in [
            temp.path().to_owned(),
            temp.path().join("作品"),
            temp.path().join("上").join("作品"),
        ] {
            assert_eq!(prepare(&folder), Ok(()));
        }
        assert!(names(temp.path()).is_empty());
    }

    #[test]
    fn folder_with_anything_in_it_is_refused() {
        let temp = tempfile::tempdir().unwrap();
        let with_file = temp.path().join("ファイル");
        let with_folder = temp.path().join("フォルダ");
        fs::create_dir(&with_file).unwrap();
        fs::write(with_file.join(".隠し"), "").unwrap();
        fs::create_dir_all(with_folder.join("中")).unwrap();
        for folder in [with_file, with_folder] {
            assert_eq!(
                prepare(&folder),
                Err(format!(
                    "出力先「{}」に、すでにファイルかフォルダがあります。\
                     空のフォルダか、まだないフォルダを指定してください",
                    folder.display()
                ))
            );
        }
    }

    #[test]
    fn file_as_the_output_is_refused() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("作品");
        fs::write(&file, "元の中身").unwrap();
        assert_eq!(
            prepare(&file),
            Err(format!(
                "出力先「{}」はフォルダではありません。\
                 空のフォルダか、まだないフォルダを指定してください",
                file.display()
            ))
        );
        assert!(write_new(&file, &files(&["a"])).is_err());
        assert!(write_new(&file.join("下"), &files(&["a"])).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "元の中身");
        assert_eq!(names(temp.path()), ["作品"]);
    }

    #[cfg(unix)]
    #[test]
    fn broken_link_as_the_output_is_refused() {
        let temp = tempfile::tempdir().unwrap();
        let link = temp.path().join("作品");
        std::os::unix::fs::symlink(temp.path().join("リンクの先"), &link).unwrap();
        assert_eq!(
            prepare(&link),
            Err(format!(
                "出力先「{}」は、先のないリンクです。\
                 空のフォルダか、まだないフォルダを指定してください",
                link.display()
            ))
        );
        assert!(write_new(&link, &files(&["a"])).is_err());
        assert_eq!(names(temp.path()), ["作品"]);
    }

    #[test]
    fn empty_path_does_not_mean_the_current_folder() {
        assert!(write_new(Path::new(""), &[]).is_err());
    }

    #[test]
    fn folder_reached_through_a_missing_one_is_made() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("上").join("..").join("作品");
        assert_eq!(write_new(&folder, &files(&["a"])), Ok(()));
        assert_eq!(names(&temp.path().join("作品")), ["a"]);
    }

    #[test]
    fn relative_folder_is_made_and_removed() {
        let folder = Path::new("作りかけの出力先");
        let _ = fs::remove_dir(folder);
        let reason = write_new(folder, &files(&["a", "ない/b"])).unwrap_err();
        assert!(reason.contains("に書き込めません"), "{reason}");
        assert!(!folder.exists());
    }

    #[test]
    fn files_are_written_to_empty_and_new_folders() {
        let temp = tempfile::tempdir().unwrap();
        let empty = temp.path().join("空");
        fs::create_dir(&empty).unwrap();
        for folder in [empty, temp.path().join("上").join("中").join("作品")] {
            assert_eq!(write_new(&folder, &files(&["b", "a"])), Ok(()));
            assert_eq!(names(&folder), ["a", "b"]);
            assert_eq!(fs::read_to_string(folder.join("a")).unwrap(), "aの中身\n");
        }
    }

    #[test]
    fn failure_removes_the_files_and_keeps_the_folder_that_was_there() {
        let temp = tempfile::tempdir().unwrap();
        let reason = write_new(temp.path(), &files(&["a", "ない/b", "c"])).unwrap_err();
        let failed = temp.path().join("ない/b");
        assert!(
            reason.starts_with(&format!("「{}」に書き込めません（", failed.display())),
            "{reason}"
        );
        assert!(reason.ends_with('）'), "{reason}");
        assert!(names(temp.path()).is_empty());
    }

    #[test]
    fn failure_removes_every_folder_it_made() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join("前から")).unwrap();
        let folder = temp.path().join("前から").join("中").join("作品");
        assert!(write_new(&folder, &files(&["a", "ない/b"])).is_err());
        assert_eq!(names(temp.path()), ["前から"]);
        assert!(names(&temp.path().join("前から")).is_empty());
    }

    #[test]
    fn existing_file_is_neither_overwritten_nor_removed() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("b"), "元の中身").unwrap();
        assert!(write_new(temp.path(), &files(&["a", "b"])).is_err());
        assert_eq!(names(temp.path()), ["b"]);
        assert_eq!(
            fs::read_to_string(temp.path().join("b")).unwrap(),
            "元の中身"
        );
    }

    #[test]
    fn what_could_not_be_removed_is_named() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("作品");
        let ours = folder.join("a");
        fs::create_dir(&folder).unwrap();
        fs::write(&ours, "").unwrap();
        fs::write(folder.join("ほかのファイル"), "").unwrap();
        assert_eq!(
            clean_up(
                &[ours, folder.join("もうない")],
                std::slice::from_ref(&folder)
            ),
            format!(
                "。作りかけの「{}」を消せませんでした。中身を確かめて、不要なら消してください",
                folder.display()
            )
        );
        assert_eq!(names(&folder), ["ほかのファイル"]);
    }
}
