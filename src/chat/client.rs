use super::auth;
use base64::{Engine, engine::general_purpose::STANDARD};
use iced::futures::{SinkExt, channel::mpsc::Sender};
use serde_json::{Value, json};
use std::{io::Read, path::Path, sync::Arc};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    pub slug: String,
    pub name: String,
}
impl std::fmt::Display for Model {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name)
    }
}

async fn response(request: reqwest::RequestBuilder) -> Result<reqwest::Response, String> {
    let r = request
        .send()
        .await
        .map_err(|_| "Cannot reach the provider. Check your connection.")?;
    if r.status().is_success() {
        return Ok(r);
    }
    Err(match r.status().as_u16() {
        401 => "Session expired. Sign out and reconnect.".into(),
        403 => {
            "The provider did not authorize this request. Check plan and workspace access.".into()
        }
        429 => "Usage limit reached. Try again later.".into(),
        413 => "This conversation is too large. Try smaller attachments or a new chat.".into(),
        status => {
            let detail = r
                .json::<Value>()
                .await
                .ok()
                .and_then(|v| {
                    v["error"]["message"]
                        .as_str()
                        .map(|s| s.chars().take(300).collect::<String>())
                })
                .unwrap_or_default();
            format!("Provider request failed ({status}). {detail}")
        }
    })
}

pub async fn models(account: String) -> Result<Vec<Model>, String> {
    let token = auth::access(&account).await?;
    let router = account == auth::ROUTER;
    let data: Value = response(
        auth::http()?
            .get(if router {
                "https://openrouter.ai/api/v1/models"
            } else {
                "https://api.openai.com/v1/models"
            })
            .bearer_auth(token),
    )
    .await?
    .json()
    .await
    .map_err(|_| "Invalid model catalog.")?;
    catalog(&data, router)
}
fn catalog(data: &Value, router: bool) -> Result<Vec<Model>, String> {
    let list: Vec<_> = data[if router { "data" } else { "models" }]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| {
            if router {
                v["architecture"]["output_modalities"]
                    .as_array()
                    .is_none_or(|a| a.iter().any(|m| m == "text"))
            } else {
                v["visibility"] == "list"
            }
        })
        .filter_map(|v| {
            Some(Model {
                slug: v[if router { "id" } else { "slug" }].as_str()?.into(),
                name: v[if router { "name" } else { "display_name" }]
                    .as_str()?
                    .into(),
            })
        })
        .collect();
    if list.is_empty() {
        Err("No models available. Check your account.".into())
    } else {
        Ok(list)
    }
}

pub const LIMIT: usize = 20 * 1024 * 1024;
#[derive(Clone)]
pub struct File {
    pub name: String,
    pub bytes: Arc<[u8]>,
}
impl std::fmt::Debug for File {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Attachment ({} bytes)", self.bytes.len())
    }
}
impl File {
    fn part(&self) -> Value {
        let b = &self.bytes;
        let mime = if b.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some("image/png")
        } else if b.starts_with(&[255, 216, 255]) {
            Some("image/jpeg")
        } else if b.starts_with(b"GIF8") {
            Some("image/gif")
        } else if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") {
            Some("image/webp")
        } else {
            None
        };
        if let Some(kind) = mime {
            return json!({"type":"input_image","image_url":format!("data:{kind};base64,{}",STANDARD.encode(b))});
        }
        if !b.starts_with(b"%PDF-")
            && !b.contains(&0)
            && let Ok(s) = std::str::from_utf8(b)
        {
            return json!({"type":"input_text","text":format!("File: {}\n{}",self.name,s)});
        }
        let ext = Path::new(&self.name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let kind = match ext.as_str() {
            "pdf" => "application/pdf",
            "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
            "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            "doc" => "application/msword",
            "xls" => "application/vnd.ms-excel",
            "ppt" => "application/vnd.ms-powerpoint",
            _ => "application/octet-stream",
        };
        json!({"type":"input_file","filename":self.name,"file_data":format!("data:{kind};base64,{}",STANDARD.encode(b))})
    }
}

