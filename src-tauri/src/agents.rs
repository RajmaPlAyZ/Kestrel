use std::collections::hash_map::DefaultHasher;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::hash::{Hash, Hasher};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use base64::{engine::general_purpose::STANDARD, Engine};
use portable_pty::CommandBuilder;
use serde::Deserialize;
use serde_json::{json, Map, Value};

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Launch {
    name: String,
    executable: String,
    args: Vec<String>,
    open_code: Option<OpenCode>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenCode {
    model: Option<Model>,
    servers: Vec<McpServer>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Model {
    base_url: String,
    model_id: String,
    key_variable: String,
}

#[derive(Clone, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum McpServer {
    Local { name: String, command: Vec<String> },
    Remote { name: String, url: String },
}

fn executable_in(dir: &Path, name: &str) -> Option<PathBuf> {
    ["exe", "com", "cmd", "bat", "ps1"]
        .into_iter()
        .map(|extension| dir.join(format!("{name}.{extension}")))
        .find(|candidate| candidate.is_file())
}

fn locate(executable: &str) -> Option<PathBuf> {
    let path = Path::new(executable);
    if path.is_absolute() {
        return path.is_file().then(|| path.to_owned());
    }
    if path.components().count() != 1
        || !executable
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "-_.".contains(ch))
    {
        return None;
    }

    if executable.eq_ignore_ascii_case("opencode") {
        if let Some(appdata) = env::var_os("APPDATA") {
            let binary =
                PathBuf::from(appdata).join(r"npm\node_modules\@opencode\cli\bin\opencode.exe");
            if binary.is_file() {
                return Some(binary);
            }
        }
    }

    let locations = [
        ("APPDATA", "npm"),
        ("USERPROFILE", r".local\bin"),
        ("USERPROFILE", r".bun\bin"),
        ("USERPROFILE", r"scoop\shims"),
        ("LOCALAPPDATA", r"Microsoft\WinGet\Links"),
        ("LOCALAPPDATA", r"Microsoft\WindowsApps"),
        ("LOCALAPPDATA", r"Programs\OpenCode"),
        ("LOCALAPPDATA", r"opencode"),
    ];
    let search_dirs =
        env::var_os("PATH")
            .into_iter()
            .flat_map(|value| env::split_paths(&value).collect::<Vec<_>>())
            .chain(locations.into_iter().filter_map(|(var, dir)| {
                env::var_os(var).map(|value| PathBuf::from(value).join(dir))
            }));

    for dir in search_dirs.filter(|dir| dir.is_absolute()) {
        let found = if path.extension().is_some() {
            let candidate = dir.join(path);
            candidate.is_file().then_some(candidate)
        } else {
            executable_in(&dir, executable)
        };
        if found.is_some() {
            return found;
        }
    }
    if !matches!(
        executable.to_ascii_lowercase().as_str(),
        "codex" | "codex.exe"
    ) {
        return None;
    }

    // The Microsoft Store desktop package can include a standalone CLI even
    // when its resources directory is outside the installed app's PATH.
    let package = Command::new(super::pty::shell())
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "(Get-AppxPackage -Name OpenAI.Codex | Select-Object -First 1).InstallLocation",
        ])
        .creation_flags(super::pty::NO_WINDOW)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let location = String::from_utf8_lossy(&package.stdout);
    let location = Path::new(location.trim());
    if !package.status.success() || !location.is_absolute() {
        return None;
    }
    let candidate = location.join(r"app\resources\codex.exe");
    candidate.is_file().then_some(candidate)
}

fn quote_ps(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn program_and_args(path: &Path, args: &[String]) -> (PathBuf, Vec<String>) {
    if !path.extension().and_then(OsStr::to_str).is_some_and(|ext| {
        ["cmd", "bat", "ps1"]
            .iter()
            .any(|script| ext.eq_ignore_ascii_case(script))
    }) {
        return (path.to_owned(), args.to_vec());
    }
    let escaped_exe = quote_ps(&path.to_string_lossy());
    let escaped_args = args
        .iter()
        .map(|arg| quote_ps(arg))
        .collect::<Vec<_>>()
        .join(" ");
    let script = format!("& {escaped_exe} {escaped_args}; exit $LASTEXITCODE");
    let bytes: Vec<_> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    (
        super::pty::shell(),
        vec![
            "-NoLogo".into(),
            "-NoProfile".into(),
            "-EncodedCommand".into(),
            STANDARD.encode(bytes),
        ],
    )
}

fn endpoint(raw: &str) -> Result<(), String> {
    let url = tauri::Url::parse(raw).map_err(|_| "Enter a valid HTTP or HTTPS URL.".to_string())?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("Use an HTTP or HTTPS URL without embedded credentials.".into());
    }
    Ok(())
}

