//! A terminal snapshot cannot guarantee that the next keystroke reaches a composer.
//! Only send tasks on dedicated protocol pipes. Never answer server requests.
use crate::process::CommandOutput;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const MANUAL: &str = "Automatic session unavailable. Check sign-in and workspace permissions, then use Runtime for manual handoff.";
const INTERRUPTED: &str =
    "Session interrupted. The task may have started. Check changes before retrying.";

pub(super) struct Progress {
    started: Instant,
    activity: std::sync::Mutex<(&'static str, Instant)>,
    sent: AtomicBool,
}

impl Default for Progress {
    fn default() -> Self {
        let started = Instant::now();
        Self {
            started,
            activity: std::sync::Mutex::new(("Checking CLI", started)),
            sent: AtomicBool::new(false),
        }
    }
}

impl Progress {
    pub(super) fn mark(&self, stage: &'static str) {
        *self.activity.lock().unwrap() = (stage, Instant::now());
    }

    pub(super) fn label(&self) -> String {
        let (stage, last) = *self.activity.lock().unwrap();
        let elapsed = self.started.elapsed().as_secs();
        let quiet = last.elapsed().as_secs();
        if quiet >= 30 {
            format!("{stage} ({elapsed}s) - no updates for {quiet}s")
        } else {
            format!("{stage} ({elapsed}s)")
        }
    }
}

pub(super) fn run(
    cli: &str,
    path: &Path,
    cwd: &str,
    prompt: String,
    cancel: Arc<AtomicBool>,
    progress: Arc<Progress>,
) -> Result<String, String> {
    let mut cmd = Command::new(path);
    if !path.is_absolute()
        || !path.is_file()
        || !path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("exe"))
    {
        return Err(MANUAL.into());
    }
    match cli {
        "agy" | "opencode" => {
            cmd.arg("acp");
        }
        "kiro-cli" => {
            cmd.args(["acp", "--workspace-trust", "untrusted"]);
        }
        "codex" => {
            cmd.args(["app-server", "--listen", "stdio://"]);
        }
        _ => return Err(MANUAL.into()),
    }
    if cancel.load(Ordering::Acquire) {
        return Err("Stopped".into());
    }
    // Older versions may interpret an unknown subcommand as a chat prompt.
    let help = Command::new(path)
        .arg("--help")
        .stdin(Stdio::null())
        .env("OPENCODE_DISABLE_AUTOUPDATE", "1")
        .bounded_output(Duration::from_secs(6))
        .map_err(|_| MANUAL)?;
    let command = if cli == "codex" { "app-server" } else { "acp" };
    let advertises = |bytes: &[u8]| {
        String::from_utf8_lossy(bytes)
            .lines()
            .any(|l| l.split_whitespace().next() == Some(command))
    };
    if cli == "kiro-cli" {
        // Kiro hides acp from its top-level help. Require the explicit trust switch.
        let h = Command::new(path)
            .args(["acp", "--help"])
            .stdin(Stdio::null())
            .bounded_output(Duration::from_secs(6))
            .map_err(|_| MANUAL)?;
        let usage = String::from_utf8_lossy(&h.stdout);
        if !h.status.success()
            || !usage.contains("kiro-cli acp")
            || !usage.contains("--workspace-trust")
            || !usage.contains("untrusted")
        {
            return Err(MANUAL.into());
        }
    } else if !help.status.success() || !(advertises(&help.stdout) || advertises(&help.stderr)) {
        return Err(MANUAL.into());
    }
    if cancel.load(Ordering::Acquire) {
        return Err("Stopped".into());
    }
    progress.mark("Starting session");
    let (mut child, _job) = crate::process::spawn_owned(
        cmd.current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null()),
    )
    .map_err(|_| MANUAL)?;
    let input = child.stdin.take().ok_or(MANUAL)?;
    let output = child.stdout.take().ok_or(MANUAL)?;
    let (tx, rx) = mpsc::sync_channel(1);
    let folder = cwd.to_owned();
    let stop = cancel.clone();
    let flag = progress.clone();
    let codex = cli == "codex";
    std::thread::Builder::new()
        .spawn(move || {
            let result = exchange(
                BufReader::new(output),
                input,
                codex,
                &folder,
                &prompt,
                &stop,
                &flag,
            );
            let _ = tx.send(result);
        })
        .map_err(|_| MANUAL)?;
    let start = Instant::now();
    loop {
        let dispatched = progress.sent.load(Ordering::Acquire);
        if cancel.load(Ordering::Acquire)
            || start.elapsed() > Duration::from_secs(if dispatched { 320 } else { 25 })
        {
            return Err(if dispatched {
                "Session stopped or timed out (320s limit). Check changes before retrying."
            } else {
                "Session did not become ready within 25s. Use Runtime for manual handoff."
            }
            .into());
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Ok(text)) => return Ok(text),
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            _ => {
                return Err(if progress.sent.load(Ordering::Acquire) {
                    INTERRUPTED
                } else {
                    MANUAL
                }
                .into());
            }
        }
    }
}

