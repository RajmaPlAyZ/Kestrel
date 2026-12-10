use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::workspace::{display_path, Workspace};

#[derive(Default)]
pub struct WorkspaceWatch(Mutex<Option<RecommendedWatcher>>);

#[derive(Serialize, Clone)]
struct Change {
    path: String,
    kind: &'static str,
}

#[derive(Serialize, Clone)]
struct Batch {
    root: String,
    changes: Vec<Change>,
    rescan: bool,
}

fn ignored(relative: &Path) -> bool {
    relative.components().any(|part| {
        [".git", "node_modules"]
            .iter()
            .any(|name| part.as_os_str().eq_ignore_ascii_case(name))
    })
}

fn collect(
    event: notify::Result<Event>,
    root: &Path,
    paths: &mut BTreeSet<PathBuf>,
    rescan: &mut bool,
) {
    let Ok(event) = event else {
        *rescan = true;
        return;
    };
    *rescan |= event.need_rescan();
    if matches!(event.kind, EventKind::Access(_)) {
        return;
    }
    for path in event.paths {
        if path
            .strip_prefix(root)
            .is_ok_and(|relative| !relative.as_os_str().is_empty() && !ignored(relative))
        {
            if paths.len() < 512 {
                paths.insert(path);
            } else {
                *rescan = true;
                break;
            }
        }
    }
}

fn emit_changes(
    app: AppHandle,
    root: PathBuf,
    events: mpsc::Receiver<notify::Result<Event>>,
    overflow: Arc<AtomicBool>,
) {
    let root_name = display_path(&root);
    while let Ok(first) = events.recv() {
        let mut paths = BTreeSet::new();
        let mut rescan = overflow.swap(false, Ordering::Relaxed);
        collect(first, &root, &mut paths, &mut rescan);
        let deadline = Instant::now() + Duration::from_millis(100);
        while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
            match events.recv_timeout(remaining) {
                Ok(event) => collect(event, &root, &mut paths, &mut rescan),
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
        rescan |= overflow.swap(false, Ordering::Relaxed);
        if paths.is_empty() && !rescan {
            continue;
        }
        let changes = paths
            .into_iter()
            .filter_map(|path| {
                let kind = match fs::symlink_metadata(&path) {
                    Ok(entry) if entry.is_dir() => "directory",
                    Ok(entry) if entry.is_file() => "changed",
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => "removed",
                    _ => return None,
                };
                Some(Change {
                    path: display_path(&path),
                    kind,
                })
            })
            .collect();
        let _ = app.emit(
            "workspace-changes",
            Batch {
                root: root_name.clone(),
                changes,
                rescan,
            },
        );
    }
}

#[tauri::command]
pub fn watch_workspace_changes(
    cwd: String,
    app: AppHandle,
    workspace: State<'_, Workspace>,
    active: State<'_, WorkspaceWatch>,
) -> Result<(), String> {
    let root = workspace.root_for(Path::new(&cwd))?;
    let (sender, receiver) = mpsc::sync_channel(1024);
    let overflow = Arc::new(AtomicBool::new(false));
    let callback_overflow = Arc::clone(&overflow);
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
        if let Err(mpsc::TrySendError::Full(_)) = sender.try_send(event) {
            callback_overflow.store(true, Ordering::Relaxed);
        }
    })
    .map_err(|error| error.to_string())?;
    watcher
        .watch(&root, RecursiveMode::Recursive)
        .map_err(|error| error.to_string())?;
    let mut current = active.0.lock().map_err(|error| error.to_string())?;
    workspace.root_for(&root)?;
    *current = Some(watcher);
    thread::spawn(move || emit_changes(app, root, receiver, overflow));
    Ok(())
}
