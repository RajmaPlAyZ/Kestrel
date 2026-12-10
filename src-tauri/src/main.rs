#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agents;
mod orchestrator;
mod project_actions;
mod pty;
mod workspace;
mod workspace_watch;

use std::fs;
use std::io::{self, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use tauri::Manager;
use toml_edit::{value, DocumentMut, Item, Table};

const RUNTIME: &[u8] = include_bytes!("../../../herdr/target/release/herdr.exe");
const CONFIG: &str = include_str!("runtime.toml");

struct Runtime {
    exe: PathBuf,
    config: PathBuf,
    active_config: PathBuf,
    data: PathBuf,
}

fn stage_file(path: &Path, bytes: &[u8]) -> io::Result<tempfile::NamedTempFile> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    staged.write_all(bytes)?;
    staged.as_file().sync_all()?;
    Ok(staged)
}

fn replace_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    stage_file(path, bytes)?.persist(path)?;
    Ok(())
}

impl Runtime {
    fn install() -> io::Result<Self> {
        let env_path = |name| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .ok_or(io::ErrorKind::NotFound)
        };
        let data = env_path("LOCALAPPDATA")?.join("Kestrel");
        let exe = data.join("bin").join("runtime.exe");
        let config = env_path("USERPROFILE")?
            .join(".config")
            .join("herdr")
            .join("config.toml");
        let active_config = data.join("runtime.toml");
        fs::create_dir_all(exe.parent().unwrap())?;
        fs::create_dir_all(config.parent().unwrap())?;
        if !fs::read(&exe).is_ok_and(|current| current == RUNTIME) {
            replace_file(&exe, RUNTIME)?;
        }
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&config)
        {
            Ok(mut file) => file.write_all(CONFIG.as_bytes())?,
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

    fn refresh_config(&self) -> Result<(), String> {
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

#[tauri::command]
fn open_web_link(url: String) -> Result<(), String> {
    let url = tauri::Url::parse(&url).map_err(|e| e.to_string())?;
    if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
        return Err("Only HTTP and HTTPS links can open in the browser.".into());
    }
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    Command::new(PathBuf::from(windows).join("explorer.exe"))
        .arg(url.as_str())
        .creation_flags(0x08000000)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(pty::Sessions::default())
        .manage(orchestrator::Orchestrator::default())
        .manage(workspace::Workspace::default())
        .manage(workspace_watch::WorkspaceWatch::default())
        .setup(|app| {
            app.manage(Runtime::install()?);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            open_web_link,
            project_actions::clone_project,
            project_actions::inspect_installers,
            project_actions::delete_installer,
            pty::spawn_pty_session,
            pty::close_pty_session,
            pty::write_pty_session,
            pty::resize_pty_session,
            orchestrator::create_agent_session,
            orchestrator::remove_agent_session,
            orchestrator::open_runtime_shell,
            orchestrator::open_runtime_agent,
            orchestrator::split_runtime_pane,
            orchestrator::runtime_inventory,
            orchestrator::focus_runtime_tab,
            orchestrator::send_selection_to_agent,
            workspace_watch::watch_workspace_changes,
            workspace::list_dir_tree,
            workspace::open_workspace,
            workspace::read_file,
            workspace::file_snapshot,
            workspace::write_file,
            workspace::create_file,
            workspace::create_dir,
            workspace::delete_path,
            workspace::agent_config_path,
            workspace::resolve_file_link
        ])
        .build(tauri::generate_context!())
        .expect("Kestrel could not start")
        .run(|app, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                app.state::<pty::Sessions>().close_all();
            }
        });
}
