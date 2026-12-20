use crate::process::{CommandOutput, HELPER_TIMEOUT};
use std::collections::hash_map::DefaultHasher;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::hash::{Hash, Hasher};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use base64::{Engine, engine::general_purpose::STANDARD};
use portable_pty::CommandBuilder;
use serde::Deserialize;
use serde_json::{Map, Value, json};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Launch {
    name: String,
    executable: String,
    args: Vec<String>,
    open_code: Option<OpenCode>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenCode {
    model: Option<Model>,
    servers: Vec<McpServer>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Model {
    base_url: String,
    model_id: String,
    key_variable: String,
}

#[derive(Clone, Debug, Deserialize)]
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
        .or_else(|| {
            let script = dir.join(name);
            node_script(&script).then_some(script)
        })
}

fn node_script(path: &Path) -> bool {
    if path.extension().and_then(OsStr::to_str).is_some_and(|ext| {
        ["js", "mjs", "cjs"]
            .iter()
            .any(|e| ext.eq_ignore_ascii_case(e))
    }) {
        return path.is_file();
    }
    if path.extension().is_some() {
        return false;
    }
    use std::io::Read;
    let Ok(file) = fs::File::open(path) else {
        return false;
    };
    let mut bytes = Vec::new();
    if file.take(256).read_to_end(&mut bytes).is_err() {
        return false;
    }
    let prefix = String::from_utf8_lossy(&bytes);
    matches!(
        prefix.lines().next(),
        Some("#!/usr/bin/env node" | "#!/usr/bin/node")
    )
}

pub(crate) fn locate(executable: &str) -> Option<PathBuf> {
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

    if executable.eq_ignore_ascii_case("opencode")
        && let Some(appdata) = env::var_os("APPDATA")
    {
        let binary =
            PathBuf::from(appdata).join(r"npm\node_modules\@opencode\cli\bin\opencode.exe");
        if binary.is_file() {
            return Some(binary);
        }
    }

    let locations = [
        ("APPDATA", "npm"),
        ("USERPROFILE", r".local\bin"),
        ("USERPROFILE", r".bun\bin"),
        ("USERPROFILE", r"scoop\shims"),
        ("LOCALAPPDATA", r"Microsoft\WinGet\Links"),
        ("LOCALAPPDATA", r"Microsoft\WindowsApps"),
        ("LOCALAPPDATA", r"agy\bin"),
        ("LOCALAPPDATA", r"Kiro-Cli"),
        ("USERPROFILE", r".opencode\bin"),
        ("LOCALAPPDATA", r"Programs\OpenCode"),
        ("LOCALAPPDATA", r"opencode"),
        ("ProgramFiles", "nodejs"),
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
    let package = Command::new(crate::pty::shell())
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "(Get-AppxPackage -Name OpenAI.Codex | Select-Object -First 1).InstallLocation",
        ])
        .creation_flags(crate::pty::NO_WINDOW)
        .stdin(Stdio::null())
        .bounded_output(HELPER_TIMEOUT)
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
    if node_script(path) {
        let mut argv = vec![path.to_string_lossy().into_owned()];
        argv.extend_from_slice(args);
        return (
            locate("node").unwrap_or_else(|| PathBuf::from("node.exe")),
            argv,
        );
    }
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
        crate::pty::shell(),
        vec![
            "-NoLogo".into(),
            "-NoProfile".into(),
            "-EncodedCommand".into(),
            STANDARD.encode(bytes),
        ],
    )
}

