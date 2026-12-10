//! Read-only Git status for the selected project.
use crate::process::{CommandOutput, HELPER_TIMEOUT};
use std::os::windows::process::CommandExt;
use std::{
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Debug, Clone)]
pub struct File {
    pub path: PathBuf,
    pub status: String,
    pub openable: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Status {
    pub branch: String,
    pub files: Vec<File>,
}

fn output(root: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let executable = crate::project_files::git_path()
        .ok_or("Git for Windows was not found on an absolute PATH entry.")?;
    let result = Command::new(executable)
        .current_dir(root)
        .args(args)
        .creation_flags(crate::runtime::NO_WINDOW)
        .bounded_output(HELPER_TIMEOUT)
        .map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).trim().to_owned());
    }
    Ok(result.stdout)
}

pub fn status(root: &Path) -> Result<Status, String> {
    let repository = output(root, &["rev-parse", "--show-toplevel"])?;
    let repository = PathBuf::from(String::from_utf8_lossy(&repository).trim());
    let repository = std::fs::canonicalize(repository).map_err(|e| e.to_string())?;
    let root = std::fs::canonicalize(root).map_err(|e| e.to_string())?;
    let bytes = output(
        &root,
        &[
            "status",
            "--porcelain=v1",
            "--branch",
            "-z",
            "--untracked-files=all",
            "--",
            ".",
        ],
    )?;
    let mut status = parse(&bytes, &repository, &root)?;
    for file in &mut status.files {
        file.openable = root.join(&file.path).is_file();
    }
    Ok(status)
}

fn parse(bytes: &[u8], repository: &Path, root: &Path) -> Result<Status, String> {
    let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
    let mut status = Status::default();
    let mut records = text.split('\0').filter(|s| !s.is_empty());
    while let Some(record) = records.next() {
        if let Some(branch) = record.strip_prefix("## ") {
            status.branch = branch.to_owned();
            continue;
        }
        if record.len() < 4 || !record.is_char_boundary(3) {
            continue;
        }
        let code = &record[..2];
        let path = repository.join(&record[3..]);
        if let Ok(relative) = path.strip_prefix(root) {
            status.files.push(File {
                path: relative.to_owned(),
                status: code.to_owned(),
                openable: false,
            });
        }
        // With -z, renamed/copied files have a second record for the original path.
        if code.contains('R') || code.contains('C') {
            records.next();
        }
    }
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn status_preserves_spaces_and_rename_records_and_scopes_to_project() {
        let repo = Path::new(r"C:\repo");
        let root = repo.join("native");
        let result=parse(b"## main...origin/main\0 M native/main.rs\0R  native/new name.rs\0native/old.rs\0?? native/new file.rs\0 D other/deleted.rs\0",repo,&root).unwrap();
        assert_eq!(result.branch, "main...origin/main");
        assert_eq!(result.files.len(), 3);
        assert_eq!(result.files[1].path, PathBuf::from("new name.rs"));
        assert_eq!(result.files[2].status, "??");
    }
}
