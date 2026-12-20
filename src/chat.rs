mod auth;
mod client;
mod history;
mod team;
use super::*;
use Message::Chat;
use client::{Event, File, Model, Turn};
use iced::{
    futures::SinkExt,
    widget::{column, markdown, pick_list},
};

#[derive(Default)]
struct Conversation {
    name: String,
    pinned: bool,
    exclude_code: bool,
    key: uuid::Uuid,
    workspace: Option<PathBuf>,
    turns: Vec<Turn>,
    rendered: Vec<Vec<markdown::Item>>,
    draft: text_editor::Content,
    files: Vec<File>,
}
impl Conversation {
    fn used(&self) -> usize {
        self.files.iter().map(|f| f.bytes.len()).sum()
    }
    fn attach(&mut self, f: File) -> Result<(), String> {
        if f.bytes.is_empty() || self.used() + f.bytes.len() > client::LIMIT {
            return Err(format!("{} is empty or exceeds the 20 MiB total.", f.name));
        }
        self.files.push(f);
        Ok(())
    }
    fn can_send(&self) -> bool {
        !self.files.is_empty() || !self.draft.text().trim().is_empty()
    }
}

#[derive(Debug, Clone)]
pub(super) enum Manage {
    Menu,
    Rename(String),
    Delete,
}
pub(super) struct State {
    team: team::Team,
    manage: Option<(usize, Manage)>,
    search: String,
    pub width: f32,
    expanded: bool,
    router: bool,
    loaded: bool,
    pub files_width: Option<f32>,
    account: auth::Status,
    models: Vec<Model>,
    model: Option<Model>,
    threads: Vec<Conversation>,
    current: usize,
    history: bool,
    busy: Option<&'static str>,
    job: Option<iced::task::Handle>,
    generation: u64,
    error: String,
    follow: bool,
}
impl Default for State {
    fn default() -> Self {
        Self {
            team: Default::default(),
            width: 422.,
            manage: None,
            search: String::new(),
            expanded: false,
            router: false,
            loaded: false,
            files_width: None,
            account: Default::default(),
            models: vec![],
            model: None,
            threads: vec![Conversation::new(None)],
            current: 0,
            history: false,
            busy: None,
            job: None,
            generation: 0,
            error: String::new(),
            follow: true,
        }
    }
}
impl State {
    fn thread(&self) -> &Conversation {
        &self.threads[self.current]
    }
    fn thread_mut(&mut self) -> &mut Conversation {
        &mut self.threads[self.current]
    }
    pub fn has_drafts(&self) -> bool {
        self.team.has_draft() || self.threads.iter().any(Conversation::can_send)
    }
    pub fn reset_sessions(&mut self) {
        self.team = Default::default();
        self.reset_account();
    }
    fn reset_account(&mut self) {
        self.stop();
        self.manage = None;
        self.search.clear();
        self.loaded = false;
        self.expanded = false;
        self.threads = vec![Conversation::new(None)];
        self.current = 0;
        self.history = false;
        self.error.clear();
    }
    fn stop(&mut self) {
        if self.busy == Some("Responding…") {
            let t = self.thread_mut();
            if let (Some(last), Some(render)) = (t.turns.last(), t.rendered.last_mut()) {
                *render = markdown::parse(&last.reply).collect()
            }
            self.persist();
        }
        if let Some(handle) = self.job.take() {
            handle.abort()
        }
        self.generation += 1;
        self.busy = None;
    }
    fn run(&mut self, label: &'static str, task: Task<Message>) -> Task<Message> {
        self.busy = Some(label);
        if label != "Responding…" && label != "Loading models…" {
            self.error.clear();
        }
        let (task, handle) = task.abortable();
        self.job = Some(handle);
        task
    }
    fn bottom(&self) -> Task<Message> {
        if self.follow {
            iced::widget::operation::snap_to_end("chat-messages")
        } else {
            Task::none()
        }
    }
}
#[derive(Debug, Clone)]
pub(super) enum Action {
    Team(team::Event),
    Open,
    Close,
    New,
    History,
    Search(String),
    Options(usize, Manage),
    CancelOptions,
    Pin,
    SaveTitle,
    ConfirmDelete,
    Suggest(&'static str),
    Expand,
    Provider(bool),
    PickFolder,
    Workspace(Option<PathBuf>),
    ShareList,
    ShareCode(bool),
    Select(usize),
    Login(Option<usize>),
    Logout,
    Stop,
    Refresh,
    Account(u64, Result<(auth::Status, bool), String>),
    Catalog(u64, Result<Vec<Model>, String>),
    Choose(Model),
    Edit(text_editor::Action),
    Browse,
    Files(u64, Vec<File>, Vec<String>),
    Editor,
    Remove(usize),
    Send,
    Stream(u64, Event),
    Copy(usize),
    Link(String),
    Follow(bool),
    Dismiss,
    Retry,
}
fn binding(k: text_editor::KeyPress) -> Option<text_editor::Binding<Message>> {
    if matches!(k.status, text_editor::Status::Focused { .. })
        && k.key == keyboard::Key::Named(keyboard::key::Named::Enter)
        && k.modifiers.is_empty()
    {
        Some(text_editor::Binding::Custom(Chat(Action::Send)))
    } else {
        text_editor::Binding::from_key_press(k)
    }
}
impl App {
    pub(super) fn full_chat(&self) -> bool {
        !self.home
            && self.sidebar_page == SidebarPage::Chat
            && (self.project.is_none() || (self.sidebar && self.chat.expanded))
    }
    pub(super) fn leave_chat(&mut self) {
        self.chat.expanded = false;
        if let Some(previous) = self.chat.files_width.take() {
            self.chat.width = self.sidebar_width;
            self.sidebar_width = previous.min((self.window_size.width - 348.).max(180.));
        }
    }
    pub(super) fn update_chat(&mut self, action: Action) -> Task<Message> {
        use Action::*;
        if matches!(action, Close) {
            return self.update(if self.project.is_some() {
                Message::SidebarPage(SidebarPage::Files)
            } else {
                Message::Home
            });
        }
        if let Link(url) = action {
            if url.starts_with("https://") {
                return self.open_terminal_link(&url);
            }
            return Task::none();
        }
        if let Team(event) = action {
            return self.update_team(event);
        }
        let s = &mut self.chat;
        if matches!(action, New | Select(_)) && s.busy == Some("Responding…") {
            s.stop()
        }
        if matches!(action, New | Select(_) | Workspace(_) | History | Expand) {
            s.manage = None;
            s.search.clear()
        }
        let id = s.generation;
        let router = s.router;
        if s.busy.is_some()
            && !matches!(
                action,
                Account(..)
                    | Catalog(..)
                    | Files(..)
                    | Stream(..)
                    | Stop
                    | Search(_)
                    | CancelOptions
                    | History
                    | Expand
                    | Follow(_)
                    | Copy(_)
                    | Dismiss
                    | Edit(_)
            )
        {
            return Task::none();
        }
        match action {
            Suggest(prompt) if !s.thread().can_send() => {
                s.thread_mut().draft = text_editor::Content::with_text(prompt);
                return iced::widget::operation::focus("chat-input");
            }
            Search(query) => {
                s.search = query;
                s.manage = None
            }
            CancelOptions => s.manage = None,
            Options(i, mode) if i < s.threads.len() => {
                let focus = matches!(mode, Manage::Rename(_))
                    && !matches!(s.manage, Some((_, Manage::Rename(_))));
                s.manage = Some((i, mode));
                if focus {
                    return iced::widget::operation::focus("chat-title");
                }
            }
            Pin | SaveTitle | ConfirmDelete => {
                let Some((i, mode)) = s.manage.as_ref() else {
                    return Task::none();
                };
                let i = *i;
                let t = &mut s.threads[i];
                let old = (t.name.clone(), t.pinned);
                match (action, mode) {
                    (Pin, Manage::Menu) => t.pinned = !t.pinned,
                    (SaveTitle, Manage::Rename(name)) if !name.trim().is_empty() => {
                        t.name = name.trim().to_owned()
                    }
                    (ConfirmDelete, Manage::Delete) => {
                        if let Some(dir) = &s.account.history
                            && let Err(e) = std::fs::remove_file(dir.join(format!("{}.dat", t.key)))
                            && e.kind() != std::io::ErrorKind::NotFound
                        {
                            s.error = format!("Cannot delete chat. {e}");
                            return Task::none();
                        }
                        let removed = s.threads.remove(i);
                        if s.current == i {
                            s.current = s.threads.len();
                            s.threads.push(Conversation::new(removed.workspace));
                            s.follow = true
                        } else if s.current > i {
                            s.current -= 1
                        }
                        s.manage = None;
                        s.error.clear();
                        return Task::none();
                    }
                    _ => return Task::none(),
                }
                if let Some(dir) = &s.account.history
                    && let Err(e) = t.save(dir)
                {
                    (t.name, t.pinned) = old;
                    s.error = format!("Cannot update chat. {e}")
                } else {
                    s.manage = None;
                    s.error.clear()
                }
            }
            Expand => {
                s.history = false;
                s.expanded = !s.expanded
            }
            Provider(value) if value != router => {
                if s.threads.iter().any(Conversation::can_send) {
                    s.error = "Send or clear pending drafts before switching providers.".into();
                    return Task::none();
                }
                let expanded = s.expanded;
                s.reset_account();
                s.expanded = expanded;
                s.router = value;
                s.account = auth::Status::default();
                s.models.clear();
                s.model = None;
                return self.update_chat(Open);
            }
            PickFolder => {
                return Task::perform(
                    async { rfd::AsyncFileDialog::new().pick_folder().await },
                    |folder| Chat(folder.map_or(Dismiss, |f| Workspace(Some(f.path().to_owned())))),
                );
            }
            Workspace(dir) => {
                if s.thread().workspace != dir {
                    if s.thread().turns.is_empty() && !s.thread().can_send() {
                        s.thread_mut().workspace = dir
                    } else {
                        s.current = s.threads.len();
                        s.threads.push(Conversation::new(dir))
                    }
                }
                s.history = false;
                s.follow = true;
                s.error.clear();
            }
            ShareCode(on) => {
                s.thread_mut().exclude_code = !on;
                s.persist()
            }
            ShareList => {
                if let Some(dir) = s.thread().workspace.clone() {
                    return s.run(
                        "Listing files…",
                        Task::perform(
                            tokio::task::spawn_blocking(move || client::file_list(&dir)),
                            move |r| match r {
                                Ok(Ok(file)) => Chat(Files(id, vec![file], vec![])),
                                _ => Chat(Files(
                                    id,
                                    vec![],
                                    vec!["Cannot list this workspace.".into()],
                                )),
                            },
                        ),
                    );
                }
            }
            Open if s.loaded && s.account.active.is_some() && s.model.is_some() => {
                return s.bottom();
            }
            Open | Login(_) | Logout => {
                let request = action.clone();
                let task = Task::perform(
                    async move {
                        match request {
                            Login(_) if router => auth::router_login().await.map(|a| (a, true)),
                            Logout if router => auth::router_logout(),
                            Open if router => auth::router_status().map(|a| (a, true)),
                            Login(index) => auth::login(index).await.map(|a| (a, true)),
                            Logout => auth::logout().await,
                            _ => auth::status().map(|a| (a, true)),
                        }
                    },
                    move |r| Chat(Account(id, r)),
                );
                return s.run(
                    match action {
                        Login(_) => "Finish signing in in your browser",
                        Logout => "Signing out…",
                        _ => "Checking account…",
                    },
                    task,
                );
            }
            Account(key, result) if key == id => {
                s.stop();
                match result {
                    Ok((status, revoked)) => {
                        if s.account.history != status.history || s.account.active != status.active
                        {
                            let expanded = s.expanded;
                            s.reset_account();
                            s.expanded = expanded;
                            s.models.clear();
                            s.model = None;
                        }
                        s.account = status;
                        if !s.loaded && s.account.active.is_some() {
                            s.restore(self.project.clone())
                        }
                        if !revoked && router {
                            s.error =
                                "Disconnected. Revoke the key in OpenRouter settings to disable it."
                                    .into()
                        } else if !revoked {
                            s.error="Signed out locally. Disconnect Kestrel in ChatGPT settings to confirm revocation.".into()
                        }
                        if s.account.active.is_some() {
                            return self.update_chat(Refresh);
                        }
                    }
                    Err(error) => s.error = error,
                }
            }
            Refresh => {
                if let Some(account) = s.account.active.clone() {
                    return s.run(
                        "Loading models…",
                        Task::perform(client::models(account), move |r| Chat(Catalog(id, r))),
                    );
                }
            }
            Catalog(key, result) if key == id => {
                s.stop();
                match result {
                    Ok(models) => {
                        s.model = models.first().cloned();
                        s.models = models
                    }
                    Err(e) => s.error = e,
                }
            }
            Choose(model) => s.model = Some(model),
            Stop => {
                s.stop();
                s.error = "Stopped.".into()
            }
            New => {
                let workspace = s.thread().workspace.clone();
                let exclude_code = s.thread().exclude_code;
                if s.thread().can_send() || !s.thread().turns.is_empty() {
                    s.current = s.threads.len();
                    s.threads.push(Conversation::new(workspace));
                    s.thread_mut().exclude_code = exclude_code;
                }
                s.history = false;
                s.error.clear();
                s.follow = true;
                return iced::widget::operation::focus("chat-input");
            }
            History => s.history = !s.history,
            Select(i) if i < s.threads.len() => {
                s.current = i;
                s.history = false;
                s.error.clear();
                s.follow = true;
                return s.bottom();
            }
            Edit(edit) => {
                self.editor_focus = false;
                s.thread_mut().draft.perform(edit)
            }
            Browse => {
                let remaining = client::LIMIT - s.thread().used();
                return s.run(
                    "Reading files…",
                    Task::perform(
                        client::browse(remaining, s.thread().workspace.clone()),
                        move |(files, errors)| Chat(Files(id, files, errors)),
                    ),
                );
            }
            Files(key, files, mut errors) if key == id => {
                s.stop();
                for file in files {
                    if let Err(e) = s.thread_mut().attach(file) {
                        errors.push(e)
                    }
                }
                s.error = errors.join("\n");
            }
            Editor => {
                if let Some(d) = self
                    .documents
                    .iter()
                    .find(|d| Some(&d.path) == self.active_document.as_ref() && d.preview.is_none())
                {
                    let content = d.content.selection().unwrap_or_else(|| d.content.text());
                    let name = d
                        .path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    s.error = s
                        .thread_mut()
                        .attach(File {
                            name,
                            bytes: content.into_bytes().into(),
                        })
                        .err()
                        .unwrap_or_default();
                } else {
                    s.error =
                        "Select text in the editor or use File to attach an image or document."
                            .into()
                }
            }
            Remove(i) if i < s.thread().files.len() => {
                s.thread_mut().files.remove(i);
            }
            Retry
                if !s.thread().can_send()
                    && s.thread().turns.last().is_some_and(|t| t.reply.is_empty()) =>
            {
                let c = s.thread_mut();
                let t = c.turns.pop().unwrap();
                c.rendered.pop();
                c.draft = text_editor::Content::with_text(&t.prompt);
                c.files = t.files;
                s.error.clear();
            }
            Send if !self.home
                && self.sidebar_page == SidebarPage::Chat
                && self.sidebar
                && (!s.history
                    || (s.expanded || self.project.is_none())
                        && self.window_size.width >= 820.)
                && s.thread().can_send() =>
            {
                let (Some(account), Some(model)) = (s.account.active.clone(), s.model.clone())
                else {
                    return Task::none();
                };
                let t = s.thread_mut();
                let prompt = t.draft.text();
                t.draft = text_editor::Content::new();
                t.turns.push(Turn {
                    prompt,
                    reply: String::new(),
                    files: std::mem::take(&mut t.files),
                });
                t.rendered.push(vec![]);
                let mut history = t.turns.clone();
                let workspace = t.workspace.clone().filter(|_| {
                    !t.exclude_code && history.last().is_some_and(|turn| turn.files.is_empty())
                });
                let editor = workspace
                    .as_ref()
                    .and_then(|dir| {
                        self.documents.iter().find(|d| {
                            Some(&d.path) == self.active_document.as_ref()
                                && d.preview.is_none()
                                && d.path.starts_with(dir)
                        })
                    })
                    .map(|d| {
                        (
                            d.path.clone(),
                            d.content.selection().unwrap_or_else(|| d.content.text()),
                        )
                    });

                s.error.clear();
                s.persist();
                let stream = iced::stream::channel(32, async move |mut tx| {
                    if let Some(dir) = workspace {
                        let result = tokio::task::spawn_blocking(move || {
                            client::add_context(&dir, editor, &mut history).map(|_| history)
                        })
                        .await;
                        history = match result {
                            Ok(Ok(turns)) => turns,
                            _ => {
                                let _=tx.send(Event::Error("No readable source found. Attach a file or turn off Share code.".into())).await;
                                return;
                            }
                        };
                    }
                    let end = match client::stream(account, model.slug, history, &mut tx).await {
                        Ok(()) => Event::Done,
                        Err(e) => Event::Error(e),
                    };
                    let _ = tx.send(end).await;
                });
                s.follow = true;
                return Task::batch([
                    s.run(
                        "Responding…",
                        Task::run(stream, move |e| Chat(Stream(id, e))),
                    ),
                    s.bottom(),
                ]);
            }
            Stream(key, e) if key == id => {
                match e {
                    Event::Delta(chunk) => {
                        if let Some(t) = s.thread_mut().turns.last_mut() {
                            t.reply.push_str(&chunk)
                        }
                    }
                    end => {
                        s.stop();
                        if let Event::Error(e) = end {
                            s.error = e
                        }
                        if s.thread().turns.last().is_some_and(|t| t.reply.is_empty())
                            && s.error.is_empty()
                        {
                            s.error = "No text returned.".into()
                        }
                    }
                }
                return s.bottom();
            }
            Copy(i) => {
                if let Some(t) = s.thread().turns.get(i) {
                    return iced::clipboard::write(t.reply.clone());
                }
            }
            Follow(value) => s.follow = value,
            Dismiss => s.error.clear(),
            _ => {}
        }
        Task::none()
    }
}

const HEADING: Font = Font {
    weight: iced::font::Weight::Semibold,
    ..Font::with_name("Segoe UI")
};

fn chat_tab(label: &'static str, action: Action, active: bool) -> Element<'static, Message> {
    button(text(label).size(13).font(HEADING).center().width(Fill))
        .padding([7, 2])
        .width(iced::Length::FillPortion(match label {
            "OpenRouter" => 39,
            "Team" => 27,
            _ => 34,
        }))
        .style(move |_, st| button::Style {
            text_color: color(if active {
                palette::TEXT
            } else {
                palette::SECONDARY
            }),
            border: iced::border::rounded(8),
            ..control_style(st, active)
        })
        .on_press(Chat(action))
        .into()
}

fn attachment(file: &File, i: Option<usize>, width: f32) -> Element<'static, Message> {
    let art = entry_icon(&file.name, false);
    let name = editor::compact_label(&file.name, (width - 155.).max(72.), 13.);
    let mut row = row![
        icons::jetbrains(art, 19),
        text(name).size(13).width(Fill),
        text(format!("{} KB", file.bytes.len().div_ceil(1024)))
            .size(11)
            .color(color(palette::SECONDARY))
    ]
    .spacing(7)
    .align_y(iced::Center);
    if let Some(i) = i {
        row = row.push(quiet("×", Chat(Action::Remove(i))))
    }
    container(row)
        .padding([3, 8])
        .width(Fill)
        .style(|_| surface(palette::PANEL).border(iced::border::rounded(7)))
        .into()
}

impl App {
    fn composer(&self, width: f32) -> Element<'_, Message> {
        let s = &self.chat;
        let thread = s.thread();
        let mut body = column![].spacing(8);
        if !thread.files.is_empty() {
            let mut files = column![].spacing(4);
            for (i, f) in thread.files.iter().enumerate() {
                files = files.push(attachment(f, Some(i), width))
            }
            body = body.push(
                scrollable(files)
                    .height((thread.files.len() as f32 * 38.).min(114.))
                    .direction(scrollable::Direction::Vertical(
                        scrollable::Scrollbar::new()
                            .width(5)
                            .scroller_width(4)
                            .spacing(5),
                    ))
                    .style(scrollbar_style),
            );
        }
        let input = text_editor(&thread.draft)
            .id("chat-input")
            .height(if self.window_size.height < 620. {
                52
            } else if width > 450. {
                82
            } else {
                66
            })
            .padding([7, 6])
            .size(if width > 450. { 16 } else { 15 })
            .placeholder("Ask a question or describe a task…")
            .on_action(|e| Chat(Action::Edit(e)))
            .key_binding(binding)
            .style(|theme, status| text_editor::Style {
                background: iced::Background::Color(iced::Color::TRANSPARENT),
                border: iced::border::rounded(6),
                value: color(palette::TEXT),
                placeholder: color(0xabc6d9),
                ..text_editor::default(theme, status)
            });
        let label = thread
            .workspace
            .as_ref()
            .map(|p| {
                editor::compact_label(
                    &p.file_name().unwrap_or_default().to_string_lossy(),
                    (width - 164.).clamp(54., 180.),
                    13.,
                )
            })
            .unwrap_or_else(|| "Choose workspace".into());
        let mut context =
            row![icon_label("folder_open", &label, Chat(Action::PickFolder))].align_y(iced::Center);
        if thread.workspace.is_some() {
            context = context
                .push(icon_button(
                    "close",
                    "Clear workspace",
                    Chat(Action::Workspace(None)),
                ))
                .push(space::horizontal());
            if width < 320. {
                context = context.push(icon_button("list", "Attach list", Chat(Action::ShareList)));
            } else {
                context = context.push(icon_label("list", "Attach list", Chat(Action::ShareList)));
            }
        }
        let mut actions = row![icon_button(
            "attach_file",
            "Attach files",
            Chat(Action::Browse)
        )]
        .align_y(iced::Center)
        .spacing(4);
        if self.active_file().is_some() {
            actions = actions.push(icon_button(
                "code",
                "Attach selection or editor file",
                Chat(Action::Editor),
            ))
        }
        actions = actions.push(space::horizontal());
        if let Some(model) = &s.model {
            actions = actions.push(
                pick_list(s.models.as_slice(), Some(model), |m| {
                    Chat(Action::Choose(m))
                })
                .text_size(13)
                .style(|theme, status| pick_list::Style {
                    background: color(palette::FIELD).into(),
                    text_color: color(palette::TEXT),
                    handle_color: color(palette::ACCENT),
                    border: iced::border::rounded(9),
                    ..pick_list::default(theme, status)
                })
                .width(
                    (width
                        - if s.busy == Some("Responding…") {
                            174.
                        } else {
                            142.
                        })
                    .clamp(78., 220.),
                )
                .padding(7),
            )
        }
        if s.busy == Some("Responding…") {
            actions = actions.push(icon_label("stop", "Stop", Chat(Action::Stop)))
        } else {
            let ready = s.busy.is_none() && s.model.is_some() && thread.can_send();
            actions = actions.push(
                button(row![icon("arrow_upward", 18).color(color(if ready {
                    palette::FIELD
                } else {
                    palette::SECONDARY
                }))])
                .padding(8)
                .style(|_, st| button::Style {
                    border: iced::border::rounded(22),
                    background: Some(
                        color(match st {
                            button::Status::Disabled => 0x21465c,
                            button::Status::Hovered => 0xb6e7ff,
                            _ => 0x82d4ff,
                        })
                        .into(),
                    ),

                    ..control_style(st, true)
                })
                .on_press_maybe(ready.then_some(Chat(Action::Send))),
            )
        }
        if thread.workspace.is_some() && thread.files.is_empty() {
            let share = iced::widget::checkbox(!thread.exclude_code)
                .label("Share code from workspace")
                .size(14)
                .text_size(12)
                .spacing(6)
                .on_toggle(|on| Chat(Action::ShareCode(on)));
            if width >= 610. {
                context = context.push(share).spacing(5);
                body = body.push(context);
            } else {
                body = body.push(context).push(share);
            }
        } else {
            body = body.push(context);
        }
        body = body.push(
            container(space::horizontal())
                .height(1)
                .style(|_| surface(palette::BORDER)),
        );
        container(body.push(input).push(actions))
            .padding(if width > 420. { 14 } else { 10 })
            .style(move |_| {
                container::Style::default()
                    .background(color(0x0b3045).scale_alpha(0.96))
                    .border(
                        iced::border::rounded(if width > 420. { 20 } else { 15 })
                            .width(1)
                            .color(color(if thread.can_send() {
                                palette::ACCENT
                            } else {
                                0x49758e
                            })),
                    )
            })
            .width(Fill)
            .into()
    }