pub(crate) fn endpoint(raw: &str) -> Result<(), String> {
    let url = url::Url::parse(raw).map_err(|_| "Enter a valid HTTP or HTTPS URL.".to_string())?;
    let loopback = match url.host() {
        Some(url::Host::Domain(host)) => host.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    };
    if !(url.scheme() == "https" || (url.scheme() == "http" && loopback))
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(
            "Use HTTPS for remote services, or HTTP on localhost, without embedded credentials."
                .into(),
        );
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

pub(crate) fn open_code_major(path: &Path, cwd: &Path) -> Result<u32, String> {
    let (program, version_args) = program_and_args(path, &["--version".into()]);
    let output = Command::new(program)
        .args(version_args)
        .current_dir(cwd)
        .creation_flags(crate::pty::NO_WINDOW)
        .stdin(Stdio::null())
        .bounded_output(HELPER_TIMEOUT)
        .map_err(|error| format!("Could not check OpenCode: {error}"))?;
    if !output.status.success() {
        return Err(
            "OpenCode did not report a version. Check its executable in Agent settings.".into(),
        );
    }
    let version = String::from_utf8_lossy(&output.stdout);
    version
        .split_whitespace()
        .find_map(|word| {
            word.trim_start_matches('v')
                .split_once('.')?
                .0
                .parse::<u32>()
                .ok()
        })
        .ok_or_else(|| "Could not identify the OpenCode version.".to_owned())
}

impl Launch {
    pub(crate) fn discovered(agent: &DetectedAgent) -> Self {
        Self {
            name: agent.name.clone(),
            executable: agent.path.to_string_lossy().into_owned(),
            args: Vec::new(),
            open_code: None,
        }
    }

    pub(crate) fn resolved(mut self, path: &Path) -> Self {
        self.executable = path.to_string_lossy().into_owned();
        self
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub fn command(self, cwd: &Path, data: &Path) -> Result<CommandBuilder, String> {
        let path = locate(self.executable.trim()).ok_or_else(|| {
            format!(
                "{} executable was not found. Set its path in Agent settings and open a new tab.",
                self.name
            )
        })?;
        let mut args = self.args;
        if !args
            .iter()
            .any(|a| matches!(a.as_str(), "--no-daemon" | "login" | "--remote"))
            && needs_no_daemon(&path)
        {
            args.insert(0, "--no-daemon".into());
        }
        if args.iter().any(|arg| {
            arg.chars()
                .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
        }) {
            return Err("Agent arguments must be plain text.".into());
        }
        let config = if let Some(settings) = self.open_code {
            let v2 = open_code_major(&path, cwd)? >= 2;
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
        // A freshly installed Node may not yet be in this process's inherited PATH.
        if let Some(node) = locate("node") {
            let inherited = env::var_os("PATH").unwrap_or_default();
            let paths = node
                .parent()
                .map(Path::to_owned)
                .into_iter()
                .chain(env::split_paths(&inherited));
            command.env("PATH", env::join_paths(paths).map_err(|e| e.to_string())?);
        }
        if let Some(config) = config
            && !config.as_object().is_some_and(Map::is_empty)
        {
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
                crate::runtime::replace_file(&path, json.as_bytes())
                    .map_err(|error| error.to_string())?;
            }
            command.env("XDG_CONFIG_HOME", profile);
            command.env_remove("OPENCODE_CONFIG");
            command.env_remove("OPENCODE_CONFIG_CONTENT");
            command.env_remove("OPENCODE_CONFIG_DIR");
        }
        Ok(command)
    }
}

pub(crate) fn installation(id: &str) -> Option<(&'static str, &'static str)> {
    match id {
        "claude" => Some((
            "WinGet · Anthropic.ClaudeCode",
            "https://code.claude.com/docs/en/setup",
        )),
        "codex" => Some(("npm · @openai/codex", "https://github.com/openai/codex")),
        "opencode" => Some((
            "OpenCode official Windows CLI archive",
            "https://opencode.ai/docs/",
        )),
        _ => None,
    }
}

/// Called only after the application's explicit install confirmation.
pub(crate) fn install(id: &str) -> Result<(), String> {
    let mut command = match id {
        "claude" => {
            let exe=locate("winget").ok_or("WinGet is required to install Claude Code; install Windows App Installer and retry")?;
            let mut c = Command::new(exe);
            c.args([
                "install",
                "--id",
                "Anthropic.ClaudeCode",
                "--exact",
                "--source",
                "winget",
                "--accept-source-agreements",
                "--accept-package-agreements",
                "--disable-interactivity",
            ]);
            c
        }
        "codex" => {
            if locate("npm").is_none() {
                let winget=locate("winget").ok_or("Node.js LTS and npm are required; install Windows App Installer to enable their automatic installation")?;
                let node = Command::new(winget)
                    .args([
                        "install",
                        "--id",
                        "OpenJS.NodeJS.LTS",
                        "--exact",
                        "--source",
                        "winget",
                        "--accept-source-agreements",
                        "--accept-package-agreements",
                        "--disable-interactivity",
                    ])
                    .creation_flags(crate::pty::NO_WINDOW)
                    .stdin(Stdio::null())
                    .bounded_output(crate::process::INSTALL_TIMEOUT)
                    .map_err(|e| e.to_string())?;
                install_result(node)?;
            }
            let npm = locate("npm").ok_or(
                "Node.js installed but npm is not yet available; restart Kestrel and retry",
            )?;
            let package = "@openai/codex";
            let args = vec!["install".into(), "--global".into(), package.into()];
            let (program, args) = program_and_args(&npm, &args);
            let mut c = Command::new(program);
            c.args(args);
            c
        }
        "opencode" => {
            let arch = match std::env::consts::ARCH {
                "x86_64" => "x64",
                "aarch64" => "arm64",
                _ => return Err("OpenCode has no supported installer for this architecture".into()),
            };
            let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
            let archive = temp.path().join("opencode.zip");
            let extracted = temp.path().join("unpacked");
            let dest = PathBuf::from(
                env::var_os("USERPROFILE").ok_or("The Windows user profile is unavailable")?,
            )
            .join(r".local\bin");
            fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
            let script = format!(
                "$ErrorActionPreference='Stop'; Invoke-WebRequest -Uri 'https://opencode.ai/update/api/latest/cli/opencode/opencode-windows-{arch}.zip' -OutFile {}; Expand-Archive -LiteralPath {} -DestinationPath {}; $binary=Get-ChildItem -LiteralPath {} -Filter 'opencode.exe' -Recurse | Select-Object -First 1; if (!$binary) {{throw 'The archive did not contain opencode.exe'}}; Copy-Item -LiteralPath $binary.FullName -Destination {} -Force",
                quote_ps(&archive.to_string_lossy()),
                quote_ps(&archive.to_string_lossy()),
                quote_ps(&extracted.to_string_lossy()),
                quote_ps(&extracted.to_string_lossy()),
                quote_ps(&dest.join("opencode.exe").to_string_lossy())
            );
            let result = Command::new(crate::pty::shell())
                .args(["-NoProfile", "-NonInteractive", "-Command", &script])
                .creation_flags(crate::pty::NO_WINDOW)
                .stdin(Stdio::null())
                .bounded_output(crate::process::INSTALL_TIMEOUT)
                .map_err(|e| e.to_string())?;
            return install_result(result);
        }
        _ => return Err("Configure an executable for this custom agent in Agent settings".into()),
    };
    let result = command
        .creation_flags(crate::pty::NO_WINDOW)
        .stdin(Stdio::null())
        .bounded_output(crate::process::INSTALL_TIMEOUT)
        .map_err(|e| e.to_string())?;
    install_result(result)
}

fn install_result(output: std::process::Output) -> Result<(), String> {
    if output.status.success() {
        return Ok(());
    }
    let message = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Err(format!(
        "Installation failed: {}",
        message
            .chars()
            .rev()
            .take(1800)
            .collect::<String>()
            .chars()
            .rev()
            .collect::<String>()
    ))
}

#[cfg(test)]
mod discovery_tests {
    use super::*;
    #[test]
    fn installers_are_allowlisted_and_connection_urls_require_encryption() {
        assert!(endpoint("https://example.test/v1").is_ok());
        assert!(endpoint("http://localhost:11434/v1").is_ok());
        assert!(endpoint("http://127.0.0.1:11434").is_ok());
        assert!(endpoint("http://[::1]:11434").is_ok());
        assert!(endpoint("http://example.test/v1").is_err());
        assert!(endpoint("https://user:secret@example.test").is_err());
        assert!(installation("claude").is_some());
        assert!(installation("unknown;cmd").is_none());
    }
}

// The Store app ships the CLI without the separate daemon package.
fn needs_no_daemon(path: &Path) -> bool {
    use crate::process::CommandOutput;
    path.ends_with(r"app/resources/codex.exe")
        && path
            .components()
            .any(|p| p.as_os_str().to_string_lossy().starts_with("OpenAI.Codex_"))
        && Command::new(path)
            .arg("--help")
            .bounded_output(std::time::Duration::from_secs(2))
            .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).contains("--no-daemon"))
}

