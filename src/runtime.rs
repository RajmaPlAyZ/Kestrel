//! Embedded Herdr runtime: installation, configuration, and the socket helper.
use crate::palette;
use crate::process::{CommandOutput, HELPER_TIMEOUT};

use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use toml_edit::{DocumentMut, Item, Table, value};

pub(crate) const NO_WINDOW: u32 = 0x08000000;
const OPENCODE_SHELL: &str = include_str!("opencode.ps1");

const SEED_CONFIG: &str = r#"# Kestrel runtime preferences.
[onboarding]
completed = true

[update]
version_check = false
manifest_check = false

[keys]
prefix = "f12"
"#;

pub struct Runtime {
    pub exe: PathBuf,
    pub config: PathBuf,
    active_config: PathBuf,
    pub data: PathBuf,
}

fn env_path(name: &str) -> io::Result<PathBuf> {
    env::var_os(name)
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{name} is not set.")))
}

fn content_stamp(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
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

pub(crate) fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{unc}");
    }
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
}

pub(crate) use crate::pty::shell;

/// Run before the UI/threads start. This process exits immediately afterwards.
pub(crate) fn smoke(bytes: &[u8]) -> Result<(), String> {
    let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
    // SAFETY: called by main before spawning any threads; the process exits afterwards.
    unsafe {
        env::set_var("USERPROFILE", directory.path());
        env::set_var("LOCALAPPDATA", directory.path().join("Local"));
        for (name, _) in
            env::vars_os().filter(|(name, _)| name.to_string_lossy().starts_with("HERDR_"))
        {
            env::remove_var(name);
        }
    }
    let runtime =
        Runtime::install(bytes, "Kestrel/Smoke", false).map_err(|error| error.to_string())?;
    // Use a predictable prompt in the isolated smoke profile, independent of PowerShell profiles.
    fs::write(&runtime.config, "[terminal]\ndefault_shell = \"cmd.exe\"\n")
        .map_err(|error| error.to_string())?;
    runtime.refresh_config()?;
    let client = RuntimeClient::new(&runtime, directory.path());
    let mut command = Command::new(&runtime.exe);
    command
        .arg("server")
        .current_dir(directory.path())
        .envs(client.env.iter().map(|(key, value)| (*key, value)))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let (mut server, job) =
        crate::process::spawn_owned(&mut command).map_err(|error| error.to_string())?;
    let result = (|| {
        client.wait_until_ready()?;
        client.open_shell(None)?;
        let workspace = client
            .workspace()?
            .ok_or("Smoke session has no workspace")?;
        client.open_shell(Some(&workspace))?;
        let state = unwrap_snapshot(client.request(&["api", "snapshot"])?);
        let pane = state["focused_pane_id"]
            .as_str()
            .ok_or("Smoke session has no focused pane")?;
        client.request(&[
            "pane",
            "wait-output",
            pane,
            "--regex",
            "> *$",
            "--timeout",
            "12000",
        ])?;
        client.request(&["pane", "run", pane, "echo runtime-ok>marker.txt"])?;
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        loop {
            if fs::read_to_string(directory.path().join("marker.txt"))
                .is_ok_and(|text| text.trim() == "runtime-ok")
            {
                return Ok(());
            }
            if std::time::Instant::now() >= deadline {
                return Err("Runtime shell did not execute the smoke command".into());
            }
            thread::sleep(Duration::from_millis(50));
        }
    })();
    drop(job);
    let _ = server.wait();
    result
}

