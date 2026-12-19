use super::*;
use std::fs;

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Saved {
    WithSharing(Option<PathBuf>, Vec<Turn>, String, bool, bool),
    Current(Option<PathBuf>, Vec<Turn>, String, bool),
    Legacy(Option<PathBuf>, Vec<Turn>),
}

impl Conversation {
    pub(super) fn new(workspace: Option<PathBuf>) -> Self {
        Self {
            workspace,
            key: uuid::Uuid::new_v4(),
            ..Self::default()
        }
    }
    pub(super) fn title(&self) -> String {
        if !self.name.is_empty() {
            return self.name.clone();
        }
        self.turns
            .first()
            .map(|t| t.prompt.clone())
            .unwrap_or_else(|| self.draft.text())
            .trim()
            .lines()
            .next()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| {
                self.turns
                    .first()
                    .and_then(|t| t.files.first())
                    .map_or("New chat", |f| f.name.as_str())
            })
            .to_string()
    }
    pub(super) fn save(&self, dir: &Path) -> Result<(), String> {
        if self.turns.is_empty() {
            return Ok(());
        }
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let mut turns = self.turns.clone();
        for t in &mut turns {
            for f in &t.files {
                t.prompt.push_str(&format!("\n[Attachment: {}]", f.name))
            }
        }
        let bytes = serde_json::to_vec(&(
            &self.workspace,
            turns,
            &self.name,
            self.pinned,
            self.exclude_code,
        ))
        .map_err(|e| e.to_string())?;
        runtime::replace_file(
            &dir.join(format!("{}.dat", self.key)),
            &auth::protect(&bytes, true)?,
        )
        .map_err(|e| e.to_string())
    }
    fn read(path: &Path) -> Option<Self> {
        let key = uuid::Uuid::parse_str(path.file_stem()?.to_str()?).ok()?;
        let data = auth::protect(&fs::read(path).ok()?, false).ok()?;
        let (workspace, turns, name, pinned, exclude_code) =
            match serde_json::from_slice(&data).ok()? {
                Saved::WithSharing(w, t, n, p, x) => (w, t, n, p, x),
                Saved::Current(w, t, n, p) => (w, t, n, p, false),
                Saved::Legacy(w, t) => (w, t, String::new(), false, false),
            };
        let rendered = turns
            .iter()
            .map(|t| markdown::parse(&t.reply).collect())
            .collect();
        Some(Self {
            key,
            name,
            pinned,
            exclude_code,
            workspace,
            turns,
            rendered,
            ..Self::default()
        })
    }
}
impl State {
    pub(super) fn persist(&mut self) {
        if let Some(dir) = &self.account.history
            && let Err(e) = self.thread().save(dir)
        {
            self.error = format!("Could not save chat. {e}")
        }
    }
    pub(super) fn restore(&mut self, project: Option<PathBuf>) {
        self.loaded = true;
        self.threads.clear();
        if let Some(dir) = &self.account.history {
            match fs::read_dir(dir) {
                Ok(files) => {
                    let mut files: Vec<_> = files
                        .flatten()
                        .filter(|e| e.path().extension().is_some_and(|x| x == "dat"))
                        .collect();
                    files.sort_by_key(|e| e.metadata().and_then(|m| m.modified()).ok());
                    for f in files {
                        if let Some(t) = Conversation::read(&f.path()) {
                            self.threads.push(t)
                        } else {
                            self.error = "Some saved chats could not be opened.".into()
                        }
                    }
                }
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => self.error = e.to_string(),
                _ => {}
            }
        }
        self.current = self.threads.len();
        self.threads.push(Conversation::new(project))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_roundtrip() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let mut c = Conversation::new(Some(dir.clone()));
        c.turns.push(Turn {
            prompt: "question".into(),
            reply: "answer".into(),
            files: vec![File {
                name: "a.txt".into(),
                bytes: vec![55; 80].into(),
            }],
        });
        c.save(&dir).unwrap();
        let path = dir.join(format!("{}.dat", c.key));
        assert!(!String::from_utf8_lossy(&fs::read(&path).unwrap()).contains("question"));
        let t = Conversation::read(&path).unwrap();
        assert_eq!(t.workspace, c.workspace);
        assert_eq!(t.turns[0].reply, "answer");
        assert!(t.turns[0].files.is_empty() && t.turns[0].prompt.contains("a.txt"));
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