/// Starts a supported agent inside a new Runtime tab through the socket API.
pub(crate) fn launch_managed(
    client: &crate::runtime::RuntimeClient,
    target: &str,
) -> Result<(), String> {
    start_named(client, target, None).map(drop)
}

pub(crate) fn start_named(
    client: &crate::runtime::RuntimeClient,
    target: &str,
    detected: Option<PathBuf>,
) -> Result<String, String> {
    let label = match target {
        "codex" => "Codex",
        "claude" => "Claude",
        "opencode" => "OpenCode",
        "agy" => "Antigravity",
        "kiro-cli" => "Kiro CLI",
        _ => return Err("That agent has no native Runtime integration.".into()),
    };
    let manual_handoff = detected.is_some();
    let executable = detected
        .or_else(|| locate(target))
        .filter(|p| {
            p.is_absolute()
                && p.is_file()
                && p.file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case(target))
        })
        .ok_or_else(|| {
            format!("{label} was not found. Install its CLI or configure a launcher.")
        })?;
    let path = env::var_os("PATH").unwrap_or_default();
    let directories = executable
        .parent()
        .into_iter()
        .map(Path::to_owned)
        .chain(env::split_paths(&path));
    let pane_path = env::join_paths(directories).map_err(|error| error.to_string())?;
    let pane_path = format!("PATH={}", pane_path.to_string_lossy());
    client.wait_until_ready()?;
    let workspace = match client.workspace()? {
        Some(workspace) => workspace,
        None => {
            client.open_shell(None)?;
            client
                .workspace()?
                .ok_or("The runtime did not create its first workspace.")?
        }
    };
    let tab = client.request(&[
        "tab",
        "create",
        "--workspace",
        &workspace,
        "--label",
        label,
        "--cwd",
        client.cwd(),
        "--env",
        &pane_path,
        "--focus",
    ])?;
    let pane = tab["root_pane"]["pane_id"]
        .as_str()
        .ok_or("The runtime did not return a pane ID.")?;
    let id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_millis();
    let name = format!("kestrel-{target}-{id:x}");
    let mut args = vec![
        "agent",
        "start",
        &name,
        "--kind",
        target,
        "--pane",
        pane,
        "--timeout",
        "12000",
    ];
    if target == "opencode" && open_code_major(&executable, Path::new(client.cwd()))? >= 2 {
        args.extend(["--", "--standalone"]);
    }
    if target == "codex" && needs_no_daemon(&executable) {
        args.extend(["--", "--no-daemon"]);
        if manual_handoff {
            args.push("--no-alt-screen")
        }
    }
    if let Err(error) = client.request(&args) {
        // Herdr can report a blocked launch after opening the trust picker.
        // Keep this exact named pane for read-only collection after manual input.
        if !manual_handoff
            || !client.request(&["agent", "get", &name]).is_ok_and(|state| {
                let agent = &state["agent"];
                agent["name"] == name
                    && agent["pane_id"] == pane
                    && agent["agent_status"] == "blocked"
            })
        {
            return Err(error);
        }
    }
    Ok(name)
}