impl Runtime {
    pub fn install(bytes: &[u8], folder: &str, _seed: bool) -> io::Result<Self> {
        let data = env_path("LOCALAPPDATA")?.join(folder);
        let bin = data.join("bin");
        // A running herdr keeps its executable locked, so the staged binary is
        // named by a stamp of its contents: a new build lands beside the old
        // one instead of failing to replace it (os error 5).
        let stamp = content_stamp(bytes);
        let exe = bin.join(format!("runtime-{stamp}.exe"));
        let config = env_path("USERPROFILE")?
            .join(".config")
            .join("herdr")
            .join("config.toml");
        let active_config = data.join("runtime.toml");
        fs::create_dir_all(&bin)?;
        fs::create_dir_all(config.parent().unwrap())?;
        let matches = fs::File::open(&exe)
            .and_then(|file| {
                use std::io::Read;
                if file.metadata()?.len() != bytes.len() as u64 {
                    return Ok(false);
                }
                let mut existing = Vec::new();
                file.take(bytes.len() as u64 + 1)
                    .read_to_end(&mut existing)?;
                Ok(existing == bytes)
            })
            .unwrap_or(false);
        if !matches {
            replace_file(&exe, bytes)?;
        }
        // Best-effort sweep of superseded copies and the legacy un-stamped
        // name. In-use files refuse deletion on Windows and are simply
        // retried by a later run.
        if let Ok(entries) = fs::read_dir(&bin) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if name == "runtime.exe"
                    || (name.starts_with("runtime-")
                        && name.ends_with(".exe")
                        && name != format!("runtime-{stamp}.exe"))
                {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        let commands = data.join("shell-commands");
        fs::create_dir_all(&commands)?;
        let wrapper = commands.join("opencode.ps1");
        if !fs::read(&wrapper).is_ok_and(|current| current == OPENCODE_SHELL.as_bytes()) {
            replace_file(&wrapper, OPENCODE_SHELL.as_bytes())?;
        }
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&config)
        {
            Ok(mut file) => file.write_all(SEED_CONFIG.as_bytes())?,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        Ok(Self {
            exe,
            config,
            active_config,
            data,
        })
    }

    pub fn refresh_config(&self) -> Result<(), String> {
        let source = fs::read_to_string(&self.config).map_err(|e| e.to_string())?;
        let mut doc = source
            .trim_start_matches('\u{feff}')
            .parse::<DocumentMut>()
            .map_err(|e| format!("Agent config: {e}"))?;
        // Older Herdr configurations can contain launcher entries that the
        // bundled runtime no longer reads. Keep them in the shared config and
        // omit them from Kestrel's generated copy.
        doc.remove("custom_agents");
        doc["onboarding"] = value(false);
        if !doc.get("update").is_some_and(Item::is_table) {
            doc["update"] = Item::Table(Table::new());
        }
        doc["update"]["version_check"] = value(false);
        doc["update"]["manifest_check"] = value(false);
        // The host has its own scroll controls. Avoid drawing a second rail in the PTY.
        if !doc.get("ui").is_some_and(Item::is_table_like) {
            doc["ui"] = Item::Table(Table::new());
        }
        if doc["ui"].get("pane_scrollbars").is_none() {
            doc["ui"]["pane_scrollbars"] = value(false);
        }
        // Style the embedded client without changing the user's standalone Herdr config.
        if !doc.get("theme").is_some_and(Item::is_table_like) {
            doc["theme"] = Item::Table(Table::new());
        }
        doc["theme"]["auto_switch"] = value(false);
        if !doc["theme"].get("custom").is_some_and(Item::is_table_like) {
            doc["theme"]["custom"] = Item::Table(Table::new());
        }
        let colors = &mut doc["theme"]["custom"];
        for (key, rgb) in [
            ("accent", palette::ACCENT),
            ("panel_bg", palette::BACKGROUND),
            ("sidebar_bg", palette::FIELD),
            ("active_row_bg", palette::HOVER),
            ("selection_bg", palette::ACTIVE),
            ("surface0", palette::SIDEBAR),
            ("surface1", palette::PANEL),
            ("surface_dim", palette::FIELD),
            ("overlay0", palette::MUTED),
            ("overlay1", palette::SECONDARY),
            ("text", palette::TEXT),
            ("subtext0", palette::SECONDARY),
            ("blue", palette::ACCENT),
            ("mauve", palette::ACCENT),
        ] {
            colors[key] = value(palette::hex(rgb));
        }
        // The workbench reserves Ctrl+B for its own sidebar.
        if !doc.get("keys").is_some_and(Item::is_table) {
            doc["keys"] = Item::Table(Table::new());
        }
        if doc["keys"].get("prefix").is_none() {
            doc["keys"]["prefix"] = value("f12");
        }
        replace_file(&self.active_config, doc.to_string().as_bytes()).map_err(|e| e.to_string())
    }

    pub(crate) fn shell_path(&self) -> OsString {
        let inherited = env::var_os("PATH").unwrap_or_default();
        let commands = self.data.join("shell-commands");
        env::join_paths(
            std::iter::once(commands.clone())
                .chain(env::split_paths(&inherited).filter(|entry| entry != &commands)),
        )
        .unwrap_or(inherited)
    }
}

pub(crate) fn runtime_env(runtime: &Runtime, cwd: &Path) -> [(&'static str, OsString); 7] {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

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
        ("PATH", runtime.shell_path()),
        // Suppress herdr's startup "client + endpoint" config diagnostic
        // when running embedded inside Kestrel's terminal tabs.
        ("HERDR_EMBEDDED", "1".into()),
    ]
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RuntimeTab {
    pub tab_id: String,
    pub workspace_id: String,
    pub label: String,
    pub pane_count: usize,
    pub focused: bool,
    pub agent_status: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RuntimeWorkspace {
    pub workspace_id: String,
    pub label: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RuntimeInventory {
    pub tabs: Vec<RuntimeTab>,
    pub workspaces: Vec<RuntimeWorkspace>,
}

fn unwrap_snapshot(mut response: Value) -> Value {
    response
        .as_object_mut()
        .and_then(|result| result.remove("snapshot"))
        .unwrap_or(response)
}

#[cfg(test)]
mod shell_tests {
    use super::*;

    #[test]
    fn opencode_shell_uses_standalone_for_v2_interactive_launches_only() {
        let temp = tempfile::tempdir().unwrap();
        let wrapper = temp.path().join("kestrel");
        let installed = temp.path().join("installed");
        fs::create_dir(&wrapper).unwrap();
        fs::create_dir(&installed).unwrap();
        fs::write(wrapper.join("opencode.ps1"), OPENCODE_SHELL).unwrap();
        fs::write(
            installed.join("opencode.ps1"),
            r#"if ($args.Count -eq 1 -and $args[0] -eq '--version') {
    "opencode v$env:KESTREL_TEST_OPENCODE_VERSION"
    return
}
"ARGS=$($args -join '|')"
"#,
        )
        .unwrap();
        let inherited = env::var_os("PATH").unwrap_or_default();
        let path = env::join_paths(
            [wrapper, installed]
                .into_iter()
                .chain(env::split_paths(&inherited)),
        )
        .unwrap();
        for (version, script, expected) in [
            ("2.0.32", "opencode", "ARGS=--standalone"),
            ("2.0.32", "opencode .", "ARGS=--standalone|."),
            (
                "2.0.32",
                "opencode --server http://localhost:4096",
                "ARGS=--server|http://localhost:4096",
            ),
            ("1.19.0", "opencode", "ARGS="),
        ] {
            let output = Command::new(shell())
                .current_dir(temp.path())
                .creation_flags(NO_WINDOW)
                .env("PATH", &path)
                .env("KESTREL_TEST_OPENCODE_VERSION", version)
                .args([
                    "-NoLogo",
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    script,
                ])
                .bounded_output(HELPER_TIMEOUT)
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), expected);
        }
    }
}

#[cfg(test)]
mod install_tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    #[test]
    fn refresh_omits_legacy_agents_only_from_the_generated_config() {
        let directory = tempfile::tempdir().unwrap();
        let runtime = Runtime {
            exe: directory.path().join("herdr.exe"),
            config: directory.path().join("config.toml"),
            active_config: directory.path().join("runtime.toml"),
            data: directory.path().to_owned(),
        };
        let source = r##"
[keys]
prefix = "ctrl+a"

[theme]
auto_switch = true
custom = { panel_bg = "#222222", green = "#8fcaa3" }

[[custom_agents]]
name = "Example"
command = "example-agent"
"##;
        fs::write(&runtime.config, source).unwrap();
        runtime.refresh_config().unwrap();

        let active = fs::read_to_string(&runtime.active_config)
            .unwrap()
            .parse::<DocumentMut>()
            .unwrap();
        assert!(active.get("custom_agents").is_none());
        assert_eq!(active["keys"]["prefix"].as_str(), Some("ctrl+a"));
        assert_eq!(active["ui"]["pane_scrollbars"].as_bool(), Some(false));
        assert_eq!(active["theme"]["auto_switch"].as_bool(), Some(false));
        assert_eq!(
            active["theme"]["custom"]["panel_bg"].as_str(),
            Some("#00171f")
        );
        assert_eq!(
            active["theme"]["custom"]["selection_bg"].as_str(),
            Some("#014f86")
        );
        assert_eq!(active["theme"]["custom"]["green"].as_str(), Some("#8fcaa3"));
        assert_eq!(fs::read_to_string(&runtime.config).unwrap(), source);

        let source = "[ui]\npane_scrollbars = true\n";
        fs::write(&runtime.config, source).unwrap();
        runtime.refresh_config().unwrap();
        let active = fs::read_to_string(&runtime.active_config)
            .unwrap()
            .parse::<DocumentMut>()
            .unwrap();
        assert_eq!(active["ui"]["pane_scrollbars"].as_bool(), Some(true));
        assert_eq!(fs::read_to_string(&runtime.config).unwrap(), source);
    }

