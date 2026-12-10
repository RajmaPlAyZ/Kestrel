use std::collections::hash_map::DefaultHasher;
use std::ffi::OsString;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::{self, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use serde_json::Value;
use toml_edit::{DocumentMut, Item, Table, value};

pub(crate) const NO_WINDOW: u32 = 0x08000000;

const CONFIG: &str = include_str!("runtime.toml");

pub(crate) struct Runtime {
    pub(crate) exe: PathBuf,
    pub(crate) config: PathBuf,
    pub(crate) active_config: PathBuf,
    pub(crate) data: PathBuf,
}

pub(crate) fn stage_file(path: &Path, bytes: &[u8]) -> io::Result<tempfile::NamedTempFile> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    staged.write_all(bytes)?;
    staged.as_file().sync_all()?;
    Ok(staged)
}

pub(crate) fn replace_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    stage_file(path, bytes)?.persist(path)?;
    Ok(())
}

impl Runtime {
    pub(crate) fn install(
        binary: &[u8],
        namespace: &str,
        seed_user_config: bool,
    ) -> io::Result<Self> {
        let env_path = |name| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .ok_or(io::ErrorKind::NotFound)
        };
        let data = env_path("LOCALAPPDATA")?.join(namespace);
        let exe = data.join("bin").join("runtime.exe");
        let user_config = env_path("USERPROFILE")?
            .join(".config")
            .join("herdr")
            .join("config.toml");
        let (config, seed_config) = if seed_user_config {
            (user_config, true)
        } else if user_config.is_file() {
            (user_config, false)
        } else {
            (data.join("preferences.toml"), true)
        };
        let active_config = data.join("runtime.toml");
        fs::create_dir_all(exe.parent().unwrap())?;
        if !fs::read(&exe).is_ok_and(|current| current == binary) {
            replace_file(&exe, binary)?;
        }
        if seed_config {
            fs::create_dir_all(config.parent().unwrap())?;
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&config)
            {
                Ok(mut file) => file.write_all(CONFIG.as_bytes())?,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
        Ok(Self {
            exe,
            config,
            active_config,
            data,
        })
    }

    pub(crate) fn refresh_config(&self) -> Result<(), String> {
        let source = fs::read_to_string(&self.config).map_err(|e| e.to_string())?;
        let mut doc = source
            .trim_start_matches('\u{feff}')
            .parse::<DocumentMut>()
            .map_err(|e| format!("Agent config: {e}"))?;
        doc["onboarding"] = value(false);
        if !doc.get("update").is_some_and(Item::is_table) {
            doc["update"] = Item::Table(Table::new());
        }
        doc["update"]["version_check"] = value(false);
        doc["update"]["manifest_check"] = value(false);
        // The workbench reserves Ctrl+B for its own sidebar.
        if !doc.get("keys").is_some_and(Item::is_table) {
            doc["keys"] = Item::Table(Table::new());
        }
        if doc["keys"].get("prefix").is_none() {
            doc["keys"]["prefix"] = value("f12");
        }
        replace_file(&self.active_config, doc.to_string().as_bytes()).map_err(|e| e.to_string())
    }
}

pub(crate) fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{unc}");
    }
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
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

pub(crate) fn runtime_env(runtime: &Runtime, cwd: &Path) -> [(&'static str, OsString); 5] {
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

pub(crate) struct RuntimeClient {
    pub(crate) exe: PathBuf,
    pub(crate) cwd: String,
    env: [(&'static str, OsString); 5],
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub(crate) struct RuntimeTab {
    pub(crate) tab_id: String,
    pub(crate) workspace_id: String,
    pub(crate) label: String,
    pub(crate) pane_count: usize,
    pub(crate) focused: bool,
    pub(crate) agent_status: String,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub(crate) struct RuntimeWorkspace {
    pub(crate) workspace_id: String,
    pub(crate) label: String,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub(crate) struct RuntimeInventory {
    pub(crate) tabs: Vec<RuntimeTab>,
    pub(crate) workspaces: Vec<RuntimeWorkspace>,
}

pub(crate) fn unwrap_snapshot(mut response: Value) -> Value {
    response
        .as_object_mut()
        .and_then(|result| result.remove("snapshot"))
        .unwrap_or(response)
}

impl RuntimeClient {
    pub(crate) fn new(runtime: &Runtime, cwd: &Path) -> Self {
        Self {
            exe: runtime.exe.clone(),
            cwd: display_path(cwd),
            env: runtime_env(runtime, cwd),
        }
    }

    pub(crate) fn request(&self, args: &[&str]) -> Result<Value, String> {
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

    pub(crate) fn wait_until_ready(&self) -> Result<(), String> {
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

    pub(crate) fn inventory(&self) -> Result<RuntimeInventory, String> {
        serde_json::from_value(unwrap_snapshot(self.request(&["api", "snapshot"])?)).map_err(error)
    }

    pub(crate) fn open_shell(&self) -> Result<(), String> {
        self.wait_until_ready()?;
        self.request(&[
            "tab", "create", "--label", "Shell", "--cwd", &self.cwd, "--focus",
        ])?;
        Ok(())
    }

    pub(crate) fn split(&self, direction: &str) -> Result<(), String> {
        if !matches!(direction, "right" | "down") {
            return Err("Choose a valid split direction.".into());
        }
        let snapshot = unwrap_snapshot(self.request(&["api", "snapshot"])?);
        let pane = snapshot["focused_pane_id"]
            .as_str()
            .ok_or("No Runtime pane is focused.")?;
        self.request(&[
            "pane",
            "split",
            "--pane",
            pane,
            "--direction",
            direction,
            "--focus",
        ])?;
        Ok(())
    }

    pub(crate) fn focus(&self, tab: &str) -> Result<(), String> {
        if tab.is_empty() || tab.starts_with('-') || tab.chars().any(char::is_control) {
            return Err("Invalid runtime tab.".into());
        }
        self.request(&["tab", "focus", tab])?;
        Ok(())
    }
}

fn error(value: impl std::fmt::Display) -> String {
    value.to_string()
}
