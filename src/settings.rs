use crate::{Element, Message, agents, color, quiet, runtime, surface};
use iced::widget::{
    button, column, container, row, scrollable, space, text, text_editor, text_input,
};
use iced::{Fill, Task};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
struct Launcher {
    id: String,
    name: String,
    executable: String,
    args: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Model {
    base_url: String,
    model_id: String,
    key_variable: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Server {
    Local { name: String, command: Vec<String> },
    Remote { name: String, url: String },
}

impl Server {
    fn name(&self) -> &str {
        match self {
            Self::Local { name, .. } | Self::Remote { name, .. } => name,
        }
    }
}

#[derive(Default, Clone, Deserialize, Serialize)]
#[serde(default)]
struct Preferences {
    agents: Vec<Launcher>,
    model: Option<Model>,
    servers: Vec<Server>,
}

const PRESETS: &[(&str, &str, &str)] = &[
    ("codex", "Codex", "codex"),
    ("opencode", "OpenCode", "opencode"),
    ("claude", "Claude", "claude"),
    ("gemini", "Gemini", "gemini"),
    ("antigravity-cli", "Antigravity", "antigravity-cli"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Launchers,
    Connections,
}

#[derive(Debug, Clone, Copy)]
pub enum Field {
    Name,
    Executable,
    ModelUrl,
    ModelId,
    KeyVariable,
    ServerName,
    ServerUrl,
}

#[derive(Debug, Clone)]
pub enum Action {
    Page(Page),
    Close,
    Edit(String),
    Browse,
    Picked(Option<PathBuf>),
    Field(Field, String),
    Args(text_editor::Action),
    Command(text_editor::Action),
    SaveLauncher,
    RemoveLauncher,
    SaveModel,
    ClearModel,
    Transport(bool),
    AddServer,
    RemoveServer(String),
}

pub struct Settings {
    preferences: Preferences,
    pub page: Option<Page>,
    launcher: Launcher,
    args: text_editor::Content,
    model: Model,
    server_name: String,
    server_url: String,
    server_command: text_editor::Content,
    local: bool,
    notice: String,
}

impl Default for Settings {
    fn default() -> Self {
        let loaded = preferences_path().and_then(|path| match fs::read(path) {
            Ok(data) => serde_json::from_slice(&data).map_err(|e| e.to_string()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Ok(Preferences::default())
            }
            Err(error) => Err(error.to_string()),
        });
        let (preferences, notice) = match loaded {
            Ok(prefs) => (prefs, String::new()),
            Err(error) => (
                Preferences::default(),
                format!("Could not load agent settings. {error}"),
            ),
        };
        let model = preferences.model.clone().unwrap_or_default();
        Self {
            preferences,
            notice,
            model,
            page: None,
            launcher: Launcher::default(),
            args: text_editor::Content::new(),
            server_name: String::new(),
            server_url: String::new(),
            server_command: text_editor::Content::new(),
            local: false,
        }
    }
}

fn preferences_path() -> Result<PathBuf, String> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|base| {
            base.join("Kestrel")
                .join("Native Preview")
                .join("agent-settings.json")
        })
        .ok_or_else(|| "Windows application data directory is unavailable.".into())
}

fn preset(id: &str) -> Option<Launcher> {
    PRESETS
        .iter()
        .find(|entry| entry.0 == id)
        .map(|(id, name, executable)| Launcher {
            id: id.to_string(),
            name: name.to_string(),
            executable: executable.to_string(),
            args: Vec::new(),
        })
}

impl Settings {
    pub(crate) fn discovery(&self) -> Vec<(String, String, String)> {
        self.launchers()
            .into_iter()
            .filter_map(|(id, name)| Some((id.clone(), name, self.launcher(&id)?.executable)))
            .collect()
    }

    pub(crate) fn can_install(&self, id: &str) -> bool {
        self.launcher(id).is_some_and(|l| {
            l.executable.eq_ignore_ascii_case(id)
                || l.executable.eq_ignore_ascii_case(&format!("{id}.exe"))
        }) && matches!(id, "claude" | "codex" | "opencode" | "gemini")
    }

    pub fn launchers(&self) -> Vec<(String, String)> {
        PRESETS
            .iter()
            .map(|(id, name, _)| {
                let label = self
                    .preferences
                    .agents
                    .iter()
                    .find(|item| &item.id == id)
                    .map_or(*name, |item| item.name.as_str());
                (id.to_string(), label.to_owned())
            })
            .chain(
                self.preferences
                    .agents
                    .iter()
                    .filter(|item| preset(&item.id).is_none())
                    .map(|item| (item.id.clone(), item.name.clone())),
            )
            .collect()
    }