#[derive(Debug, Clone)]
pub(crate) struct DetectedAgent {
    pub id: String,
    pub name: String,
    pub command: String,
    pub path: PathBuf,
}

#[derive(Debug, Default, Clone)]
pub(crate) struct Discovery {
    pub paths: std::collections::HashMap<String, Option<PathBuf>>,
    pub found: Vec<DetectedAgent>,
}

const CATALOG: &[(&str, &str, &[&str])] = &[
    ("codex", "Codex", &["codex"]),
    ("claude", "Claude", &["claude"]),
    ("opencode", "OpenCode", &["opencode"]),
    (
        "antigravity-cli",
        "Antigravity",
        &["antigravity-cli", "agy"],
    ),
    ("copilot", "GitHub Copilot", &["copilot"]),
    ("aider", "Aider", &["aider"]),
    ("goose", "Goose", &["goose"]),
    ("amp", "Amp", &["amp"]),
    ("qwen", "Qwen Code", &["qwen"]),
    ("droid", "Factory Droid", &["droid"]),
    ("continue", "Continue", &["cn"]),
    ("cline", "Cline", &["cline"]),
    ("kilo", "Kilo Code", &["kilo"]),
    ("kiro", "Kiro CLI", &["kiro-cli"]),
    ("pi", "Pi", &["pi"]),
    ("openhands", "OpenHands", &["openhands"]),
    ("cursor-agent", "Cursor Agent", &["cursor-agent"]),
    ("auggie", "Augment", &["auggie"]),
    ("codebuff", "Codebuff", &["codebuff"]),
    ("qoder", "Qoder", &["qodercli"]),
];

