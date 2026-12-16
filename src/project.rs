use crate::runtime;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

#[derive(Clone)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub directory: bool,
}

#[derive(Default)]
pub struct Tree {
    expanded: HashMap<PathBuf, Vec<Entry>>,
    pub selected: Option<PathBuf>,
    watcher: Option<RecommendedWatcher>,
    events: Option<mpsc::Receiver<notify::Result<Event>>>,
    overflow: Arc<AtomicBool>,
}

impl Tree {
    pub fn open(root: &Path) -> Result<Self, String> {
        let mut tree = Self::default();
        tree.refresh(root)?;
        let (sender, receiver) = mpsc::sync_channel(512);
        let overflow = tree.overflow.clone();
        let watcher = notify::recommended_watcher(move |event| {
            if let Err(mpsc::TrySendError::Full(_)) = sender.try_send(event) {
                overflow.store(true, Ordering::Relaxed);
            }
        })
        .and_then(|mut watcher| {
            watcher.watch(root, RecursiveMode::Recursive)?;
            Ok(watcher)
        });
        if let Ok(watcher) = watcher {
            tree.watcher = Some(watcher);
            tree.events = Some(receiver);
        }
        Ok(tree)
    }

    pub fn toggle(&mut self, path: &Path) -> Result<(), String> {
        self.selected = Some(path.to_owned());
        if self.expanded.remove(path).is_none() {
            self.refresh(path)?;
        }
        Ok(())
    }

    pub fn refresh(&mut self, path: &Path) -> Result<(), String> {
        let mut entries = fs::read_dir(path)
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let kind = entry.file_type().ok()?;
                let name = entry.file_name().to_string_lossy().into_owned();
                if name == ".git" || entry.metadata().ok()?.file_attributes() & 0x400 != 0 {
                    return None;
                }
                Some(Entry {
                    path: entry.path(),
                    name,
                    directory: kind.is_dir(),
                })
            })
            .collect::<Vec<_>>();
        entries.sort_by_cached_key(|entry| (!entry.directory, entry.name.to_lowercase()));
        self.expanded.insert(path.to_owned(), entries);
        Ok(())
    }

    pub fn visible(&self, root: &Path) -> Vec<(usize, &Entry, bool)> {
        fn append<'a>(
            tree: &'a Tree,
            path: &Path,
            depth: usize,
            visible: &mut Vec<(usize, &'a Entry, bool)>,
        ) {
            if depth > 48 {
                return;
            }
            if let Some(entries) = tree.expanded.get(path) {
                for entry in entries {
                    let expanded = tree.expanded.contains_key(&entry.path);
                    visible.push((depth, entry, expanded));
                    if expanded {
                        append(tree, &entry.path, depth + 1, visible);
                    }
                }
            }
        }
        let mut visible = Vec::new();
        append(self, root, 0, &mut visible);
        visible
    }

    pub fn relocated(&mut self, from: &Path, to: &Path) {
        let was_expanded = self.expanded.contains_key(from);
        self.expanded.retain(|path, _| !path.starts_with(from));
        for parent in [from.parent(), to.parent()].into_iter().flatten() {
            let _ = self.refresh(parent);
        }
        if was_expanded {
            let _ = self.refresh(to);
        }
        self.selected = Some(to.to_owned());
    }

    pub fn collapse_folders(&mut self, root: &Path) {
        self.expanded.retain(|path, _| path == root);
        self.selected = None;
    }

    pub fn changes(&mut self, root: &Path) -> Vec<PathBuf> {
        let Some(events) = &self.events else {
            return Vec::new();
        };
        let mut rescan = self.overflow.swap(false, Ordering::Relaxed);
        let mut changes = BTreeSet::new();
        for event in events.try_iter().take(512) {
            let Ok(event) = event else {
                rescan = true;
                continue;
            };
            rescan |= event.need_rescan();
            if matches!(event.kind, EventKind::Access(_)) {
                continue;
            }
            changes.extend(event.paths.into_iter().filter(|path| {
                path.strip_prefix(root).is_ok_and(|relative| {
                    !relative.as_os_str().is_empty()
                        && !relative.components().any(|part| {
                            [".git", "node_modules", "target"]
                                .iter()
                                .any(|name| part.as_os_str().eq_ignore_ascii_case(name))
                        })
                })
            }));
        }
        let parents = if rescan {
            self.expanded.keys().cloned().collect::<BTreeSet<_>>()
        } else {
            changes
                .iter()
                .filter_map(|path| path.parent())
                .filter(|path| self.expanded.contains_key(*path))
                .map(Path::to_owned)
                .collect()
        };
        for parent in parents {
            if self.refresh(&parent).is_err() && parent != root {
                self.expanded.remove(&parent);
            }
        }
        changes.into_iter().collect()
    }
}

fn canonical(path: &Path) -> Result<PathBuf, String> {
    fs::canonicalize(path).map_err(|e| e.to_string())
}

pub fn safe_target(root: &Path, path: &Path) -> Result<PathBuf, String> {
    let parent = canonical(path.parent().ok_or("Choose a path inside the project.")?)?;
    let root = canonical(root)?;
    if !parent.starts_with(&root) {
        return Err("Choose a path inside the project.".into());
    }
    let name = path.file_name().ok_or("Enter a file or folder name.")?;
    Ok(parent.join(name))
}

pub fn resolve(root: &Path, path: &Path) -> Result<PathBuf, String> {
    let resolved = canonical(&root.join(path))?;
    if !resolved.starts_with(canonical(root)?) || !resolved.is_file() {
        return Err("The link does not point to a file inside this project.".into());
    }
    Ok(PathBuf::from(runtime::display_path(&resolved)))
}