fn idle_thread(t: &Value, cwd: &str) -> Result<String, ()> {
    if t["status"]["type"] != "idle" || t["cwd"].as_str().map(Path::new) != Some(Path::new(cwd)) {
        return Err(());
    }
    t["id"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .ok_or(())
}

fn exchange(
    mut reader: BufReader<impl std::io::Read>,
    mut writer: impl Write,
    codex: bool,
    cwd: &str,
    prompt: &str,
    cancel: &AtomicBool,
    progress: &Progress,
) -> Result<String, ()> {
    use std::io::Read;
    let mut send = |mut msg: Value| {
        if cancel.load(Ordering::Acquire) {
            return Err(());
        }
        if !codex {
            msg["jsonrpc"] = json!("2.0")
        }
        let dispatch = matches!(
            msg["method"].as_str(),
            Some("session/prompt" | "turn/start")
        );
        if dispatch {
            progress.sent.store(true, Ordering::Release)
        }
        writeln!(writer, "{msg}")
            .and_then(|_| writer.flush())
            .map_err(|_| ())?;
        if dispatch {
            progress.mark("Task sent");
        }
        Ok::<(), ()>(())
    };
    let buffered = std::cell::Cell::new(false);
    let mut next = |check_queue: bool| {
        let mut line = String::new();
        reader
            .by_ref()
            .take(1024 * 1024)
            .read_line(&mut line)
            .map_err(|_| ())?;
        if (check_queue && !reader.buffer().is_empty())
            || !line.ends_with('\n')
            || cancel.load(Ordering::Acquire)
        {
            return Err(());
        }
        let m: Value = serde_json::from_str(&line).map_err(|_| ())?;
        if !m.is_object()
            || m.get("error").is_some()
            || (m.get("method").is_some() && m.get("id").is_some())
            || (!codex && m["jsonrpc"] != "2.0")
        {
            return Err(());
        }
        buffered.set(!reader.buffer().is_empty());
        Ok(m)
    };
    let response = |m: Value, id: u64| {
        if m["id"] == id && m["result"].is_object() && m.get("method").is_none() {
            Ok(m["result"].clone())
        } else {
            Err(())
        }
    };
    let info = json!({"name":"kestrel","version":env!("CARGO_PKG_VERSION")});
    let mut text = String::new();
    if codex {
        // Replies and notifications share the pipe. Drain complete startup batches,
        // accepting only known informational events and a single matching reply.
        let mut mode: Option<String> = None;
        let mut thread_id: Option<String> = None;
        let mut startup = |expected: u64| -> Result<Value, ()> {
            let mut reply = None;
            loop {
                let m = next(false)?;
                let p = &m["params"];
                let mut observed_mode = None;
                let mut observed_thread = None;
                match m["method"].as_str() {
                    None if reply.is_none() => {
                        let r = response(m, expected)?;
                        match expected {
                            1 => {
                                r["userAgent"].as_str().ok_or(())?;
                            }
                            2 => {
                                observed_mode =
                                    Some(r["account"]["type"].as_str().ok_or(())?.to_owned())
                            }
                            3 | 5 => {
                                if expected == 3
                                    && r["cwd"].as_str().map(Path::new) != Some(Path::new(cwd))
                                {
                                    return Err(());
                                }
                                observed_thread = Some(idle_thread(&r["thread"], cwd)?);
                            }
                            _ => return Err(()),
                        }
                        reply = Some(r)
                    }
                    Some(
                        "remoteControl/status/changed"
                        | "skills/changed"
                        | "account/rateLimits/updated",
                    ) if p.is_object() => {}
                    Some("account/updated") => {
                        observed_mode = Some(p["authMode"].as_str().ok_or(())?.to_owned())
                    }
                    Some("thread/started") if expected >= 3 => {
                        observed_thread = Some(idle_thread(&p["thread"], cwd)?)
                    }
                    Some("mcpServer/startupStatus/updated")
                        if expected >= 3
                            && matches!(p["status"].as_str(), Some("starting" | "ready"))
                            && p["error"].is_null()
                            && p["failureReason"].is_null() =>
                    {
                        observed_thread = Some(p["threadId"].as_str().ok_or(())?.to_owned());
                    }
                    _ => return Err(()),
                }
                if let Some(new) = observed_mode {
                    if !matches!(new.as_str(), "chatgpt" | "apiKey" | "chatgptAuthTokens")
                        || mode.as_ref().is_some_and(|old| old != &new)
                    {
                        return Err(());
                    }
                    mode = Some(new)
                }
                if let Some(new) = observed_thread {
                    if thread_id.as_ref().is_some_and(|old| old != &new) {
                        return Err(());
                    }
                    thread_id = Some(new)
                }
                if !buffered.get()
                    && let Some(r) = reply
                {
                    return Ok(r);
                }
            }
        };
        send(json!({"id":1,"method":"initialize","params":{"clientInfo":info}}))?;
        startup(1)?;
        send(json!({"method":"initialized","params":{}}))?;
        send(json!({"id":2,"method":"account/read","params":{"refreshToken":false}}))?;
        startup(2)?;
        let mut start = json!({"id":3,"method":"thread/start","params":{"cwd":cwd,"ephemeral":true,"approvalPolicy":"on-request"}});
        if cfg!(test) {
            start["params"]["sandbox"] = json!("read-only")
        }
        send(start)?;
        let result = startup(3)?;
        if cfg!(test) && result["sandbox"]["type"] != "readOnly" {
            return Err(());
        }
        let id = result["thread"]["id"].as_str().ok_or(())?;
        send(json!({"id":5,"method":"thread/read","params":{"threadId":id,"includeTurns":false}}))?;
        startup(5)?;
        send(
            json!({"id":4,"method":"turn/start","params":{"threadId":id,"input":[{"type":"text","text":prompt}]}}),
        )?;
        let mut turn = None;
        loop {
            let m = next(false)?;
            if m["id"] == 4 && turn.is_none() {
                progress.mark("Turn started");
                turn = Some(response(m, 4)?["turn"]["id"].as_str().ok_or(())?.to_owned());
                continue;
            }
            let p = &m["params"];
            if m["method"] == "error" {
                return Err(());
            }
            if p["threadId"] != id {
                continue;
            }
            match m["method"].as_str() {
                Some("item/completed")
                    if p["item"]["type"] == "agentMessage"
                        && turn.is_some()
                        && p["turnId"].as_str() == turn.as_deref() =>
                {
                    text = p["item"]["text"].as_str().ok_or(())?.to_owned()
                }
                Some("turn/completed")
                    if turn.is_some()
                        && p["turn"]["id"].as_str() == turn.as_deref()
                        && p["turn"]["status"] == "completed" =>
                {
                    return Ok(text);
                }
                Some("turn/completed") => return Err(()),
                Some("item/agentMessage/delta") => progress.mark("Receiving response"),
                Some("item/started" | "item/completed") => progress.mark("Agent working"),
                _ => {}
            }
        }
    }
    send(
        json!({"id":1,"method":"initialize","params":{"protocolVersion":1,"clientCapabilities":{},"clientInfo":info}}),
    )?;
    let init = response(next(true)?, 1)?;
    if init["protocolVersion"] != 1 || !init["agentCapabilities"].is_object() {
        return Err(());
    }
    send(json!({"id":2,"method":"session/new","params":{"cwd":cwd,"mcpServers":[]}}))?;
    let session = response(next(true)?, 2)?;
    if session.as_object().unwrap().keys().any(|k| {
        !matches!(
            k.as_str(),
            "sessionId" | "modes" | "models" | "configOptions" | "_meta"
        )
    }) {
        return Err(());
    }
    let id = session["sessionId"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or(())?;
    send(
        json!({"id":3,"method":"session/prompt","params":{"sessionId":id,"prompt":[{"type":"text","text":prompt}]}}),
    )?;
    loop {
        let m = next(false)?;
        if m["id"] == 3 {
            return if response(m, 3)?["stopReason"] == "end_turn" {
                Ok(text)
            } else {
                Err(())
            };
        }
        let p = &m["params"];
        if m["method"] != "session/update" || p["sessionId"] != id {
            return Err(());
        }
        let u = &p["update"];
        progress.mark(if u["sessionUpdate"] == "agent_message_chunk" {
            "Receiving response"
        } else {
            "Agent working"
        });
        if u["sessionUpdate"] == "agent_message_chunk" && u["content"]["type"] == "text" {
            text.push_str(u["content"]["text"].as_str().ok_or(())?);
            if text.len() > crate::process::OUTPUT_LIMIT {
                return Err(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const INIT: &str =
        r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{}}}"#;
    const SESSION: &str = r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}"#;
    const AUTH: &str = r#"{"jsonrpc":"2.0","id":18,"method":"session/request_permission","params":{"title":"Trust folder?"}}"#;
    fn fake(lines: &[&str], codex: bool, capacity: usize) -> (Result<String, ()>, String) {
        let transcript = lines.join("\n") + "\n";
        let mut out = vec![];
        let result = exchange(
            BufReader::with_capacity(capacity, transcript.as_bytes()),
            &mut out,
            codex,
            "C:/demo",
            "PRIVATE_TASK",
            &AtomicBool::new(false),
            &Progress::default(),
        );
        (result, String::from_utf8(out).unwrap())
    }
    #[test]
    fn acp_only_sends_once_to_ready_session() {
        let (result, out) = fake(
            &[
                INIT,
                SESSION,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"report"}}}}"#,
                r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}"#,
            ],
            false,
            1,
        );
        assert_eq!(result.unwrap(), "report");
        assert_eq!(out.matches("PRIVATE_TASK").count(), 1);
        assert_eq!(out.lines().count(), 3);
    }
    #[test]
    fn uncertain_or_blocked_never_submits() {
        for bad in [
            AUTH,
            "Do you trust this folder?",
            "❯ 1. Trust folder (project)",
            "Sign in to continue",
            "Type your message or @path/to/file",
            r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32000}}"#,
            r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s","state":"unknown"}}"#,
            r#"{"jsonrpc":"2.0","id":7,"result":{"sessionId":"s"}}"#,
        ] {
            let (result, out) = fake(&[INIT, bad, SESSION], false, 1);
            assert!(result.is_err() && !out.contains("PRIVATE_TASK") && out.lines().count() == 2);
        }
    }
    #[test]
    fn dialog_races_never_receive_approval_or_retry() {
        let (result, out) = fake(&[INIT, SESSION, AUTH], false, INIT.len() + 1);
        assert!(result.is_err() && !out.contains("PRIVATE_TASK") && out.lines().count() == 2);
        let (result, out) = fake(&[INIT, SESSION, AUTH], false, 1);
        assert!(
            result.is_err()
                && out.lines().count() == 3
                && !out.contains("permission")
                && !out.contains("\"result\"")
        );
    }
    #[test]
    fn codex_requires_signed_in_idle_thread_in_selected_directory() {
        let init = r#"{"id":1,"result":{"userAgent":"test"}}"#;
        let account = r#"{"id":2,"result":{"account":{"type":"chatgpt"}}}"#;
        let idle = r#"{"id":3,"result":{"cwd":"C:/demo","sandbox":{"type":"readOnly"},"thread":{"id":"t","cwd":"C:/demo","status":{"type":"idle"}}}}"#;
        for bad in [
            idle.replace("idle", "unknown"),
            idle.replace("idle", "active"),
            idle.replace("demo", "other"),
            AUTH.to_owned(),
        ] {
            let (result, out) = fake(&[init, account, &bad], true, 1);
            assert!(result.is_err() && !out.contains("PRIVATE_TASK"));
        }
        // One read may return a response and the next notification together.
        let checked = idle.replace("\"id\":3", "\"id\":5");
        for event in [
            AUTH,
            r#"{"method":"account/updated","params":{"authMode":null}}"#,
        ] {
            let n = 512;
            let padded = |s: &str| format!("{s:width$}", width = n - 1);
            let (_, out) = fake(
                &[
                    &padded(init),
                    &padded(account),
                    &padded(idle),
                    &checked,
                    event,
                ],
                true,
                n,
            );
            assert!(out.contains("thread/read") && !out.contains("PRIVATE_TASK"));
        }
        for event in [
            AUTH,
            r#"{"method":"account/updated","params":{"authMode":null}}"#,
            r#"{"method":"unknown","params":{}}"#,
            &checked.replace("idle", "active"),
            &checked.replace("\"t\"", "\"different\""),
            &checked.replace("demo", "elsewhere"),
        ] {
            let (_, out) = fake(&[init, account, idle, event, &checked], true, 1);
            assert!(!out.contains("PRIVATE_TASK"));
        }
        let (_, out) = fake(
            &[init, r#"{"id":2,"result":{"account":null}}"#, idle],
            true,
            1,
        );
        assert!(!out.contains("thread/start"));
        let (result, out) = fake(
            &[
                init,
                r#"{"method":"remoteControl/status/changed","params":{}}"#,
                r#"{"method":"skills/changed","params":{}}"#,
                account,
                r#"{"method":"account/updated","params":{"authMode":"chatgpt"}}"#,
                idle,
                r#"{"method":"thread/started","params":{"thread":{"id":"t","cwd":"C:/demo","status":{"type":"idle"}}}}"#,
                r#"{"method":"mcpServer/startupStatus/updated","params":{"threadId":"t","status":"starting"}}"#,
                &idle.replace("\"id\":3", "\"id\":5"),
                r#"{"id":4,"result":{"turn":{"id":"x"}}}"#,
                r#"{"method":"item/completed","params":{"threadId":"t","turnId":"x","item":{"type":"agentMessage","text":"ok"}}}"#,
                r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"x","status":"completed"}}}"#,
            ],
            true,
            1,
        );
        assert_eq!(result.unwrap(), "ok");
        let (failed, _) = fake(
            &[
                init,
                account,
                idle,
                &idle.replace("\"id\":3", "\"id\":5"),
                r#"{"id":4,"result":{"turn":{"id":"x"}}}"#,
                r#"{"method":"error","params":{}}"#,
                r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"x","status":"completed"}}}"#,
            ],
            true,
            1,
        );
        assert!(failed.is_err());
        assert_eq!(out.matches("PRIVATE_TASK").count(), 1);
    }
    #[test]
    fn progress_reports_quiet_periods_and_resumes() {
        let progress = Progress::default();
        assert!(progress.label().starts_with("Checking CLI"));
        progress.mark("Task sent");
        progress.activity.lock().unwrap().1 -= Duration::from_secs(31);
        assert!(progress.label().contains("no updates"));
        progress.mark("Receiving response");
        assert!(!progress.label().contains("no updates"));
    }
    #[test]
    fn cancellation_before_ready_writes_nothing() {
        let mut out = vec![];
        assert!(
            exchange(
                BufReader::new(INIT.as_bytes()),
                &mut out,
                false,
                "",
                "PRIVATE_TASK",
                &AtomicBool::new(true),
                &Progress::default()
            )
            .is_err()
        );
        assert!(out.is_empty());
    }
}

#[test]
#[ignore = "Requires explicit approval for a synthetic read-only Codex turn"]
fn live_read_only_codex() {
    let cwd = std::env::var("KESTREL_APPROVED_SMOKE_WORKSPACE").unwrap();
    let path = crate::agents::locate("codex").unwrap();
    let result=run("codex",&path,&cwd,"Synthetic read-only test. Do not access files or tools or run commands. Reply with exactly BEGINtest ready ENDtest".into(),Arc::new(AtomicBool::new(false)), Arc::default()).unwrap();
    assert!(super::extract(&result, "test").is_ok_and(|s| s == "ready"));
}