    fn launcher(&self, id: &str) -> Option<Launcher> {
        self.preferences
            .agents
            .iter()
            .find(|item| item.id == id)
            .cloned()
            .or_else(|| preset(id))
    }

    pub fn launch(&self, id: &str) -> Result<agents::Launch, String> {
        let item = self.launcher(id).ok_or("That launcher no longer exists.")?;
        let mut request = serde_json::to_value(item).map_err(|error| error.to_string())?;
        if id == "opencode" {
            request["openCode"] = serde_json::json!({
                "model": self.preferences.model,
                "servers": self.preferences.servers,
            });
        }
        serde_json::from_value(request).map_err(|error| error.to_string())
    }

    fn save(&mut self, next: Preferences) -> Result<(), String> {
        let path = preferences_path()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let data = serde_json::to_vec_pretty(&next).map_err(|e| e.to_string())?;
        runtime::replace_file(&path, &data).map_err(|e| e.to_string())?;
        self.preferences = next;
        Ok(())
    }

    pub fn update(&mut self, action: Action) -> Task<Message> {
        if matches!(action, Action::Browse) {
            return Task::perform(
                async {
                    rfd::AsyncFileDialog::new()
                        .set_title("Choose agent executable")
                        .add_filter("Programs and scripts", &["exe", "com", "cmd", "bat", "ps1"])
                        .pick_file()
                        .await
                        .map(|file| file.path().to_owned())
                },
                |path| Message::Settings(Action::Picked(path)),
            );
        }
        if let Err(error) = self.apply(action) {
            self.notice = error;
        }
        Task::none()
    }

    fn apply(&mut self, action: Action) -> Result<(), String> {
        let mut next = self.preferences.clone();
        match action {
            Action::Page(page) => {
                self.page = Some(page);
            }
            Action::Close => {
                self.page = None;
            }
            Action::Edit(id) => {
                self.launcher = self.launcher(&id).unwrap_or_default();
                self.args = text_editor::Content::with_text(&self.launcher.args.join("\n"));
            }
            Action::Picked(Some(path)) => self.launcher.executable = runtime::display_path(&path),
            Action::Picked(None) | Action::Browse => return Ok(()),
            Action::Field(field, value) => {
                *match field {
                    Field::Name => &mut self.launcher.name,
                    Field::Executable => &mut self.launcher.executable,
                    Field::ModelUrl => &mut self.model.base_url,
                    Field::ModelId => &mut self.model.model_id,
                    Field::KeyVariable => &mut self.model.key_variable,
                    Field::ServerName => &mut self.server_name,
                    Field::ServerUrl => &mut self.server_url,
                } = value;
                return Ok(());
            }
            Action::Args(action) => {
                self.args.perform(action);
                return Ok(());
            }
            Action::Command(action) => {
                self.server_command.perform(action);
                return Ok(());
            }
            Action::SaveLauncher => {
                let mut launcher = self.launcher.clone();
                launcher.name = launcher.name.trim().to_owned();
                launcher.executable = launcher.executable.trim().to_owned();
                launcher.args = arguments(&self.args.text());
                if launcher.name.is_empty() || launcher.executable.is_empty() {
                    return Err("Enter a name and executable.".into());
                }
                if launcher.id.is_empty() {
                    let stamp = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map_err(|e| e.to_string())?;
                    launcher.id = format!("custom-{:x}", stamp.as_nanos());
                }
                next.agents.retain(|item| item.id != launcher.id);
                next.agents.push(launcher.clone());
                self.save(next)?;
                self.launcher = launcher;
            }
            Action::RemoveLauncher => {
                next.agents.retain(|item| item.id != self.launcher.id);
                self.save(next)?;
                self.launcher = preset(&self.launcher.id).unwrap_or_default();
                self.args = text_editor::Content::with_text(&self.launcher.args.join("\n"));
            }
            Action::SaveModel => {
                let model = Model {
                    base_url: self.model.base_url.trim().into(),
                    model_id: self.model.model_id.trim().into(),
                    key_variable: self.model.key_variable.trim().into(),
                };
                if !valid_url(&model.base_url) || model.model_id.is_empty() {
                    return Err("Enter an HTTP or HTTPS base URL and a model ID.".into());
                }
                let mut chars = model.key_variable.bytes();
                if chars
                    .next()
                    .is_some_and(|c| !c.is_ascii_alphabetic() && c != b'_')
                    || chars.any(|c| !c.is_ascii_alphanumeric() && c != b'_')
                {
                    return Err("Enter an environment variable name for the API key.".into());
                }
                next.model = Some(model.clone());
                self.save(next)?;
                self.model = model;
            }
            Action::ClearModel => {
                next.model = None;
                self.save(next)?;
                self.model = Model::default();
            }
            Action::Transport(local) => {
                self.local = local;
            }
            Action::AddServer => {
                let name = self.server_name.trim().to_owned();
                if name.is_empty()
                    || !name
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
                {
                    return Err(
                        "Use letters, numbers, hyphens, or underscores for the server name.".into(),
                    );
                }
                if next
                    .servers
                    .iter()
                    .any(|server| server.name().eq_ignore_ascii_case(&name))
                {
                    return Err("That server name is already in use.".into());
                }
                let server = if self.local {
                    let command = arguments(&self.server_command.text());
                    if command.is_empty() {
                        return Err("Enter the local executable on the first line.".into());
                    }
                    Server::Local { name, command }
                } else {
                    let url = self.server_url.trim().to_owned();
                    if !valid_url(&url) {
                        return Err("Enter a valid HTTP or HTTPS server URL.".into());
                    }
                    Server::Remote { name, url }
                };
                next.servers.push(server);
                self.save(next)?;
                self.server_name.clear();
                self.server_url.clear();
                self.server_command = text_editor::Content::new();
            }
            Action::RemoveServer(name) => {
                next.servers.retain(|item| item.name() != name);
                self.save(next)?;
            }
        }
        self.notice.clear();
        Ok(())
    }