fn discovery_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<_> = env::var_os("PATH")
        .into_iter()
        .flat_map(|p| env::split_paths(&p).collect::<Vec<_>>())
        .collect();
    for (variable, relative) in [
        ("APPDATA", "npm"),
        ("LOCALAPPDATA", r"pnpm"),
        ("USERPROFILE", r".local\bin"),
        ("USERPROFILE", r".bun\bin"),
        ("USERPROFILE", r".cargo\bin"),
        ("USERPROFILE", r".npm-global"),
        ("USERPROFILE", r"scoop\shims"),
        ("ProgramData", r"chocolatey\bin"),
        ("LOCALAPPDATA", r"Microsoft\WinGet\Links"),
        ("LOCALAPPDATA", r"Microsoft\WindowsApps"),
        ("LOCALAPPDATA", r"agy\bin"),
        ("LOCALAPPDATA", r"Kiro-Cli"),
        ("USERPROFILE", r".opencode\bin"),
        ("LOCALAPPDATA", r"Programs\OpenCode"),
        ("LOCALAPPDATA", "opencode"),
        ("ProgramFiles", "nodejs"),
        ("USERPROFILE", r".claude\local"),
    ] {
        if let Some(base) = env::var_os(variable) {
            dirs.push(PathBuf::from(base).join(relative));
        }
    }
    for (variable, relative) in [
        ("APPDATA", "Python"),
        ("LOCALAPPDATA", r"Programs\Python"),
        ("USERPROFILE", r".local\share\uv\tools"),
        ("USERPROFILE", r".local\share\pipx\venvs"),
    ] {
        if let Some(base) = env::var_os(variable)
            && let Ok(entries) = fs::read_dir(PathBuf::from(base).join(relative))
        {
            dirs.extend(entries.flatten().map(|entry| entry.path().join("Scripts")));
        }
    }
    dirs
}