pub fn terminal_location(value: &str) -> Option<(PathBuf, usize, usize)> {
    let (path, line, column) = match value.rsplit_once(':') {
        Some((base, last)) if last.parse::<usize>().is_ok() => {
            let last = last.parse::<usize>().ok()?;
            match base.rsplit_once(':') {
                Some((path, line)) if line.parse::<usize>().is_ok() => {
                    (path, line.parse().ok()?, last)
                }
                _ => (base, last, 1),
            }
        }
        _ if value.starts_with("file://") => (value, 1, 1),
        _ => return None,
    };
    let path = path.trim_matches('"');
    if line == 0 || column == 0 || path.is_empty() {
        return None;
    }
    let path = if path.starts_with("file://") {
        url::Url::parse(path).ok()?.to_file_path().ok()?
    } else {
        PathBuf::from(path)
    };
    Some((path, line - 1, column - 1))
}

pub fn create(root: &Path, parent: &Path, name: &str, directory: bool) -> Result<PathBuf, String> {
    let name = entry_name(name)?;
    let path = safe_target(root, &parent.join(name))?;
    if directory {
        fs::create_dir(&path).map_err(|e| e.to_string())?;
    } else {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|e| e.to_string())?;
    }
    Ok(PathBuf::from(runtime::display_path(&path)))
}

pub fn entry_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty()
        || name.ends_with('.')
        || name.eq_ignore_ascii_case(".git")
        || name
            .chars()
            .any(|ch| ch.is_control() || r#"<>:"/\|?*"#.contains(ch))
    {
        return Err("Enter a valid Windows file or folder name.".into());
    }
    Ok(name)
}

pub fn move_entry(root: &Path, from: &Path, to: &Path) -> Result<PathBuf, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;

    let source = safe_target(root, from)?;
    let target = safe_target(root, to)?;
    let root = canonical(root)?;
    for path in [&source, &target] {
        let relative = path
            .strip_prefix(&root)
            .map_err(|_| "Choose a path inside the project.")?;
        if relative
            .components()
            .any(|part| part.as_os_str().eq_ignore_ascii_case(".git"))
        {
            return Err("Git metadata cannot be moved from the Explorer.".into());
        }
    }
    let attrs = fs::symlink_metadata(&source)
        .map_err(|e| e.to_string())?
        .file_attributes();
    if attrs & 0x400 != 0 {
        return Err("Explorer moves do not follow links or junctions.".into());
    }
    if source == target {
        return Ok(PathBuf::from(runtime::display_path(&target)));
    }
    if attrs & 0x10 != 0
        && target
            .parent()
            .is_some_and(|parent| parent.starts_with(&source))
    {
        return Err("A folder cannot be moved into itself.".into());
    }
    let wide = |path: &Path| {
        path.as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>()
    };
    let old = wide(&source);
    let new = wide(&target);
    // A zero flag set makes Windows refuse to overwrite an existing destination.
    if unsafe { MoveFileExW(old.as_ptr(), new.as_ptr(), 0) } == 0 {
        let error = std::io::Error::last_os_error();
        return Err(if error.kind() == std::io::ErrorKind::AlreadyExists {
            "A file or folder with that name already exists.".into()
        } else {
            error.to_string()
        });
    }
    Ok(PathBuf::from(runtime::display_path(&target)))
}

pub fn delete(root: &Path, path: &Path) -> Result<(), String> {
    let path = safe_target(root, path)?;
    let attributes = fs::symlink_metadata(&path)
        .map_err(|e| e.to_string())?
        .file_attributes();
    let result = if attributes & 0x10 == 0 {
        fs::remove_file(path)
    } else if attributes & 0x400 != 0 {
        fs::remove_dir(path)
    } else {
        fs::remove_dir_all(path)
    };
    result.map_err(|e| e.to_string())
}

fn recents_file() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|base| {
            base.join("Kestrel")
                .join("Native Preview")
                .join("recent-projects.json")
        })
}

pub fn recents() -> Vec<PathBuf> {
    recents_file()
        .and_then(|path| fs::read(path).ok())
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default()
}

pub fn remember(paths: &mut Vec<PathBuf>, project: &Path) {
    paths.retain(|path| {
        !path
            .to_string_lossy()
            .eq_ignore_ascii_case(&project.to_string_lossy())
    });
    paths.insert(0, project.to_owned());
    paths.truncate(12);
    if let Some(path) = recents_file()
        && let Ok(bytes) = serde_json::to_vec(paths)
        && fs::create_dir_all(path.parent().unwrap()).is_ok()
    {
        let _ = runtime::replace_file(&path, &bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_links_preserve_drive_letters_and_columns() {
        assert_eq!(
            terminal_location(r#""C:\My Project\main.rs":25:3"#),
            Some((PathBuf::from(r"C:\My Project\main.rs"), 24, 2))
        );
        assert_eq!(
            terminal_location("src/main.rs:2"),
            Some((PathBuf::from("src/main.rs"), 1, 0))
        );
        assert!(terminal_location("12:0").is_none());
    }

    #[test]
    fn workspace_paths_stay_inside_selected_project() {
        let project = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let root = project.path();
        let file = create(root, root, "note.txt", false).unwrap();
        assert!(resolve(root, &file).is_ok());
        assert!(create(root, outside.path(), "outside.txt", false).is_err());
        assert!(create(root, root, "..", false).is_err());
    }
}