    #[test]
    fn install_survives_a_locked_runtime_copy() {
        let folder = "Kestrel\\Native Preview Install Tests";
        let first = Runtime::install(b"runtime-v1", folder, false).unwrap();
        assert!(first.exe.is_file());
        // Simulate a running herdr holding the current copy: the file cannot
        // be replaced while locked, so a newer build must stage a new name
        // instead of failing with "Access is denied (os error 5)".
        let locked = fs::File::options()
            .read(true)
            .share_mode(0)
            .open(&first.exe)
            .unwrap();
        let second = Runtime::install(b"runtime-v2-different", folder, false)
            .expect("install must succeed while the previous runtime is in use");
        assert_ne!(first.exe, second.exe);
        assert!(second.exe.is_file());
        assert!(
            first.exe.is_file(),
            "the locked copy stays until it unlocks"
        );
        drop(locked);
        // Once unlocked, the next install sweeps the superseded copy.
        Runtime::install(b"runtime-v2-different", folder, false).unwrap();
        assert!(!first.exe.is_file(), "superseded copy is cleaned up");
        fs::write(&second.exe, b"corrupted cached executable").unwrap();
        Runtime::install(b"runtime-v2-different", folder, false).unwrap();
        assert_eq!(fs::read(&second.exe).unwrap(), b"runtime-v2-different");
        let _ = fs::remove_dir_all(first.exe.parent().unwrap());
    }
}