pub async fn browse(
    mut available: usize,
    workspace: Option<std::path::PathBuf>,
) -> (Vec<File>, Vec<String>) {
    let mut dialog = rfd::AsyncFileDialog::new();
    if let Some(dir) = workspace {
        dialog = dialog.set_directory(dir)
    }
    let paths = dialog
        .set_title("Attach files")
        .pick_files()
        .await
        .unwrap_or_default();
    tokio::task::spawn_blocking(move || {
        let mut files = vec![];
        let mut errors = vec![];
        for file in paths {
            let name = file.file_name();
            let mut data = vec![];
            if let Err(e) = std::fs::File::open(file.path())
                .and_then(|f| f.take(available as u64 + 1).read_to_end(&mut data))
            {
                errors.push(format!("{name}: {e}"));
                continue;
            }
            if data.len() > available || data.is_empty() {
                errors.push(format!("{name} is empty or exceeds the 20 MiB total."));
                continue;
            }
            available -= data.len();
            files.push(File {
                name,
                bytes: data.into(),
            });
        }
        (files, errors)
    })
    .await
    .unwrap_or_else(|_| (vec![], vec!["Cannot read attachments.".into()]))
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Turn {
    pub prompt: String,
    #[serde(skip)]
    pub files: Vec<File>,
    pub reply: String,
}
fn request(model: String, history: Vec<Turn>) -> Value {
    let mut input = vec![];
    for turn in history {
        let mut parts = vec![];
        if !turn.prompt.is_empty() {
            parts.push(json!({"type":"input_text","text":turn.prompt}));
        }
        parts.extend(turn.files.iter().map(File::part));
        if parts.is_empty() {
            parts.push(json!({"type":"input_text","text":"[Previous attachment unavailable]"}));
        }
        input.push(json!({"role":"user","content":parts}));
        if !turn.reply.is_empty() {
            input.push(json!({"role":"assistant","content":turn.reply}));
        }
    }
    json!({"model":model,"input":input,"stream":true,"store":false})
}

#[derive(Debug, Clone)]
pub enum Event {
    Delta(String),
    Done,
    Error(String),
}
fn event(data: &str) -> Result<Option<Event>, String> {
    if data.trim() == "[DONE]" {
        return Ok(None);
    }
    let v: Value = serde_json::from_str(data).map_err(|_| "Invalid streaming response.")?;
    Ok(match v["type"].as_str() {
        Some("response.output_text.delta" | "response.refusal.delta") => {
            v["delta"].as_str().map(|s| Event::Delta(s.into()))
        }
        Some("response.completed") => Some(Event::Done),
        Some("error" | "response.failed" | "response.incomplete") => {
            return Err(v["response"]["error"]["message"]
                .as_str()
                .or(v["message"].as_str())
                .unwrap_or("The response was interrupted.")
                .chars()
                .take(300)
                .collect());
        }
        _ => None,
    })
}

pub async fn stream(
    account: String,
    model: String,
    history: Vec<Turn>,
    tx: &mut Sender<Event>,
) -> Result<(), String> {
    let token = auth::access(&account).await?;
    let mut r = response(
        auth::http()?
            .post(if account == auth::ROUTER {
                "https://openrouter.ai/api/v1/responses"
            } else {
                "https://api.openai.com/v1/responses"
            })
            .bearer_auth(token)
            .json(&request(model, history)),
    )
    .await?;
    let mut line = Vec::new();
    let mut data = String::new();
    while let Some(chunk) = r.chunk().await.map_err(|_| "Stream disconnected.")? {
        for byte in chunk {
            if byte != b'\n' {
                if byte != b'\r' {
                    line.push(byte)
                }
                continue;
            }
            let s = std::str::from_utf8(&line).map_err(|_| "Invalid response encoding.")?;
            if let Some(value) = s.strip_prefix("data:") {
                data.push_str(value);
                data.push('\n');
            } else if s.is_empty() && !data.is_empty() {
                if let Some(e) = event(&data)? {
                    if matches!(e, Event::Done) {
                        return Ok(());
                    }
                    tx.send(e).await.map_err(|_| "Chat closed.")?;
                }
                data.clear();
            }
            line.clear();
        }
    }
    Err("Connection closed before the reply finished.".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn router_models_and_workspace_listing() {
        let data = json!({"data":[{"id":"vendor/text","name":"Text","architecture":{"output_modalities":["text"]}},{"id":"vendor/audio","name":"Audio","architecture":{"output_modalities":["audio"]}}]});
        let models = catalog(&data, true).unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].slug, "vendor/text");
        let temp = tempfile::tempdir().unwrap();
        for name in ["README.md", ".env", "password.key"] {
            std::fs::write(temp.path().join(name), "private content").unwrap()
        }
        let file = file_list(temp.path()).unwrap();
        let list = std::str::from_utf8(&file.bytes).unwrap();
        assert!(
            list.contains("README.md")
                && !list.contains(".env")
                && !list.contains("password.key")
                && !list.contains("private content")
        );
    }
    #[test]
    fn mixed_files_and_history() {
        let parts = [
            ("main.rs", b"fn main(){}".as_slice()),
            ("photo.png", b"\x89PNG\r\n\x1a\n"),
            ("sheet.pdf", b"%PDF-1.7"),
        ]
        .map(|(name, b)| File {
            name: name.into(),
            bytes: b.into(),
        });
        let body = request(
            "test".into(),
            vec![Turn {
                prompt: String::new(),
                files: parts.to_vec(),
                reply: "answer".into(),
            }],
        );
        let content = &body["input"][0]["content"];
        assert_eq!(content[0]["type"], "input_text");
        assert_eq!(content[1]["type"], "input_image");
        assert_eq!(content[2]["type"], "input_file");
        assert_eq!(body["input"][1]["content"], "answer");
        assert_eq!(body["store"], false);
        assert_eq!(body["stream"], true);
    }
    #[test]
    fn stream_events() {
        assert!(matches!(
            event(r#"{"type":"response.output_text.delta","delta":"hi"}"#),
            Ok(Some(Event::Delta(_)))
        ));
        assert!(matches!(
            event(r#"{"type":"response.completed"}"#),
            Ok(Some(Event::Done))
        ));
        assert!(event(r#"{"type":"response.failed"}"#).is_err());
    }
}

fn paths(root: &Path) -> std::io::Result<Vec<std::path::PathBuf>> {
    use std::os::windows::fs::MetadataExt;
    let root = root.canonicalize()?;
    let walker = ignore::WalkBuilder::new(&root)
        .require_git(false)
        .max_depth(Some(16))
        .filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            !n.starts_with('.')
                && !matches!(
                    n.as_str(),
                    "target"
                        | "node_modules"
                        | "dist"
                        | "build"
                        | "vendor"
                        | "venv"
                        | "coverage"
                        | "out"
                        | "__pycache__"
                )
                && ![
                    "secret",
                    "credential",
                    "password",
                    "private",
                    "token",
                    ".key",
                    ".pem",
                    ".min.",
                    "generated",
                ]
                .iter()
                .any(|v| n.contains(v))
                && e.path()
                    .symlink_metadata()
                    .is_ok_and(|m| m.file_attributes() & 0x400 == 0)
        })
        .build();
    let mut files: Vec<_> = walker
        .take(1800)
        .flatten()
        .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
        .map(|e| e.into_path())
        .collect();
    files.sort();
    Ok(files)
}

pub fn file_list(root: &Path) -> std::io::Result<File> {
    let dir = root.canonicalize()?;
    let names = paths(&dir)?
        .iter()
        .filter_map(|p| p.strip_prefix(&dir).ok())
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>();
    let label = root.file_name().unwrap_or_default().to_string_lossy();
    Ok(File {
        name: "workspace.txt".into(),
        bytes: format!(
            "Workspace {label} (partial file list, names only)\n{}",
            names.join("\n")
        )
        .into_bytes()
        .into(),
    })
}

// Only enrich the outgoing copy. Never retain automatic excerpts in history.
pub(super) fn add_context(
    root: &Path,
    editor: Option<(std::path::PathBuf, String)>,
    history: &mut [Turn],
) -> Result<(), ()> {
    let turn = history.last_mut().ok_or(())?;
    let root = root.canonicalize().map_err(|_| ())?;
    let editor = editor.and_then(|(p, s)| Some((p.canonicalize().ok()?, s)));
    let prompt = turn.prompt.to_lowercase();
    let mut files = paths(&root).map_err(|_| ())?;
    files.retain(|p| {
        matches!(
            p.extension()
                .and_then(|v| v.to_str())
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str(),
            "rs" | "go"
                | "js"
                | "jsx"
                | "ts"
                | "tsx"
                | "mjs"
                | "cjs"
                | "py"
                | "java"
                | "cs"
                | "c"
                | "cpp"
                | "h"
                | "hpp"
                | "swift"
                | "kt"
                | "rb"
                | "php"
                | "vue"
                | "svelte"
                | "dart"
                | "html"
                | "css"
                | "sql"
                | "lua"
                | "scala"
                | "zig"
                | "sh"
                | "ps1"
                | "md"
        )
    });
    files.sort_by_cached_key(|p| {
        let name = p.file_name().unwrap().to_string_lossy().to_lowercase();
        let stem = p
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        let rank = if editor.as_ref().is_some_and(|(file, _)| file == p) {
            0
        } else if prompt.contains(&name) {
            1
        } else if matches!(
            stem.as_str(),
            "main" | "app" | "index" | "lib" | "server" | "page"
        ) {
            2
        } else if name.ends_with(".md") {
            4
        } else {
            3
        };
        (rank, p.components().count())
    });
    let mut left = 32768;
    for p in files.into_iter().take(40) {
        let Ok(rel) = p.strip_prefix(&root) else {
            continue;
        };
        if !p.canonicalize().is_ok_and(|v| v == p) {
            continue;
        }
        let mut data = Vec::new();
        if let Some((_, text)) = editor.as_ref().filter(|(file, _)| file == &p) {
            data.extend(text.bytes().take(8192));
        } else if std::fs::File::open(&p)
            .and_then(|f| f.take(8192).read_to_end(&mut data))
            .is_err()
        {
            continue;
        }
        data.truncate(left);
        if let Err(error) = std::str::from_utf8(&data) {
            if error.error_len().is_some() {
                continue;
            }
            data.truncate(error.valid_up_to());
        }
        let text = String::from_utf8_lossy(&data);
        if text.trim().is_empty()
            || text.contains('\0')
            || ["PRIVATE KEY", "sk-", "AKIA", "ghp_", "github_pat_"]
                .iter()
                .any(|marker| text.contains(marker))
        {
            continue;
        }
        left -= data.len();
        turn.files.push(File {
            name: format!("Workspace excerpt: {}", rel.display()),
            bytes: data.into(),
        });
        if left == 0 || turn.files.len() >= 8 {
            break;
        }
    }
    if turn.files.is_empty() {
        Err(())
    } else {
        Ok(())
    }
}

#[test]
fn workspace_source_reaches_provider_without_leaking_ignored_files() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for (name, text) in [
        ("main.ts", "export const app = 1"),
        ("ignored.ts", "hidden"),
        (".gitignore", "ignored.ts\n"),
        ("secrets.ts", "hidden"),
        ("index.ts", "disk"),
    ] {
        std::fs::write(root.join(name), text).unwrap();
    }
    let mut history = vec![Turn {
        prompt: "explain the code".into(),
        reply: String::new(),
        files: vec![],
    }];
    add_context(
        root,
        Some((root.join("index.ts"), "selection".into())),
        &mut history,
    )
    .unwrap();
    assert_eq!(&*history[0].files[0].bytes, b"selection");
    let body = request("model".into(), history).to_string();
    assert!(
        body.contains("export const app") && !body.contains("hidden") && !body.contains("disk")
    );
}
