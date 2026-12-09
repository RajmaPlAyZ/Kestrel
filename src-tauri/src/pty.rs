use std::collections::{hash_map::DefaultHasher, HashMap};
use std::hash::{Hash, Hasher};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::{
    agents::Launch,
    workspace::{display_path, Workspace},
    Runtime,
};

pub(crate) const NO_WINDOW: u32 = 0x08000000;

struct Session {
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

fn workspace_session(cwd: &Path) -> String {
    let mut hash = DefaultHasher::new();
    cwd.hash(&mut hash);
    format!("kestrel-{:016x}", hash.finish())
}

fn runtime_env(runtime: &Runtime, cwd: &Path) -> [(&'static str, std::ffi::OsString); 5] {
    [
        ("HERDR_SESSION", workspace_session(cwd).into()),
        (
            "HERDR_CONFIG_PATH",
            runtime.active_config.as_os_str().to_owned(),
        ),
        (
            "XDG_CONFIG_HOME",
            runtime.data.join("runtime-state").into_os_string(),
        ),
        (
            "XDG_STATE_HOME",
            runtime.data.join("runtime-state").into_os_string(),
        ),
        ("TERM", "xterm-256color".into()),
    ]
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
    session_id: String,
    kind: String,
    cwd: String,
    cols: u16,
    rows: u16,
    launch: Option<Launch>,
) -> Result<u64, String> {
    let direct_agent = kind == "agent"
        && session_id.strip_prefix("agent-").is_some_and(|id| {
            !id.is_empty()
                && id.len() <= 64
                && id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
        });
    if !direct_agent && (session_id != kind || !matches!(kind.as_str(), "agents" | "cli")) {
        return Err("Unknown terminal session.".into());
    }
    let cwd = workspace.resolve(Path::new(&cwd))?;
    let direct_command = if direct_agent {
        let launch = launch.ok_or("Missing agent launch settings.")?;
        let directory = PathBuf::from(display_path(&cwd));
        let app_data = runtime.data.clone();
        let command =
            tauri::async_runtime::spawn_blocking(move || launch.command(&directory, &app_data))
                .await
                .map_err(error)??;
        workspace.resolve(&cwd)?;
        Some(command)
    } else {
        None
    };
    let mut entries = sessions.entries.lock().map_err(error)?;
    if let Some(existing) = entries.get(&session_id) {
        return Ok(existing.generation);
    }
    let pair = native_pty_system()
        .openpty(size(cols, rows))
        .map_err(error)?;
    let mut command = if let Some(command) = direct_command {
        command
    } else if kind == "agents" {
        runtime.refresh_config()?;
        let mut command = CommandBuilder::new(&runtime.exe);
        for (key, value) in runtime_env(&runtime, &cwd) {
            command.env(key, value);
        }
        // The runtime must attach to the workspace's own named server.
        command.env_remove("HERDR_SOCKET_PATH");
        command.env_remove("HERDR_ENV");
        command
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
    sessions.entries.lock().map_err(error)?.remove(&session_id);
    Ok(())
}

#[tauri::command]
pub fn write_pty_session(
    session_id: String,
    data: String,
    sessions: State<'_, Sessions>,
) -> Result<(), String> {
    let mut entries = sessions.entries.lock().map_err(error)?;
    let session = entries
        .get_mut(&session_id)
        .ok_or("The terminal is closed.")?;
    session
        .writer
        .write_all(data.as_bytes())
        .and_then(|_| session.writer.flush())
        .map_err(error)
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

#[tauri::command]
pub async fn run_agent_tab(
    target: String,
    cwd: String,
    sessions: State<'_, Sessions>,
    workspace: State<'_, Workspace>,
    runtime: State<'_, Runtime>,
) -> Result<(), String> {
    if !matches!(
        target.as_str(),
        "shell" | "claude" | "opencode" | "codex" | "antigravity-cli"
    ) {
        return Err("Unknown agent.".into());
    }
    if !sessions
        .entries
        .lock()
        .map_err(error)?
        .contains_key("agents")
    {
        return Err("Start the Agents terminal first.".into());
    }
    let cwd = workspace.resolve(Path::new(&cwd))?;
    let exe = runtime.exe.clone();
    let environment = runtime_env(&runtime, &cwd);
    let cwd = display_path(&cwd);
    tauri::async_runtime::spawn_blocking(move || {
        // The client starts a background server. Wait for the local socket to become ready.
        for attempt in 0..40 {
            let mut command = Command::new(&exe);
            command
                .creation_flags(NO_WINDOW)
                .current_dir(&cwd)
                .envs(environment.clone())
                .env_remove("HERDR_SOCKET_PATH")
                .env_remove("HERDR_ENV")
                .stdin(Stdio::null());
            let ready = command
                .args(["status", "server", "--json"])
                .output()
                .map_err(error)?;
            let running = serde_json::from_slice::<serde_json::Value>(&ready.stdout)
                .is_ok_and(|state| state["running"].as_bool() == Some(true));
            if ready.status.success() && running {
                let output = Command::new(&exe)
                    .creation_flags(NO_WINDOW)
                    .current_dir(&cwd)
                    .envs(environment)
                    .env_remove("HERDR_SOCKET_PATH")
                    .env_remove("HERDR_ENV")
                    .args(["tab", "run", &target, "--cwd"])
                    .arg(&cwd)
                    .stdin(Stdio::null())
                    .output()
                    .map_err(error)?;
                return if output.status.success() {
                    Ok(())
                } else {
                    let details = String::from_utf8_lossy(&output.stderr);
                    Err(format!(
                        "Could not launch {target}. {}",
                        details.trim().replace("herdr", "Kestrel runtime")
                    ))
                };
            }
            if attempt < 39 {
                thread::sleep(Duration::from_millis(125));
            }
        }
        Err("The Agents terminal did not become ready.".into())
    })
    .await
    .map_err(error)?
}

#[tauri::command]
pub fn send_selection_to_agent(
    session_id: Option<String>,
    file_path: String,
    start_line: u32,
    end_line: u32,
    text: String,
    sessions: State<'_, Sessions>,
) -> Result<(), String> {
    if start_line == 0 || end_line < start_line || text.trim().is_empty() {
        return Err("Select some code in the editor first.".into());
    }
    let payload = format!("{file_path}:{start_line}-{end_line}\n{text}");
    // Strip controls that could terminate the paste or be interpreted as keystrokes.
    let paste: String = payload
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect();
    write_pty_session(
        session_id.unwrap_or_else(|| "agents".into()),
        format!("\x1b[200~{paste}\x1b[201~"),
        sessions,
    )
}