impl OpenCode {
    fn config(&self, v2: bool) -> Result<Value, String> {
        let mut config = Map::new();
        if let Some(model) = &self.model {
            endpoint(&model.base_url)?;
            if model.model_id.trim().is_empty() {
                return Err("Enter the model ID used by your provider.".into());
            }
            let mut provider = if v2 {
                json!({"name":"Kestrel Model","package":"@opencode/ai/providers/openai-compatible",
                    "settings":{"baseURL":model.base_url},"models":{ (model.model_id.as_str()): {"name":model.model_id}}})
            } else {
                json!({"name":"Kestrel Model","npm":"@ai-sdk/openai-compatible",
                    "options":{"baseURL":model.base_url},"models":{ (model.model_id.as_str()): {"name":model.model_id}}})
            };
            if !model.key_variable.is_empty() {
                if !model
                    .key_variable
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
                {
                    return Err("Enter an environment variable name for the API key.".into());
                }
                if env::var_os(&model.key_variable).is_none_or(|value| value.is_empty()) {
                    return Err(format!(
                        "Set {} in Windows and reopen Kestrel.",
                        model.key_variable
                    ));
                }
                provider["env"] = json!([model.key_variable]);
                if !v2 {
                    provider["options"]["apiKey"] =
                        json!(format!("{{env:{}}}", model.key_variable));
                }
            }
            config.insert(
                if v2 { "providers" } else { "provider" }.into(),
                json!({"kestrel-model":provider}),
            );
            config.insert(
                "model".into(),
                json!(format!("kestrel-model/{}", model.model_id)),
            );
        }
        let mut servers = Map::new();
        for server in &self.servers {
            let (name, value) = match server {
                McpServer::Local { name, command } => {
                    if command.first().is_none_or(|item| item.trim().is_empty()) {
                        return Err("Enter an executable for the local MCP server.".into());
                    }
                    (name, json!({"type":"local","command":command}))
                }
                McpServer::Remote { name, url } => {
                    endpoint(url)?;
                    (name, json!({"type":"remote","url":url}))
                }
            };
            servers.insert(name.clone(), value);
        }
        if !servers.is_empty() {
            config.insert(
                "mcp".into(),
                if v2 {
                    json!({"servers":servers})
                } else {
                    json!(servers)
                },
            );
        }
        Ok(Value::Object(config))
    }
}

impl Launch {
    pub fn command(self, cwd: &Path, data: &Path) -> Result<CommandBuilder, String> {
        let path = locate(self.executable.trim()).ok_or_else(|| {
            format!(
                "{} executable was not found. Set its path in Agent settings and open a new tab.",
                self.name
            )
        })?;
        let mut args = self.args;
        if args.iter().any(|arg| arg.chars().any(char::is_control)) {
            return Err("Agent arguments must be plain text.".into());
        }
        let config = if let Some(settings) = self.open_code {
            let (program, version_args) = program_and_args(&path, &["--version".into()]);
            let output = Command::new(program)
                .args(version_args)
                .current_dir(cwd)
                .creation_flags(super::pty::NO_WINDOW)
                .stdin(Stdio::null())
                .output()
                .map_err(|error| format!("Could not check OpenCode: {error}"))?;
            if !output.status.success() {
                return Err(
                    "OpenCode did not report a version. Check its executable in Agent settings."
                        .into(),
                );
            }
            let version = String::from_utf8_lossy(&output.stdout);
            let major = version
                .split_whitespace()
                .find_map(|word| {
                    word.trim_start_matches('v')
                        .split_once('.')?
                        .0
                        .parse::<u32>()
                        .ok()
                })
                .ok_or("Could not identify the OpenCode version.")?;
            let v2 = major >= 2;
            if v2 && !args.iter().any(|arg| arg == "--standalone") {
                args.insert(0, "--standalone".into());
            }
            Some(settings.config(v2)?)
        } else {
            None
        };
        let (program, args) = program_and_args(&path, &args);
        let mut command = CommandBuilder::new(program);
        command.args(args);
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        if let Some(config) = config {
            if !config.as_object().is_some_and(Map::is_empty) {
                // The server reads opencode.json from its XDG config directory.
                // A separate profile lets different tabs keep their own config.
                let json = config.to_string();
                let mut hash = DefaultHasher::new();
                json.hash(&mut hash);
                let profile = data
                    .join("opencode-profiles")
                    .join(format!("{:016x}", hash.finish()));
                let directory = profile.join("opencode");
                fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
                let path = directory.join("opencode.json");
                if !fs::read_to_string(&path).is_ok_and(|current| current == json) {
                    crate::replace_file(&path, json.as_bytes())
                        .map_err(|error| error.to_string())?;
                }
                command.env("XDG_CONFIG_HOME", profile);
                command.env_remove("OPENCODE_CONFIG");
                command.env_remove("OPENCODE_CONFIG_CONTENT");
                command.env_remove("OPENCODE_CONFIG_DIR");
            }
        }
        Ok(command)
    }
}
