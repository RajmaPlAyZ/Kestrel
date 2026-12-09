use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use tauri::State;

use crate::{replace_file, Runtime};

#[derive(Default)]
pub struct Workspace(Mutex<Option<PathBuf>>);

impl Workspace {
    pub fn resolve(&self, path: &Path) -> Result<PathBuf, String> {
        let path = fs::canonicalize(path).map_err(error)?;
        let root = self.0.lock().map_err(error)?;
        if root.as_ref().is_some_and(|root| path.starts_with(root)) {
            Ok(path)
        } else {
            Err("Choose a path inside the open workspace.".into())
        }
    }

    fn new_path(&self, raw: &str) -> Result<PathBuf, String> {
        let path = Path::new(raw);
        let parent = path.parent().ok_or("Missing parent folder.")?;
        let name = path.file_name().ok_or("Missing name.")?;
        if name.to_string_lossy().contains(':') || name.to_string_lossy().ends_with(['.', ' ']) {
            return Err("Choose a valid Windows file name.".into());
        }
        Ok(self.resolve(parent)?.join(name))
    }
}

fn error(value: impl std::fmt::Display) -> String {
    value.to_string()
}

pub(crate) fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{unc}");
    }
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
}

#[derive(Serialize)]
pub struct Entry {
    name: String,
    path: String,
    directory: bool,
}

#[tauri::command]
pub fn open_workspace(root: String, workspace: State<'_, Workspace>) -> Result<String, String> {
    let root = fs::canonicalize(root).map_err(error)?;
    if !root.is_dir() {
        return Err("Choose a folder.".into());
    }
    let mut active = workspace.0.lock().map_err(error)?;
    let display = display_path(&root);
    *active = Some(root);
    Ok(display)
}

// List one level at a time so opening a large repository never walks the entire disk tree.
#[tauri::command]
pub fn list_dir_tree(root: String, workspace: State<'_, Workspace>) -> Result<Vec<Entry>, String> {
    let dir = workspace.resolve(Path::new(&root))?;
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir).map_err(error)? {
        let entry = entry.map_err(error)?;
        let ty = entry.file_type().map_err(error)?;
        if !ty.is_file() && !ty.is_dir() {
            continue;
        }
        entries.push(Entry {
            name: entry.file_name().to_string_lossy().into_owned(),
            path: display_path(&entry.path()),
            directory: ty.is_dir(),
        });
    }
    entries.sort_by(|a, b| {
        b.directory.cmp(&a.directory).then_with(|| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.name.cmp(&b.name))
        })
    });
    Ok(entries)
}

fn editable_path(path: &str, workspace: &Workspace, runtime: &Runtime) -> Result<PathBuf, String> {
    let path = Path::new(path);
    if path == runtime.config {
        return Ok(runtime.config.clone());
    }
    workspace.resolve(path)
}

#[tauri::command]
pub fn agent_config_path(runtime: State<'_, Runtime>) -> String {
    display_path(&runtime.config)
}

#[tauri::command]
pub fn read_file(
    path: String,
    workspace: State<'_, Workspace>,
    runtime: State<'_, Runtime>,
) -> Result<String, String> {
    let path = editable_path(&path, &workspace, &runtime)?;
    let meta = fs::metadata(&path).map_err(error)?;
    if !meta.is_file() || meta.len() > 10 * 1024 * 1024 {
        return Err("The editor opens text files up to 10 MB.".into());
    }
    fs::read_to_string(path).map_err(error)
}

#[tauri::command]
pub fn write_file(
    path: String,
    content: String,
    workspace: State<'_, Workspace>,
    runtime: State<'_, Runtime>,
) -> Result<(), String> {
    let path = editable_path(&path, &workspace, &runtime)?;
    replace_file(&path, content.as_bytes()).map_err(error)?;
    if path == runtime.config {
        // The next Agents session reads the new effective configuration.
        runtime.refresh_config()?;
    }
    Ok(())
}

#[tauri::command]
pub fn create_file(path: String, workspace: State<'_, Workspace>) -> Result<(), String> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(workspace.new_path(&path)?)
        .map(|_| ())
        .map_err(error)
}

#[tauri::command]
pub fn create_dir(path: String, workspace: State<'_, Workspace>) -> Result<(), String> {
    fs::create_dir(workspace.new_path(&path)?).map_err(error)
}

#[tauri::command]
pub fn delete_path(path: String, workspace: State<'_, Workspace>) -> Result<(), String> {
    let path = workspace.new_path(&path)?;
    let meta = fs::symlink_metadata(&path).map_err(error)?;
    const REPARSE_POINT: u32 = 0x400;
    let result = if meta.file_attributes() & REPARSE_POINT != 0 {
        if meta.file_attributes() & 0x10 != 0 {
            fs::remove_dir(path)
        } else {
            fs::remove_file(path)
        }
    } else if meta.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    result.map_err(error)
}

#[tauri::command]
pub fn resolve_file_link(
    path: String,
    cwd: String,
    workspace: State<'_, Workspace>,
) -> Result<String, String> {
    let path = PathBuf::from(path);
    let target = if path.is_absolute() {
        path
    } else {
        PathBuf::from(cwd).join(path)
    };
    let resolved = workspace.resolve(&target)?;
    if !resolved.is_file() {
        return Err("The terminal link does not point to a file.".into());
    }
    Ok(display_path(&resolved))
}