    pub fn view(&self, size: iced::Size) -> Element<'_, Message> {
        let page = self.page.unwrap_or(Page::Launchers);
        let title = row![
            crate::icons::toolbar("settings", 19),
            text("Agent settings").size(20),
            space::horizontal(),
            cmd("Close", Action::Close).style(|_, status| crate::control_style(status, false))
        ]
        .spacing(9)
        .align_y(iced::Center);
        let tabs = row![
            tab(
                "Launchers",
                page == Page::Launchers,
                Action::Page(Page::Launchers)
            ),
            tab(
                "OpenCode connections",
                page == Page::Connections,
                Action::Page(Page::Connections)
            )
        ]
        .spacing(6);
        let content = match page {
            Page::Launchers => self.launcher_view(size.width >= 560.0),
            Page::Connections => self.connection_view(),
        };
        let mut body = column![
            title,
            tabs,
            scrollable(content)
                .direction(scrollable::Direction::Vertical(
                    scrollable::Scrollbar::new().width(8).scroller_width(6),
                ))
                .style(crate::scrollbar_style)
                .width(Fill)
                .height(Fill)
        ]
        .spacing(14);
        if !self.notice.is_empty() {
            body = body.push(text(&self.notice).size(13).color(color(0xf19b9b)));
        }
        container(body)
            .width(size.width)
            .height(size.height)
            .clip(true)
            .padding(22)
            .style(|_| panel_style(0x1c1d21))
            .into()
    }

    fn launcher_view(&self, wide: bool) -> Element<'_, Message> {
        let sidebar = self
            .launchers()
            .into_iter()
            .fold(
                column![
                    tab(
                        "+ Add custom agent",
                        self.launcher.id.is_empty(),
                        Action::Edit(String::new())
                    )
                    .width(Fill)
                ]
                .spacing(5),
                |list, (id, name)| {
                    list.push(tab(name, id == self.launcher.id, Action::Edit(id)).width(Fill))
                },
            )
            .width(Fill);
        let mut actions = row![space::horizontal()].spacing(8).width(Fill);
        if self
            .preferences
            .agents
            .iter()
            .any(|item| item.id == self.launcher.id)
        {
            let label = if preset(&self.launcher.id).is_some() {
                "Reset to default"
            } else {
                "Remove launcher"
            };
            actions = actions.push(cmd(label, Action::RemoveLauncher));
        }
        actions = actions.push(primary("Save launcher", Action::SaveLauncher));
        let form = container(
            column![
                text(if self.launcher.id.is_empty() {
                    "Custom launcher"
                } else {
                    "Launcher details"
                })
                .size(16),
                field("Name", &self.launcher.name, Field::Name),
                row![
                    field("Executable", &self.launcher.executable, Field::Executable),
                    cmd("Browse…", Action::Browse)
                        .padding([8, 10])
                        .style(|_, status| crate::control_style(status, false))
                ]
                .width(Fill)
                .align_y(iced::Bottom)
                .spacing(8),
                text("Arguments").size(13),
                text_editor(&self.args)
                    .placeholder("One argument per line")
                    .size(13)
                    .padding(8)
                    .height(92)
                    .on_action(|action| Message::Settings(Action::Args(action))),
                actions,
            ]
            .spacing(11)
            .width(Fill),
        )
        .width(Fill)
        .padding(14)
        .style(|_| panel_style(0x181a20));

