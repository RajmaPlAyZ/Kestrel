use std::collections::{hash_map::DefaultHasher, HashMap};
use std::ffi::OsString;
use std::hash::{Hash, Hasher};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use portable_pty::CommandBuilder;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::State;

use crate::{
    agents::Launch,
    pty::{Sessions, NO_WINDOW},
    workspace::{display_path, Workspace},
    Runtime,
};

#[derive(Default)]
pub struct Orchestrator {
    agents: Mutex<HashMap<String, AgentSession>>,
    next_agent: AtomicU64,
}

struct AgentSession {
    root: PathBuf,
    launch: Launch,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentTab {
    session_id: String,
    name: String,
}

impl Orchestrator {
    pub fn retain_workspace(&self, root: &Path) -> Result<(), String> {
        self.agents
            .lock()
            .map_err(error)?
            .retain(|_, agent| agent.root == root);
        Ok(())
    }

    pub fn launch_for(&self, id: &str, root: &Path) -> Result<Launch, String> {
        self.agents
            .lock()
            .map_err(error)?
            .get(id)
            .filter(|agent| agent.root == root)
            .map(|agent| agent.launch.clone())
            .ok_or_else(|| "The agent tab is no longer available in this workspace.".into())
    }
}

fn error(value: impl std::fmt::Display) -> String {
    value.to_string()
}

#[tauri::command]
pub fn create_agent_session(
    cwd: String,
    launch: Launch,
    workspace: State<'_, Workspace>,
    engine: State<'_, Orchestrator>,
) -> Result<AgentTab, String> {
    let root = workspace.root_for(Path::new(&cwd))?;
    let name = launch.name().trim().to_owned();
    if name.is_empty() || name.len() > 120 || name.chars().any(char::is_control) {
        return Err("Choose a valid agent name.".into());
    }
    let id = engine.next_agent.fetch_add(1, Ordering::Relaxed);
    let session_id = format!("agent-{id:016x}");
    engine
        .agents
        .lock()
        .map_err(error)?
        .insert(session_id.clone(), AgentSession { root, launch });
    Ok(AgentTab { session_id, name })
}

#[tauri::command]
pub fn remove_agent_session(
    session_id: String,
    engine: State<'_, Orchestrator>,
    sessions: State<'_, Sessions>,
) -> Result<(), String> {
    if engine
        .agents
        .lock()
        .map_err(error)?
        .remove(&session_id)
        .is_some()
    {
        sessions.close(&session_id)?;
    }
    Ok(())
}

fn runtime_env(runtime: &Runtime, cwd: &Path) -> [(&'static str, OsString); 5] {
    let mut hash = DefaultHasher::new();
    cwd.hash(&mut hash);
    let session_name = format!("kestrel-{:016x}", hash.finish());
    let runtime_state = runtime.data.join("runtime-state");
    [
        ("HERDR_SESSION", session_name.into()),
        (
            "HERDR_CONFIG_PATH",
            runtime.active_config.as_os_str().to_owned(),
        ),
        ("XDG_CONFIG_HOME", runtime_state.as_os_str().to_owned()),
        ("XDG_STATE_HOME", runtime_state.into_os_string()),
        ("TERM", "xterm-256color".into()),
    ]
}

pub fn runtime_terminal(runtime: &Runtime, cwd: &Path) -> Result<CommandBuilder, String> {
    runtime.refresh_config()?;
    let mut command = CommandBuilder::new(&runtime.exe);
    for (key, value) in runtime_env(runtime, cwd) {
        command.env(key, value);
    }
    command.env_remove("HERDR_SOCKET_PATH");
    command.env_remove("HERDR_ENV");
    Ok(command)
}

struct RuntimeClient {
    exe: PathBuf,
    cwd: String,
    env: [(&'static str, OsString); 5],
}

impl RuntimeClient {
    fn new(runtime: &Runtime, cwd: &Path) -> Self {
        Self {
            exe: runtime.exe.clone(),
            cwd: display_path(cwd),
            env: runtime_env(runtime, cwd),
        }
    }

    fn request(&self, args: &[&str]) -> Result<Value, String> {
        let output = Command::new(&self.exe)
            .creation_flags(NO_WINDOW)
            .current_dir(&self.cwd)
            .envs(self.env.iter().map(|(key, value)| (*key, value)))
            .env_remove("HERDR_SOCKET_PATH")
            .env_remove("HERDR_ENV")
            .stdin(Stdio::null())
            .args(args)
            .output()
            .map_err(error)?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let message = stderr
                .lines()
                .next()
                .unwrap_or("The runtime request failed.");
            return Err(message.replace("herdr", "Kestrel runtime"));
        }
        if output.stdout.is_empty() {
            return Ok(Value::Null);
        }
        let value: Value = serde_json::from_slice(&output.stdout).map_err(error)?;
        if let Some(problem) = value.get("error") {
            return Err(problem
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("The runtime request failed.")
                .to_owned());
        }
        Ok(value.get("result").cloned().unwrap_or(value))
    }

    fn wait_until_ready(&self) -> Result<(), String> {
        for _ in 0..40 {
            if self
                .request(&["status", "server", "--json"])
                .is_ok_and(|state| state["running"] == true)
            {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(125));
        }
        Err("The Runtime terminal did not become ready.".into())
    }
}

fn client(
    cwd: &str,
    workspace: &Workspace,
    runtime: &Runtime,
    sessions: &Sessions,
) -> Result<RuntimeClient, String> {
    let root = workspace.root_for(Path::new(cwd))?;
    if !sessions.is_open("agents", &root)? {
        return Err("Start the Runtime terminal first.".into());
    }
    Ok(RuntimeClient::new(runtime, &root))
}

#[tauri::command]
pub async fn open_runtime_shell(
    cwd: String,
    sessions: State<'_, Sessions>,
    workspace: State<'_, Workspace>,
    runtime: State<'_, Runtime>,
) -> Result<(), String> {
    let client = client(&cwd, &workspace, &runtime, &sessions)?;
    tauri::async_runtime::spawn_blocking(move || {
        client.wait_until_ready()?;
        client.request(&[
            "tab",
            "create",
            "--label",
            "Shell",
            "--cwd",
            &client.cwd,
            "--focus",
        ])?;
        Ok(())
    })
    .await
    .map_err(error)?
}

#[tauri::command]
pub async fn open_runtime_agent(
    cwd: String,
    target: String,
    sessions: State<'_, Sessions>,
    workspace: State<'_, Workspace>,
    runtime: State<'_, Runtime>,
) -> Result<(), String> {
    let label = match target.as_str() {
        "codex" => "Codex",
        "claude" => "Claude",
        "opencode" => "OpenCode",
        "agy" => "Antigravity",
        _ => return Err("That agent has no native Runtime integration.".into()),
    };
    let client = client(&cwd, &workspace, &runtime, &sessions)?;
    tauri::async_runtime::spawn_blocking(move || {
        let executable = crate::agents::locate(&target).ok_or_else(|| {
            format!("{label} was not found. Install its CLI or configure a direct launcher.")
        })?;
        let path = std::env::var_os("PATH").unwrap_or_default();
        let directories = executable
            .parent()
            .into_iter()
            .map(Path::to_owned)
            .chain(std::env::split_paths(&path));
        let pane_path = std::env::join_paths(directories).map_err(error)?;
        let pane_path = format!("PATH={}", pane_path.to_string_lossy());
        client.wait_until_ready()?;
        let tab = client.request(&[
            "tab",
            "create",
            "--label",
            label,
            "--cwd",
            &client.cwd,
            "--env",
            &pane_path,
            "--focus",
        ])?;
        let pane = tab["root_pane"]["pane_id"]
            .as_str()
            .ok_or("The runtime did not return a pane ID.")?;
        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(error)?
            .as_millis();
        let name = format!("kestrel-{target}-{id:x}");
        let mut args = vec![
            "agent",
            "start",
            &name,
            "--kind",
            &target,
            "--pane",
            pane,
            "--timeout",
            "12000",
        ];
        if target == "opencode"
            && crate::agents::open_code_major(&executable, Path::new(&client.cwd))? >= 2
        {
            args.extend(["--", "--standalone"]);
        }
        client.request(&args)?;
        Ok(())
    })
    .await
    .map_err(error)?
}

#[tauri::command]
pub async fn split_runtime_pane(
    cwd: String,
    direction: String,
    sessions: State<'_, Sessions>,
    workspace: State<'_, Workspace>,
    runtime: State<'_, Runtime>,
) -> Result<(), String> {
    if !matches!(direction.as_str(), "right" | "down") {
        return Err("Choose a valid split direction.".into());
    }
    let client = client(&cwd, &workspace, &runtime, &sessions)?;
    tauri::async_runtime::spawn_blocking(move || {
        let snapshot = unwrap_snapshot(client.request(&["api", "snapshot"])?);
        let pane = snapshot["focused_pane_id"]
            .as_str()
            .ok_or("No Runtime pane is focused.")?;
        client.request(&[
            "pane",
            "split",
            "--pane",
            pane,
            "--direction",
            &direction,
            "--focus",
        ])?;
        Ok(())
    })
    .await
    .map_err(error)?
}

#[derive(Deserialize, Serialize)]
pub struct RuntimeTab {
    tab_id: String,
    workspace_id: String,
    label: String,
    pane_count: usize,
    focused: bool,
    agent_status: String,
}

#[derive(Deserialize, Serialize)]
pub struct RuntimeWorkspace {
    workspace_id: String,
    label: String,
}

#[derive(Deserialize, Serialize)]
pub struct RuntimeInventory {
    tabs: Vec<RuntimeTab>,
    workspaces: Vec<RuntimeWorkspace>,
}

fn unwrap_snapshot(mut response: Value) -> Value {
    response
        .as_object_mut()
        .and_then(|result| result.remove("snapshot"))
        .unwrap_or(response)
}

#[tauri::command]
pub async fn runtime_inventory(
    cwd: String,
    sessions: State<'_, Sessions>,
    workspace: State<'_, Workspace>,
    runtime: State<'_, Runtime>,
) -> Result<RuntimeInventory, String> {
    let client = client(&cwd, &workspace, &runtime, &sessions)?;
    tauri::async_runtime::spawn_blocking(move || {
        serde_json::from_value(unwrap_snapshot(client.request(&["api", "snapshot"])?))
            .map_err(error)
    })
    .await
    .map_err(error)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_runtime_snapshot_envelope() {
        let response = json!({
            "type": "session_snapshot",
            "snapshot": {
                "focused_pane_id": "w1:p2",
                "tabs": [{
                    "tab_id": "w1:t1", "workspace_id": "w1", "label": "Shell",
                    "pane_count": 2, "focused": true, "agent_status": "working"
                }],
                "workspaces": [{ "workspace_id": "w1", "label": "Example" }]
            }
        });
        let snapshot = unwrap_snapshot(response);
        assert_eq!(snapshot["focused_pane_id"], "w1:p2");
        let inventory: RuntimeInventory = serde_json::from_value(snapshot).unwrap();
        assert_eq!(inventory.workspaces[0].label, "Example");
        assert_eq!(inventory.tabs[0].pane_count, 2);
        assert_eq!(inventory.tabs[0].agent_status, "working");
    }
}

#[tauri::command]
pub async fn focus_runtime_tab(
    cwd: String,
    tab_id: String,
    sessions: State<'_, Sessions>,
    workspace: State<'_, Workspace>,
    runtime: State<'_, Runtime>,
) -> Result<(), String> {
    if tab_id.is_empty() || tab_id.starts_with('-') || tab_id.chars().any(char::is_control) {
        return Err("Invalid runtime tab.".into());
    }
    let client = client(&cwd, &workspace, &runtime, &sessions)?;
    tauri::async_runtime::spawn_blocking(move || {
        client.request(&["tab", "focus", &tab_id])?;
        Ok(())
    })
    .await
    .map_err(error)?
}

#[tauri::command]
pub fn send_selection_to_agent(
    session_id: String,
    file_path: String,
    start_line: u32,
    end_line: u32,
    text: String,
    sessions: State<'_, Sessions>,
    workspace: State<'_, Workspace>,
    engine: State<'_, Orchestrator>,
) -> Result<(), String> {
    if start_line == 0 || end_line < start_line || text.trim().is_empty() {
        return Err("Select some code in the editor first.".into());
    }
    let root = workspace.active_root()?;
    if session_id != "agents" {
        engine.launch_for(&session_id, &root)?;
    }
    if !sessions.is_open(&session_id, &root)? {
        return Err("The agent terminal is closed.".into());
    }
    let payload = format!("{file_path}:{start_line}-{end_line}\n{text}");
    let paste: String = payload
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect();
    sessions.write(&session_id, &format!("\x1b[200~{paste}\x1b[201~]"))
}