#[derive(Clone)]
pub(crate) struct RuntimeClient {
    exe: PathBuf,
    cwd: String,
    env: [(&'static str, OsString); 7],
}

impl RuntimeClient {
    pub(crate) fn new(runtime: &Runtime, cwd: &Path) -> Self {
        Self {
            exe: runtime.exe.clone(),
            cwd: display_path(cwd),
            env: runtime_env(runtime, cwd),
        }
    }

    pub(crate) fn cwd(&self) -> &str {
        &self.cwd
    }

    pub(crate) fn request(&self, args: &[&str]) -> Result<Value, String> {
        self.request_with_timeout(args, HELPER_TIMEOUT)
    }

    fn output(&self, args: &[&str], timeout: Duration) -> Result<Vec<u8>, String> {
        let output = Command::new(&self.exe)
            .creation_flags(NO_WINDOW)
            .current_dir(&self.cwd)
            .envs(self.env.iter().map(|(key, value)| (*key, value)))
            .env_remove("HERDR_SOCKET_PATH")
            .env_remove("HERDR_CLIENT_SOCKET_PATH")
            .env_remove("HERDR_ENV")
            .stdin(Stdio::null())
            .args(args)
            .bounded_output(timeout)
            .map_err(|error| error.to_string())?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let message = stderr
                .lines()
                .next()
                .unwrap_or("The runtime request failed.");
            return Err(message.replace("herdr", "Kestrel runtime"));
        }
        Ok(output.stdout)
    }

    pub(crate) fn agent_text(&self, name: &str) -> Result<String, String> {
        let bytes = self.output(
            &[
                "agent",
                "read",
                name,
                "--source",
                "recent-unwrapped",
                "--lines",
                "160",
            ],
            HELPER_TIMEOUT,
        )?;
        String::from_utf8(bytes).map_err(|_| "Invalid terminal output".into())
    }

    pub(crate) fn request_with_timeout(
        &self,
        args: &[&str],
        timeout: Duration,
    ) -> Result<Value, String> {
        let bytes = self.output(args, timeout)?;
        if bytes.is_empty() {
            return Ok(Value::Null);
        }
        let value: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if let Some(problem) = value.get("error") {
            return Err(problem["message"]
                .as_str()
                .unwrap_or("The runtime request failed.")
                .to_owned());
        }
        Ok(value.get("result").cloned().unwrap_or(value))
    }

    pub(crate) fn wait_until_ready(&self) -> Result<(), String> {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while let Some(remaining) = deadline.checked_duration_since(std::time::Instant::now()) {
            if self
                .request_with_timeout(
                    &["status", "server", "--json"],
                    remaining.min(Duration::from_secs(2)),
                )
                .is_ok_and(|state| state["running"] == true)
            {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(125));
        }
        Err("The Runtime terminal did not become ready.".into())
    }

    pub(crate) fn workspace(&self) -> Result<Option<String>, String> {
        let snapshot = unwrap_snapshot(self.request(&["api", "snapshot"])?);
        Ok(snapshot["focused_workspace_id"]
            .as_str()
            .or_else(|| snapshot["workspaces"].as_array()?.first()?["workspace_id"].as_str())
            .map(str::to_owned))
    }

    pub(crate) fn open_shell(&self, workspace: Option<&str>) -> Result<(), String> {
        self.wait_until_ready()?;
        let discovered = if workspace.is_none() {
            self.workspace()?
        } else {
            None
        };
        let selected = workspace.or(discovered.as_deref());
        let path = self
            .env
            .iter()
            .find(|(key, _)| *key == "PATH")
            .map(|(_, path)| path);
        let pane_path = path.map(|path| format!("PATH={}", path.to_string_lossy()));
        // A server can be ready before a UI client creates its first workspace.
        // Workspace creation includes the initial shell, so do not create a
        // second tab or depend on TUI startup to establish API readiness.
        let mut args = vec![
            if selected.is_some() {
                "tab"
            } else {
                "workspace"
            },
            "create",
            "--label",
            "Shell",
            "--focus",
        ];
        if let Some(workspace) = selected {
            args.extend(["--workspace", workspace]);
        }
        if workspace.is_none() {
            args.extend(["--cwd", &self.cwd]);
        }
        if let Some(path) = pane_path.as_deref() {
            args.extend(["--env", path]);
        }
        self.request(&args)?;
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

    pub(crate) fn focus(&self, tab_id: &str) -> Result<(), String> {
        self.tab_command("focus", tab_id, &[])
    }

    pub(crate) fn rename(&self, tab_id: &str, label: &str) -> Result<(), String> {
        let label = label.trim();
        if label.is_empty() || label.chars().any(char::is_control) {
            return Err("Enter a tab name without control characters.".into());
        }
        self.tab_command("rename", tab_id, &[label])
    }

    pub(crate) fn close(&self, tab_id: &str) -> Result<(), String> {
        self.tab_command("close", tab_id, &[])
    }

    fn tab_command(&self, action: &str, tab_id: &str, options: &[&str]) -> Result<(), String> {
        if tab_id.is_empty() || tab_id.starts_with('-') || tab_id.chars().any(char::is_control) {
            return Err("Invalid runtime tab.".into());
        }
        let mut args = vec!["tab", action, tab_id];
        args.extend_from_slice(options);
        self.request(&args)?;
        Ok(())
    }

    pub(crate) fn inventory(&self) -> Result<RuntimeInventory, String> {
        serde_json::from_value(unwrap_snapshot(self.request(&["api", "snapshot"])?))
            .map_err(|error| error.to_string())
    }
}