        if wide {
            row![container(sidebar).width(175), form]
                .spacing(12)
                .width(Fill)
                .into()
        } else {
            column![sidebar, form].spacing(12).width(Fill).into()
        }
    }

    fn connection_view(&self) -> Element<'_, Message> {
        let mut servers = column![].spacing(5);
        for server in &self.preferences.servers {
            let name = server.name();
            servers = servers.push(
                row![
                    text(name).size(13),
                    space::horizontal(),
                    cmd("Remove", Action::RemoveServer(name.to_owned()))
                ]
                .align_y(iced::Center),
            );
        }
        let target: Element<'_, Message> = if self.local {
            text_editor(&self.server_command)
                .height(75)
                .placeholder("Executable followed by one argument per line")
                .on_action(|action| Message::Settings(Action::Command(action)))
                .into()
        } else {
            field("Server URL", &self.server_url, Field::ServerUrl).into()
        };
        let model = column![
            text("Custom model").size(16),
            field("Base URL", &self.model.base_url, Field::ModelUrl),
            row![
                field("Model ID", &self.model.model_id, Field::ModelId),
                field(
                    "API key environment variable",
                    &self.model.key_variable,
                    Field::KeyVariable
                )
            ]
            .spacing(8),
            row![
                space::horizontal(),
                cmd("Clear model", Action::ClearModel),
                primary("Save model", Action::SaveModel)
            ]
            .spacing(8)
            .width(Fill),
        ]
        .width(Fill)
        .spacing(9);
        let mcp = column![
            text("MCP servers").size(16),
            servers,
            field("Server name", &self.server_name, Field::ServerName),
            row![
                tab("Remote HTTP", !self.local, Action::Transport(false)),
                tab("Local stdio", self.local, Action::Transport(true))
            ]
            .spacing(5),
            target,
            row![
                space::horizontal(),
                primary("Add server", Action::AddServer)
            ],
        ]
        .width(Fill)
        .spacing(9);
        column![
            container(model)
                .width(Fill)
                .padding(14)
                .style(|_| panel_style(0x181a20)),
            container(mcp)
                .width(Fill)
                .padding(14)
                .style(|_| panel_style(0x181a20)),
        ]
        .spacing(12)
        .width(Fill)
        .into()
    }
}

fn arguments(value: &str) -> Vec<String> {
    value
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_owned)
        .collect()
}

fn valid_url(value: &str) -> bool {
    url::Url::parse(value).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none()
    })
}

fn field<'a>(name: &'static str, value: &str, id: Field) -> iced::widget::Column<'a, Message> {
    column![
        text(name).size(13),
        text_input(name, value)
            .size(13)
            .padding([8, 9])
            .width(Fill)
            .on_input(move |value| Message::Settings(Action::Field(id, value)))
    ]
    .spacing(4)
    .width(Fill)
}

fn cmd<'a>(name: impl Into<String>, action: Action) -> button::Button<'a, Message> {
    quiet(name, Message::Settings(action))
}

fn tab<'a>(name: impl Into<String>, selected: bool, action: Action) -> button::Button<'a, Message> {
    cmd(name, action)
        .padding([7, 10])
        .style(move |_, status| crate::control_style(status, selected))
}

fn primary<'a>(name: &'static str, action: Action) -> button::Button<'a, Message> {
    cmd(name, action)
        .padding([8, 12])
        .style(|_, status| crate::control_style(status, true))
}

fn panel_style(background: u32) -> container::Style {
    container::Style {
        border: iced::border::rounded(8).width(1).color(color(0x343741)),
        ..surface(background)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_launcher_overrides_preserve_program_and_argument_boundaries() {
        let directory = tempfile::tempdir().unwrap();
        let executable = directory.path().join("test-agent.exe");
        fs::write(&executable, b"launcher fixture").unwrap();
        let mut settings = Settings::default();
        settings.preferences = serde_json::from_value(serde_json::json!({
            "agents": [{"id":"codex", "name":"Workspace agent", "executable":executable,
                "args":["--profile","a profile with spaces"]}],
            "model":{"baseUrl":"http://localhost:11434/v1", "modelId":"fixture", "keyVariable":""},
            "servers":[{"type":"remote","name":"fixture","url":"https://example.test/mcp"}]
        }))
        .unwrap();
        let data = serde_json::to_vec(&settings.preferences).unwrap();
        settings.preferences = serde_json::from_slice(&data).unwrap();
        assert_eq!(
            settings.launchers()[0],
            ("codex".into(), "Workspace agent".into())
        );
        let request = settings.launch("codex").unwrap();
        let command = request.command(directory.path(), directory.path()).unwrap();
        assert_eq!(command.get_argv()[1], "--profile");
        assert_eq!(command.get_argv()[2], "a profile with spaces");
        assert_eq!(
            settings.preferences.model.as_ref().unwrap().model_id,
            "fixture"
        );
        assert_eq!(settings.preferences.servers[0].name(), "fixture");
        assert!(settings.launch("opencode").is_ok());
    }
}