fn registry_commands() -> (Vec<PathBuf>, Vec<PathBuf>) {
    // Read installation metadata, never source shell profiles or run discovered commands.
    let script = r#"[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); $apps=@(foreach($root in @('HKCU:\Software\Microsoft\Windows\CurrentVersion\App Paths','HKLM:\Software\Microsoft\Windows\CurrentVersion\App Paths')) {if(Test-Path -LiteralPath $root){Get-ChildItem -LiteralPath $root -ErrorAction SilentlyContinue | ForEach-Object { $value=$_.GetValue(''); if($value){$value} }}}); @{paths=@(@([Environment]::GetEnvironmentVariable('Path','User'),[Environment]::GetEnvironmentVariable('Path','Machine')) | Where-Object {$_} | ForEach-Object {[Environment]::ExpandEnvironmentVariables($_)});apps=$apps} | ConvertTo-Json -Compress"#;
    let result = Command::new(crate::pty::shell())
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(crate::pty::NO_WINDOW)
        .stdin(Stdio::null())
        .bounded_output(HELPER_TIMEOUT);
    let Some(data) = result
        .ok()
        .filter(|r| r.status.success())
        .and_then(|r| serde_json::from_slice::<Value>(&r.stdout).ok())
    else {
        return (Vec::new(), Vec::new());
    };
    let paths = data["paths"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .flat_map(|s| env::split_paths(OsStr::new(s)))
        .collect();
    let apps = data["apps"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|s| PathBuf::from(s.trim_matches('"')))
        .collect();
    (paths, apps)
}

fn command_in(executable: &str, dirs: &[PathBuf], apps: &[PathBuf]) -> Option<PathBuf> {
    let path = Path::new(executable);
    if path.is_absolute() {
        return path.is_file().then(|| path.to_owned());
    }
    if path.components().count() != 1
        || !executable
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    {
        return None;
    }
    for dir in dirs.iter().filter(|d| d.is_absolute()) {
        if executable == "opencode" && dir.join("opencode.cmd").is_file() {
            let native = dir.join(r"node_modules\@opencode\cli\bin\opencode.exe");
            if native.is_file() {
                return Some(native);
            }
        }
        let found = if path.extension().is_some() {
            let p = dir.join(path);
            p.is_file().then_some(p)
        } else {
            executable_in(dir, executable)
        };
        if found.is_some() {
            return found;
        }
    }
    apps.iter()
        .find(|path| {
            path.is_file()
                && console_executable(path)
                && path
                    .file_stem()
                    .and_then(OsStr::to_str)
                    .is_some_and(|name| {
                        name.eq_ignore_ascii_case(executable.trim_end_matches(".exe"))
                    })
        })
        .cloned()
}

fn console_executable(path: &Path) -> bool {
    // App Paths includes desktop programs with CLI-like names. Read the PE
    // subsystem instead of starting a program just to classify it.
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut dos = [0u8; 64];
    if file.read_exact(&mut dos).is_err() || &dos[..2] != b"MZ" {
        return false;
    }
    let offset = u32::from_le_bytes(dos[60..64].try_into().unwrap());
    if offset > 1024 * 1024 || file.seek(SeekFrom::Start(offset as u64)).is_err() {
        return false;
    }
    let mut pe = [0u8; 94];
    if file.read_exact(&mut pe).is_err() || &pe[..4] != b"PE\0\0" {
        return false;
    }
    u16::from_le_bytes([pe[92], pe[93]]) == 3
}

fn npm_packages(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut packages = Vec::new();
    for root in roots {
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with('@') {
                if let Ok(scoped) = fs::read_dir(entry.path()) {
                    packages.extend(scoped.flatten().map(|e| e.path()));
                }
            } else if !entry.file_name().to_string_lossy().starts_with('.') {
                packages.push(entry.path());
            }
        }
    }
    packages
}

