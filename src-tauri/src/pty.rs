use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::{
    orchestrator::{runtime_terminal, Orchestrator},
    workspace::{display_path, Workspace},
    Runtime,
};

pub(crate) const NO_WINDOW: u32 = 0x08000000;

struct Session {
    root: PathBuf,
    generation: u64,
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn Child + Send + Sync>,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

#[derive(Default)]
pub struct Sessions {
    entries: Arc<Mutex<HashMap<String, Session>>>,
    next_generation: AtomicU64,
}

impl Sessions {
    pub fn close_all(&self) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.clear();
        }
    }

    pub fn is_open(&self, session_id: &str, root: &Path) -> Result<bool, String> {
        Ok(self
            .entries
            .lock()
            .map_err(error)?
            .get(session_id)
            .is_some_and(|session| session.root == root))
    }

    pub fn close(&self, session_id: &str) -> Result<(), String> {
        let session = self.entries.lock().map_err(error)?.remove(session_id);
        drop(session);
        Ok(())
    }

    pub fn write(&self, session_id: &str, data: &str) -> Result<(), String> {
        let mut entries = self.entries.lock().map_err(error)?;
        let session = entries
            .get_mut(session_id)
            .ok_or("The terminal is closed.")?;
        session
            .writer
            .write_all(data.as_bytes())
            .and_then(|_| session.writer.flush())
            .map_err(error)
    }
}

#[derive(Clone, Serialize)]
struct Output<'a> {
    generation: u64,
    bytes: &'a [u8],
}

fn error(value: impl std::fmt::Display) -> String {
    value.to_string()
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        cols: cols.max(2),
        rows: rows.max(2),
        pixel_width: 0,
        pixel_height: 0,
    }
}

pub(crate) fn shell() -> PathBuf {
    // Prefer a PowerShell 7 executable on PATH, then use Windows PowerShell.
    if let Some(path) = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .map(|dir| dir.join("pwsh.exe"))
        .find(|path| path.is_file())
    {
        return path;
    }
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()))
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
}

#[tauri::command]
pub async fn spawn_pty_session(
    app: AppHandle,
    sessions: State<'_, Sessions>,
    runtime: State<'_, Runtime>,
    workspace: State<'_, Workspace>,
    engine: State<'_, Orchestrator>,
    session_id: String,
    kind: String,
    cwd: String,
    cols: u16,
    rows: u16,
) -> Result<u64, String> {
    let direct_agent = kind == "agent";
    if !direct_agent && (session_id != kind || !matches!(kind.as_str(), "agents" | "cli")) {
        return Err("Unknown terminal session.".into());
    }
    let cwd = workspace.root_for(Path::new(&cwd))?;
    let direct_command = if direct_agent {
        let launch = engine.launch_for(&session_id, &cwd)?;
        let directory = PathBuf::from(display_path(&cwd));
        let app_data = runtime.data.clone();
        let command =
            tauri::async_runtime::spawn_blocking(move || launch.command(&directory, &app_data))
                .await
                .map_err(error)??;
        workspace.root_for(&cwd)?;
        engine.launch_for(&session_id, &cwd)?;
        Some(command)
    } else {
        None
    };
    let mut entries = sessions.entries.lock().map_err(error)?;
    if let Some(existing) = entries.get(&session_id) {
        if existing.root == cwd {
            return Ok(existing.generation);
        }
        return Err("The previous workspace terminal is still closing.".into());
    }
    let pair = native_pty_system()
        .openpty(size(cols, rows))
        .map_err(error)?;
    let mut command = if let Some(command) = direct_command {
        command
    } else if kind == "agents" {
        runtime_terminal(&runtime, &cwd)?
    } else {
        let mut command = CommandBuilder::new(shell());
        command.arg("-NoLogo");
        command
    };
    command.cwd(display_path(&cwd));
    let mut reader = pair.master.try_clone_reader().map_err(error)?;
    let writer = pair.master.take_writer().map_err(error)?;
    let child = pair.slave.spawn_command(command).map_err(error)?;
    drop(pair.slave);

    let generation = sessions.next_generation.fetch_add(1, Ordering::Relaxed) + 1;
    entries.insert(
        session_id.clone(),
        Session {
            root: cwd,
            generation,
            master: pair.master,
            writer,
            child,
        },
    );
    let active = Arc::clone(&sessions.entries);
    thread::spawn(move || {
        let output_event = format!("pty-output-{session_id}");
        let mut buffer = [0; 8192];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => {
                    let _ = app.emit(
                        &output_event,
                        Output {
                            generation,
                            bytes: &buffer[..count],
                        },
                    );
                }
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        if let Ok(mut entries) = active.lock() {
            if entries
                .get(&session_id)
                .is_some_and(|session| session.generation == generation)
            {
                entries.remove(&session_id);
            }
        }
        let _ = app.emit(&format!("pty-exit-{session_id}"), generation);
    });
    Ok(generation)
}

#[tauri::command]
pub fn close_pty_session(session_id: String, sessions: State<'_, Sessions>) -> Result<(), String> {
    sessions.close(&session_id)
}

#[tauri::command]
pub fn write_pty_session(
    session_id: String,
    data: String,
    sessions: State<'_, Sessions>,
) -> Result<(), String> {
    sessions.write(&session_id, &data)
}

#[tauri::command]
pub fn resize_pty_session(
    session_id: String,
    cols: u16,
    rows: u16,
    sessions: State<'_, Sessions>,
) -> Result<(), String> {
    let entries = sessions.entries.lock().map_err(error)?;
    let session = entries.get(&session_id).ok_or("The terminal is closed.")?;
    session.master.resize(size(cols, rows)).map_err(error)
}
