//! Repository cloning and the previous-installer cleanup workflow.
use crate::process::CommandOutput;

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use url::Url;

use crate::runtime::{NO_WINDOW, display_path};

pub(crate) fn git_path() -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .filter(|directory| directory.is_absolute())
        .map(|directory| directory.join("git.exe"))
        .chain(
            std::env::var_os("ProgramFiles")
                .map(|directory| PathBuf::from(directory).join(r"Git\cmd\git.exe")),
        )
        .find(|candidate| candidate.is_file())
}

pub(crate) fn clone_project(url: String, parent: String, name: String) -> Result<String, String> {
    let url = Url::parse(url.trim()).map_err(|_| "Enter a Git repository URL.")?;
    if !matches!(url.scheme(), "https" | "ssh")
        || url.host().is_none()
        || url.password().is_some()
        || (url.scheme() != "ssh" && !url.username().is_empty())
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("Use an HTTPS or SSH repository URL without embedded credentials.".into());
    }

    let name = name.trim();
    if name.is_empty()
        || name.ends_with('.')
        || name
            .chars()
            .any(|ch| ch.is_control() || r#"<>:"/\|?*"#.contains(ch))
    {
        return Err("Enter a valid Windows folder name.".into());
    }

    let parent = fs::canonicalize(parent).map_err(|error| error.to_string())?;
    if !parent.is_dir() {
        return Err("Choose an existing destination folder.".into());
    }
    let target = parent.join(name);
    if target.symlink_metadata().is_ok() {
        return Err("A file or folder with that name already exists.".into());
    }
    let destination = display_path(&target);
    let parent = display_path(&parent);
    let git =
        git_path().ok_or("Git for Windows was not found. Add Git to PATH and reopen Kestrel.")?;
    let output = Command::new(git)
        .current_dir(parent)
        .creation_flags(NO_WINDOW)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ALLOW_PROTOCOL", "https:ssh")
        .stdin(Stdio::null())
        .args(["clone", "--", url.as_str(), &destination])
        .bounded_output(crate::process::INSTALL_TIMEOUT)
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        return Ok(destination);
    }
    let message = String::from_utf8_lossy(&output.stderr);
    let detail = message
        .lines()
        .rfind(|line| line.starts_with("fatal:") || line.starts_with("error:"))
        .unwrap_or("Git could not clone this repository.");
    Err(detail.to_owned())
}

pub(crate) struct Installer {
    pub name: String,
    pub path: String,
}

fn version_number(value: &str) -> Option<(u64, u64, u64)> {
    let mut parts = value.split('.');
    let version = (
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    );
    parts.next().is_none().then_some(version)
}

fn previous_installer(path: &Path) -> Result<PathBuf, String> {
    let invalid = || "Select an installer for an earlier version of Kestrel.".to_string();
    let version = path
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("Kestrel_"))
        .and_then(|name| name.strip_suffix("_x64-setup.exe"))
        .and_then(version_number)
        .ok_or_else(invalid)?;
    let current = version_number(
        env!("CARGO_PKG_VERSION")
            .split('-')
            .next()
            .unwrap_or_default(),
    )
    .ok_or_else(invalid)?;
    if version >= current || !path.is_absolute() {
        return Err(invalid());
    }
    let meta = fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if !meta.is_file() {
        return Err(invalid());
    }
    let canonical = fs::canonicalize(path).map_err(|error| error.to_string())?;
    if canonical.file_name() != path.file_name() {
        return Err(invalid());
    }
    Ok(canonical)
}

pub(crate) fn inspect_installers(paths: Vec<String>) -> Result<Vec<Installer>, String> {
    let mut installers = Vec::new();
    for path in paths {
        let canonical = previous_installer(Path::new(&path))?;
        let name = canonical
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        installers.push(Installer {
            name,
            path: display_path(&canonical),
        });
    }
    Ok(installers)
}

pub(crate) fn delete_installer(path: String) -> Result<(), String> {
    let installer = previous_installer(Path::new(&path))?;
    fs::remove_file(installer).map_err(|error| error.to_string())
}