fn npm_agents(package: &Path) -> Vec<DetectedAgent> {
    let manifest = package.join("package.json");
    if !fs::metadata(&manifest).is_ok_and(|m| m.len() <= 128 * 1024) {
        return Vec::new();
    }
    let Some(data) = fs::read(&manifest)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
    else {
        return Vec::new();
    };
    let Some(name) = data["name"].as_str() else {
        return Vec::new();
    };
    if name.eq_ignore_ascii_case("@google/gemini-cli") {
        return Vec::new();
    }
    let text =
        format!("{} {} {}", name, data["description"], data["keywords"]).to_ascii_lowercase();
    let known = [
        "@anthropic-ai/claude-code",
        "@openai/codex",
        "@opencode/cli",
        "opencode-ai",
        "@github/copilot",
        "@qwen-code/qwen-code",
        "@continuedev/cli",
        "@badlogic/pi-coding-agent",
        "@sourcegraph/amp",
        "@kilocode/cli",
        "@augmentcode/auggie",
    ];
    // ponytail: unknown npm CLIs require explicit coding-agent metadata; other
    // installation formats use the catalog or a configured custom launcher.
    if !known.contains(&name)
        && ![
            "coding agent",
            "coding-agent",
            "coding assistant",
            "coding-assistant",
            "code assistant",
            "ai-agent",
            "agentic coding",
        ]
        .iter()
        .any(|term| text.contains(term))
    {
        return Vec::new();
    }
    let bins: Vec<(String, String)> = if let Some(bin) = data["bin"].as_str() {
        vec![(
            name.rsplit('/').next().unwrap_or(name).to_owned(),
            bin.into(),
        )]
    } else {
        data["bin"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
            .collect()
    };
    let Ok(base) = fs::canonicalize(package) else {
        return Vec::new();
    };
    bins.into_iter()
        .filter_map(|(command, bin)| {
            if command.is_empty()
                || !command
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
            {
                return None;
            }
            let path = fs::canonicalize(package.join(bin)).ok()?;
            if !path.starts_with(&base) || !path.is_file() {
                return None;
            }
            let extension = path
                .extension()
                .and_then(OsStr::to_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            if !["exe", "com", "cmd", "bat", "ps1"].contains(&extension.as_str())
                && !node_script(&path)
            {
                return None;
            }
            Some(DetectedAgent {
                id: format!("npm:{name}:{command}"),
                name: name.into(),
                command,
                path,
            })
        })
        .collect()
}

fn command_key(command: &str) -> String {
    let lower = command.to_ascii_lowercase();
    for suffix in [".exe", ".com", ".cmd", ".bat", ".ps1"] {
        if let Some(stem) = lower.strip_suffix(suffix) {
            return stem.to_owned();
        }
    }
    lower
}

fn known_agent_family(value: &str) -> Option<&'static str> {
    if value.eq_ignore_ascii_case("@opencode/cli") {
        return Some("opencode");
    }
    let key = command_key(
        Path::new(value)
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or(value),
    );
    match key.as_str() {
        "claude-code" => Some("claude"),
        "open-code" | "opencode2" | "opencode-ai" => Some("opencode"),
        "antigravity" => Some("antigravity-cli"),
        "github-copilot" | "github copilot" => Some("copilot"),
        _ => CATALOG
            .iter()
            .find(|(id, _, aliases)| id == &key || aliases.iter().any(|alias| *alias == key))
            .map(|(id, _, _)| *id),
    }
}

pub(crate) fn discover(candidates: Vec<(String, String, String)>) -> Discovery {
    let mut dirs = discovery_dirs();
    let (registered, apps) = registry_commands();
    dirs.extend(registered);
    let mut seen_dirs = std::collections::HashSet::new();
    dirs.retain(|p| p.is_absolute() && seen_dirs.insert(p.to_string_lossy().to_ascii_lowercase()));
    let mut result = Discovery::default();
    let mut commands = std::collections::HashSet::new();
    let mut families = std::collections::HashSet::new();
    for (id, name, executable) in &candidates {
        let path = command_in(executable, &dirs, &apps)
            .or_else(|| locate(executable))
            .or_else(|| {
                (executable == "antigravity-cli")
                    .then(|| command_in("agy", &dirs, &apps))
                    .flatten()
            });
        result.paths.insert(id.clone(), path.clone());
        if let Some(path) = path {
            let command = if Path::new(executable).is_absolute() || executable == "antigravity-cli"
            {
                path.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            } else {
                executable.clone()
            };
            commands.insert(command_key(&command));
            if let Some(family) = known_agent_family(id).or_else(|| known_agent_family(&command)) {
                families.insert(family);
            }
            result.found.push(DetectedAgent {
                id: id.clone(),
                name: name.clone(),
                command,
                path,
            });
        }
    }
    for &(id, name, aliases) in CATALOG {
        if families.contains(id) {
            continue;
        }
        for alias in aliases {
            if commands.contains(&command_key(alias)) {
                continue;
            }
            if let Some(path) = command_in(alias, &dirs, &apps) {
                let key = id.to_owned();
                result.paths.insert(key.clone(), Some(path.clone()));
                commands.insert(command_key(alias));
                families.insert(id);
                result.found.push(DetectedAgent {
                    id: key,
                    name: name.into(),
                    command: (*alias).into(),
                    path,
                });
                break;
            }
        }
    }
    let mut roots: Vec<_> = dirs
        .iter()
        .flat_map(|d| [d.join("node_modules"), d.join(r"..\lib\node_modules")])
        .collect();
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        roots.push(PathBuf::from(local).join(r"pnpm\global\5\node_modules"));
    }
    if let Some(home) = env::var_os("USERPROFILE") {
        roots.push(PathBuf::from(home).join(r".bun\install\global\node_modules"));
    }
    roots.sort();
    roots.dedup();
    for package in npm_packages(&roots) {
        for mut agent in npm_agents(&package) {
            if let Some(family) =
                known_agent_family(&agent.command).or_else(|| known_agent_family(&agent.name))
            {
                if !families.insert(family) {
                    continue;
                }
                agent.id = family.to_owned();
                if let Some((_, name, _)) = CATALOG.iter().find(|(id, _, _)| *id == family) {
                    agent.name = (*name).to_owned();
                }
            }
            if commands.insert(command_key(&agent.command)) {
                result
                    .paths
                    .insert(agent.id.clone(), Some(agent.path.clone()));
                result.found.push(agent);
            }
        }
    }
    result.found.sort_by_key(|a| a.name.to_ascii_lowercase());
    result
}