    fn chat_list(&self, width: f32) -> Element<'_, Message> {
        let s = &self.chat;
        let query = s.search.trim().to_lowercase();
        let mut list = column![].spacing(4).width(Fill);
        let mut count = 0;
        for pinned in [true, false] {
            let mut heading = false;
            for (i, t) in s.threads.iter().enumerate().rev() {
                if t.pinned != pinned || (t.turns.is_empty() && !t.can_send()) {
                    continue;
                }
                if !query.is_empty()
                    && !t.title().to_lowercase().contains(&query)
                    && !t.turns.iter().any(|v| {
                        v.prompt.to_lowercase().contains(&query)
                            || v.reply.to_lowercase().contains(&query)
                    })
                {
                    continue;
                }
                if !heading {
                    list = list.push(
                        text(if pinned { "Pinned" } else { "Recent chats" })
                            .font(HEADING)
                            .size(13)
                            .color(color(palette::SECONDARY)),
                    );
                    heading = true
                }
                count += 1;
                let mut label =
                    column![text(editor::compact_label(&t.title(), width - 75., 13.)).size(13)]
                        .spacing(2);
                if let Some(dir) = &t.workspace {
                    label = label.push(
                        text(editor::compact_label(
                            &dir.file_name().unwrap_or_default().to_string_lossy(),
                            width - 75.,
                            11.,
                        ))
                        .size(11)
                        .color(color(palette::SECONDARY)),
                    )
                }
                let open = s.manage.as_ref().is_some_and(|(j, _)| i == *j);
                list = list.push(
                    row![
                        button(
                            row![
                                icon(
                                    if pinned {
                                        "push_pin"
                                    } else {
                                        "chat_bubble_outline"
                                    },
                                    15
                                ),
                                label
                            ]
                            .spacing(7)
                            .align_y(iced::Center)
                        )
                        .padding([8, 5])
                        .width(Fill)
                        .style(move |_, st| control_style(st, i == s.current))
                        .on_press(Chat(Action::Select(i))),
                        icon_button(
                            if open { "close" } else { "more_horiz" },
                            "Manage chat",
                            Chat(if open {
                                Action::CancelOptions
                            } else {
                                Action::Options(i, Manage::Menu)
                            })
                        )
                    ]
                    .align_y(iced::Center),
                );
                if let Some((j, mode)) = &s.manage
                    && *j == i
                {
                    let controls: Element<'_, Message> = match mode {
                        Manage::Menu => column![
                            icon_label(
                                "edit",
                                "Rename",
                                Chat(Action::Options(i, Manage::Rename(t.title())))
                            )
                            .width(Fill),
                            icon_label(
                                "push_pin",
                                if pinned { "Unpin" } else { "Pin" },
                                Chat(Action::Pin)
                            )
                            .width(Fill),
                            icon_label(
                                "delete_outline",
                                "Delete",
                                Chat(Action::Options(i, Manage::Delete))
                            )
                            .width(Fill)
                        ]
                        .into(),
                        Manage::Rename(name) => column![
                            text_input("Chat title", name)
                                .id("chat-title")
                                .size(13)
                                .padding(6)
                                .on_input(move |v| Chat(Action::Options(
                                    i,
                                    Manage::Rename(v.chars().take(100).collect())
                                )))
                                .on_submit(Chat(Action::SaveTitle)),
                            row![
                                quiet("Cancel", Chat(Action::CancelOptions)),
                                quiet("Save", Chat(Action::SaveTitle))
                            ]
                        ]
                        .into(),
                        Manage::Delete => column![
                            text("Permanently delete this chat?").size(13),
                            row![
                                quiet("Cancel", Chat(Action::CancelOptions)),
                                quiet("Delete", Chat(Action::ConfirmDelete)).style(button::danger)
                            ]
                        ]
                        .spacing(6)
                        .into(),
                    };
                    list = list.push(
                        container(controls)
                            .padding(6)
                            .width(Fill)
                            .style(|_| surface(palette::FIELD).border(iced::border::rounded(9))),
                    )
                }
            }
        }
        if count == 0 {
            list = list.push(
                text(if query.is_empty() {
                    "No recent chats"
                } else {
                    "No matching chats"
                })
                .size(13)
                .color(color(palette::SECONDARY)),
            )
        }
        column![
            text_input("Search chats", &s.search)
                .size(13)
                .padding(9)
                .style(|theme, status| text_input::Style {
                    placeholder: color(palette::SECONDARY),
                    border: iced::border::rounded(9).width(1).color(color(
                        if matches!(status, text_input::Status::Focused { .. }) {
                            palette::ACCENT
                        } else {
                            palette::BORDER
                        }
                    )),
                    ..text_input::default(theme, status)
                })
                .on_input(|v| Chat(Action::Search(v))),
            scrollable(list)
                .height(Fill)
                .width(Fill)
                .style(scrollbar_style)
        ]
        .spacing(10)
        .height(Fill)
        .into()
    }

    pub(super) fn chat_view(&self, full: bool) -> Element<'_, Message> {
        let s = &self.chat;
        if s.team.open {
            return self.team_view(full);
        }
        let thread = s.thread();
        let connected = s.account.active.is_some();
        let wide = full && connected && self.window_size.width >= 900.;
        let width = if full {
            (self.window_size.width - if wide { 354. } else { 108. }).min(768.)
        } else {
            self.sidebar_width - 24.
        };
        let provider = if s.router { auth::ROUTER } else { "ChatGPT" };
        let mut providers = row![
            chat_tab("ChatGPT", Action::Provider(false), !s.router),
            chat_tab("OpenRouter", Action::Provider(true), s.router)
        ]
        .spacing(3);
        if self.project.is_some() {
            providers = providers.push(chat_tab("Team", Action::Team(team::Event::Toggle), false))
        }
        let providers = container(providers)
            .padding(3)
            .width(Fill)
            .max_width(324)
            .style(|_| surface(palette::FIELD).border(iced::border::rounded(10)));
        let mut rail = column![].spacing(10).width(246).height(Fill).padding(14);
        let mut header = row![].spacing(3).align_y(iced::Center);
        if wide && connected {
            rail = rail
                .push(
                    icon_label("add", "New chat", Chat(Action::New))
                        .width(Fill)
                        .padding(10)
                        .style(|_, st| control_style(st, true)),
                )
                .push(
                    row![
                        text("Workspaces")
                            .font(HEADING)
                            .size(13)
                            .color(color(palette::SECONDARY)),
                        space::horizontal(),
                        icon_button(
                            "create_new_folder",
                            "Choose workspace",
                            Chat(Action::PickFolder)
                        )
                    ]
                    .align_y(iced::Center),
                );
            for dir in self
                .recents
                .iter()
                .take(if self.window_size.height < 640. { 1 } else { 3 })
            {
                let label = editor::compact_label(
                    &dir.file_name().unwrap_or_default().to_string_lossy(),
                    160.,
                    13.,
                );
                rail = rail.push(
                    icon_label("folder", &label, Chat(Action::Workspace(Some(dir.clone()))))
                        .width(Fill),
                )
            }
            rail = rail
                .push(iced::widget::rule::horizontal(1))
                .push(self.chat_list(212.));
            header = header
                .push(
                    text(editor::compact_label(&thread.title(), width - 96., 17.))
                        .font(HEADING)
                        .size(17),
                )
                .push(space::horizontal());
        } else {
            header = header
                .push(text("Chat").font(HEADING).size(18))
                .push(space::horizontal());
            if connected && width < 360. {
                header = header
                    .push(icon_button("add", "New chat", Chat(Action::New)))
                    .push(icon_button(
                        if s.history { "arrow_back" } else { "history" },
                        if s.history { "Back" } else { "History" },
                        Chat(Action::History),
                    ));
            } else if connected {
                header = header
                    .push(icon_label("add", "New", Chat(Action::New)))
                    .push(icon_label(
                        "history",
                        if s.history { "Back" } else { "History" },
                        Chat(Action::History),
                    ));
            }
        }
        if self.project.is_some() {
            header = header.push(icon_button(
                if full {
                    "fullscreen_exit"
                } else {
                    "fullscreen"
                },
                if full {
                    "Return to sidebar"
                } else {
                    "Expand chat"
                },
                Chat(Action::Expand),
            ));
        }
        header = header.push(icon_button("close", "Close chat", Chat(Action::Close)));
        let mut pane = column![header]
            .padding(if full { 20 } else { 10 })
            .spacing(10)
            .width(Fill)
            .height(Fill);
        let mut account = column![container(providers).center_x(Fill)].spacing(8);
        if let Some(email) = &s.account.active {
            account = account.push(
                row![
                    container(
                        text(
                            email
                                .chars()
                                .next()
                                .unwrap_or('?')
                                .to_uppercase()
                                .to_string()
                        )
                        .size(13)
                    )
                    .center_x(26)
                    .center_y(26)
                    .style(|_| surface(palette::ACTIVE).border(iced::border::rounded(16))),
                    space::horizontal().width(6),
                    text(editor::compact_label(
                        email,
                        if wide { 143. } else { width - 85. },
                        12.
                    ))
                    .width(Fill)
                    .size(12)
                    .color(color(palette::SECONDARY)),
                    icon_button("logout", "Sign out", Chat(Action::Logout))
                ]
                .align_y(iced::Center),
            )
        }
        if wide && connected {
            rail = rail.push(iced::widget::rule::horizontal(1)).push(account)
        } else {
            pane = pane.push(account)
        }
        if !s.error.is_empty() {
            pane = pane.push(row![
                scrollable(text(&s.error).size(13).color(color(0xffbdab)))
                    .height(52)
                    .width(Fill),
                quiet("×", Chat(Action::Dismiss))
            ])
        }
        if let Some(label) = s.busy {
            let mut status = row![
                text(label)
                    .size(13)
                    .color(color(palette::ACCENT))
                    .width(Fill)
            ]
            .align_y(iced::Center);
            if label.starts_with("Finish") {
                status = status.push(quiet("Cancel", Chat(Action::Stop)))
            }
            pane = pane.push(status)
        }
        if connected {
            if s.history && !wide {
                pane = pane.push(self.chat_list(width))
            } else {
                if s.model.is_none() && s.busy.is_none() {
                    pane = pane.push(quiet("Reload models", Chat(Action::Refresh)))
                }
                if thread.turns.is_empty() {
                    if full && self.window_size.height > 560. && thread.files.is_empty() {
                        let mut welcome = column![
                            image(self.logo.clone()).width(46).height(46),
                            text("What are you working on?")
                                .font(HEADING)
                                .center()
                                .size(if width >= 525. { 32 } else { 20 }),
                            self.composer(width)
                        ]
                        .align_x(iced::Center)
                        .spacing(22);
                        if !thread.can_send() && width >= 480. {
                            let mut shortcuts = row![].spacing(12);
                            for (glyph, label, prompt) in [
                                (
                                    "code",
                                    "Explain code",
                                    "Explain the attached code and how its main parts work together.",
                                ),
                                (
                                    "difference",
                                    "Review changes",
                                    "Review the attached changes for bugs, regressions and missing tests.",
                                ),
                                (
                                    "bug_report",
                                    "Find a bug",
                                    "Find the cause of the bug in the attached code and suggest a fix.",
                                ),
                            ] {
                                shortcuts = shortcuts.push(
                                    icon_label(glyph, label, Chat(Action::Suggest(prompt)))
                                        .padding([8, 14])
                                        .style(|_, st| button::Style {
                                            border: iced::border::rounded(22)
                                                .color(color(palette::BORDER))
                                                .width(1),
                                            ..control_style(st, false)
                                        }),
                                )
                            }
                            welcome = welcome.push(shortcuts)
                        } else if width >= 480. {
                            welcome = welcome.push(space::vertical().height(34))
                        }
                        pane = pane.push(container(welcome).center_x(Fill).center_y(Fill))
                    } else {
                        pane = pane
                            .push(
                                container(
                                    text("What are you working on?")
                                        .font(HEADING)
                                        .center()
                                        .size(19),
                                )
                                .center_x(Fill)
                                .center_y(Fill),
                            )
                            .push(self.composer(width))
                    }
                } else {
                    let mut msgs = column![]
                        .spacing(if full { 22 } else { 14 })
                        .padding([6, 8])
                        .width(Fill);
                    for (i, turn) in thread.turns.iter().enumerate() {
                        let mut user = column![].spacing(5);
                        for f in &turn.files {
                            user = user.push(attachment(f, None, width * 0.82 - 28.));
                        }
                        if !turn.prompt.is_empty() {
                            user = user.push(
                                text(&turn.prompt)
                                    .size(15)
                                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
                            )
                        }
                        msgs = msgs.push(
                            container(container(user).padding(12).max_width(width * 0.82).style(
                                |_| {
                                    surface(0x10507b).border(iced::border::rounded(
                                        iced::border::radius(16).bottom_right(5),
                                    ))
                                },
                            ))
                            .align_right(Fill),
                        );
                        if !turn.reply.is_empty() {
                            let mut reply = column!(
                                row![
                                    text(provider)
                                        .font(HEADING)
                                        .size(14)
                                        .color(color(palette::ACCENT)),
                                    space::horizontal(),
                                    icon_label("content_copy", "Copy", Chat(Action::Copy(i)))
                                ]
                                .align_y(iced::Center),
                            )
                            .spacing(8);
                            if thread.rendered[i].is_empty() {
                                reply = reply.push(
                                    text(&turn.reply)
                                        .size(15)
                                        .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
                                )
                            } else {
                                reply = reply.push(
                                    markdown::view(&thread.rendered[i], theme(self))
                                        .map(|link| Chat(Action::Link(link))),
                                )
                            }
                            msgs = msgs.push(container(reply).padding([4, 4]).width(Fill));
                        } else if s.busy.is_none()
                            && i + 1 == thread.turns.len()
                            && !thread.can_send()
                        {
                            msgs = msgs.push(quiet("Restore draft", Chat(Action::Retry)))
                        }
                    }
                    pane = pane.push(
                        scrollable(msgs)
                            .id("chat-messages")
                            .on_scroll(|v| {
                                Chat(Action::Follow(v.absolute_offset_reversed().y < 30.))
                            })
                            .height(Fill)
                            .width(Fill)
                            .style(scrollbar_style),
                    );
                    pane = pane.push(self.composer(width))
                }
            }
        } else {
            let mut sign=column![image(self.logo.clone()).width(50).height(50),text(format!("Chat with {provider}")).font(HEADING).size(if full{30}else{21}),
 text(if s.router{"Approve a key in your browser. Model usage is billed to your OpenRouter account."}else{"Use your ChatGPT plan in Kestrel. Your web chats stay in ChatGPT."}).size(14).color(color(palette::SECONDARY)).center().width(Fill)].align_x(iced::Center).spacing(16);
            if s.busy.is_none() {
                for (i, label) in s.account.accounts.iter().enumerate() {
                    sign = sign.push(quiet(label, Chat(Action::Login(Some(i)))).width(Fill))
                }
                sign = sign.push(
                    button(
                        text(if s.router {
                            "Continue with OpenRouter"
                        } else if s.account.accounts.is_empty() {
                            "Continue with ChatGPT"
                        } else {
                            "Use another account"
                        })
                        .size(15)
                        .center()
                        .width(Fill),
                    )
                    .padding(12)
                    .width(Fill)
                    .on_press(Chat(Action::Login(None)))
                    .style(|_, st| control_style(st, true)),
                );
            }
            pane = pane.push(
                container(
                    container(
                        scrollable(container(sign).padding(12).width(Fill)).style(scrollbar_style),
                    )
                    .width(Fill)
                    .max_width(420),
                )
                .center_x(Fill)
                .center_y(Fill),
            )
        }
        let center = container(container(pane).max_width(808))
            .center_x(Fill)
            .height(Fill);
        if wide && connected {
            row![container(rail).style(|_| chrome(palette::SIDEBAR)), center]
                .height(Fill)
                .into()
        } else {
            center.into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_during_stream_preserves_history_and_workspace() {
        let mut app = App::default();
        let dir = tempfile::tempdir().unwrap();
        app.chat.account.history = Some(dir.path().to_owned());
        let root = PathBuf::from("workspace");
        drop(app.update_chat(Action::Workspace(Some(root.clone()))));
        app.chat.thread_mut().turns.push(Turn {
            prompt: "test".into(),
            reply: "partial".into(),
            files: vec![],
        });
        app.chat.thread_mut().rendered.push(vec![]);
        app.chat.busy = Some("Responding…");
        drop(app.update_chat(Action::New));
        assert!(app.chat.thread().turns.is_empty());
        assert_eq!(app.chat.thread().workspace, Some(root));
        app.chat.reset_sessions();
        app.chat.restore(None);
        drop(app.update_chat(Action::History));
        assert!(app.chat.history);
        drop(app.update_chat(Action::Select(0)));
        assert!(!app.chat.history);
        assert_eq!(app.chat.thread().turns[0].reply, "partial");
        assert!(!app.chat.thread().rendered[0].is_empty());
    }

    #[test]
    fn manage_saved_and_legacy_chats() {
        use Action::*;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(format!("{}.dat", uuid::Uuid::new_v4()));
        let legacy = br#"[null,[{"prompt":"hello","reply":"world"}]]"#;
        std::fs::write(&path, auth::protect(legacy, true).unwrap()).unwrap();
        let mut app = App::default();
        app.chat.account.history = Some(dir.path().to_owned());
        app.chat.restore(None);
        assert_eq!(app.chat.threads[0].title(), "hello");
        for a in [
            Options(0, Manage::Rename("Notes".into())),
            SaveTitle,
            Options(0, Manage::Menu),
            Pin,
        ] {
            drop(app.update_chat(a))
        }
        app.chat.restore(None);
        assert!(app.chat.threads[0].pinned);
        assert_eq!(app.chat.threads[0].title(), "Notes");
        let current = app.chat.thread().key;
        for a in [Options(0, Manage::Delete), CancelOptions, ConfirmDelete] {
            drop(app.update_chat(a))
        }
        assert!(path.exists());
        for a in [Options(0, Manage::Delete), ConfirmDelete] {
            drop(app.update_chat(a))
        }
        assert!(!path.exists());
        assert_eq!(app.chat.thread().key, current);
        assert_eq!(app.chat.threads.len(), 1);
    }

    #[test]
    fn suggestions_do_not_send_or_overwrite() {
        let mut app = App::default();
        drop(app.update_chat(Action::Suggest("review")));
        drop(app.update_chat(Action::Suggest("other")));
        assert_eq!(app.chat.thread().draft.text().trim(), "review");
        assert!(app.chat.thread().turns.is_empty());
    }

    #[test]
    fn standalone_chat_returns_home_and_never_creates_a_project() {
        let mut app = App::default();
        drop(app.update(Message::SidebarPage(SidebarPage::Chat)));
        assert!(!app.home && app.project.is_none());
        assert_eq!(app.sidebar_page, SidebarPage::Chat);
        drop(app.view());
        drop(app.update(Chat(Action::Close)));
        assert!(app.home);
    }

    #[test]
    fn chat_sidebar_preserves_editor_layout_and_explorer_width() {
        let mut app = App {
            project: Some(PathBuf::from("project")),
            sidebar_width: 272.,
            ..App::default()
        };
        let layout = app.layout;
        drop(app.update(Message::SidebarPage(SidebarPage::Chat)));
        assert!(app.sidebar && !app.home);
        assert_eq!(app.sidebar_width, 422.);
        app.sidebar_width = 507.;
        drop(app.update(Chat(Action::Close)));
        assert_eq!(app.sidebar_page, SidebarPage::Files);
        assert_eq!(app.sidebar_width, 272.);
        assert_eq!(app.layout, layout);
        drop(app.update(Message::SidebarPage(SidebarPage::Chat)));
        assert_eq!(app.sidebar_width, 507.);
    }

    #[test]
    fn stale_stream_cannot_reach_a_new_project() {
        let mut app = App::default();
        let old = app.chat.generation;
        app.chat.reset_sessions();
        app.chat.thread_mut().turns.push(Turn {
            prompt: "new".into(),
            files: vec![],
            reply: String::new(),
        });
        drop(app.update_chat(Action::Stream(old, Event::Delta("private".into()))));
        assert!(app.chat.thread().turns[0].reply.is_empty());
    }

    #[test]
    fn removing_one_attachment_keeps_the_other() {
        let mut app = App::default();
        for name in ["code.rs", "image.png"] {
            app.chat
                .thread_mut()
                .attach(File {
                    name: name.into(),
                    bytes: vec![1, 2].into(),
                })
                .unwrap();
        }
        drop(app.update_chat(Action::Remove(0)));
        assert_eq!(app.chat.thread().files[0].name, "image.png");
        assert!(app.chat.thread().can_send());
    }
}