#[cfg(test)]
mod system_discovery_tests {
    use super::*;
    #[test]
    fn gemini_is_not_reintroduced_by_npm_discovery() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("package.json"), r#"{"name":"@google/gemini-cli","description":"AI coding agent","bin":{"gemini":"cli.js"}}"#).unwrap();
        assert!(npm_agents(temp.path()).is_empty());
        assert!(installation("gemini").is_none());
        assert!(!CATALOG.iter().any(|entry| entry.0 == "gemini"));
    }

    #[test]
    fn resolves_real_commands_and_reads_npm_bins_without_executing_them() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        fs::write(dir.join("claude.cmd"), "do not execute").unwrap();
        assert_eq!(
            command_in("claude", &[dir.to_owned()], &[]),
            Some(dir.join("claude.cmd"))
        );
        assert!(command_in("claude; echo bad", &[dir.to_owned()], &[]).is_none());
        let mut image = vec![0u8; 158];
        image[..2].copy_from_slice(b"MZ");
        image[60..64].copy_from_slice(&64u32.to_le_bytes());
        image[64..68].copy_from_slice(b"PE\0\0");
        image[156] = 2;
        fs::write(dir.join("desktop.exe"), &image).unwrap();
        assert!(!console_executable(&dir.join("desktop.exe")));
        image[156] = 3;
        fs::write(dir.join("console.exe"), &image).unwrap();
        assert!(console_executable(&dir.join("console.exe")));
        let package = dir.join("test-agent");
        fs::create_dir(&package).unwrap();
        fs::write(package.join("cli.js"), "do not execute").unwrap();
        fs::write(
            package.join("package.json"),
            r#"{"name":"test-agent","description":"A coding agent","bin":{"test-ai":"cli.js"}}"#,
        )
        .unwrap();
        let found = npm_agents(&package);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].command, "test-ai");
        fs::write(
            package.join("cli"),
            "#!/usr/bin/env node\n// UTF-8 is safe: π",
        )
        .unwrap();
        fs::write(
            package.join("package.json"),
            r#"{"name":"test-agent","description":"A coding agent","bin":{"test-ai":"cli"}}"#,
        )
        .unwrap();
        assert_eq!(npm_agents(&package).len(), 1);
        fs::write(package.join("package.json"),r#"{"name":"test-agent","description":"A coding agent","bin":{"escape":"../claude.cmd"}}"#).unwrap();
        assert!(npm_agents(&package).is_empty());
    }
}
