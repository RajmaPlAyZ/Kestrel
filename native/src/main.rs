#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[path = "../../src-tauri/src/agents.rs"]
mod agents;
mod diagnostics;
mod editor;
mod project;
#[path = "../../src-tauri/src/project_files.rs"]
mod project_files;
#[path = "../../src-tauri/src/runtime.rs"]
mod runtime;
mod settings;

use iced::widget::{
    button, column, container, image, mouse_area, opaque, pin, row, scrollable, space, stack, text,
    text_editor, text_input,
};
use iced::{Color, Element, Fill, Font, Subscription, Task, Theme, keyboard};
use iced_term::{Terminal, TerminalView, settings::BackendSettings};
use editor::{Document, EditorCommand};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const RUNTIME: &[u8] = include_bytes!(env!("KESTREL_EMBEDDED_RUNTIME"));
const LOGO: &[u8] = include_bytes!("../../src/assets/kestrel.png");
const MONO: Font = Font::with_name("Cascadia Mono");

fn main() -> iced::Result {
    iced::application(App::default, App::update, App::view)
        .title("Kestrel Native Preview")
        .theme(theme)
        .subscription(App::subscription)
        .default_font(Font::with_name("Segoe UI"))
        .window(iced::window::Settings {
            size: iced::Size::new(1360.0, 850.0),
            min_size: Some(iced::Size::new(800.0, 530.0)),
            exit_on_close_request: false,
            ..Default::default()
        })
        .run()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Layout {
    Editor,
    Terminal,
    Agents,
    #[default]
    Split,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Menu {
    File,
    Edit,
    View,
    Help,
    Launch,
    Explorer,
}

#[derive(Debug, Clone)]
enum Launch {
    Shell,
    Runtime,
    Agent(String),
    Managed(&'static str),
}

#[derive(Debug, Clone)]
enum RuntimeOperation {
    Shell,
    Split(&'static str),
    Focus(String),
}

#[derive(Debug, Clone)]
enum Message {
    Menu(Menu),
    DismissMenu,
    Settings(settings::Action),
    RuntimeOperation(RuntimeOperation),
    RuntimePoll,
    RuntimeStatus(PathBuf, Option<runtime::RuntimeInventory>),
    ToggleRuntime,
    RuntimeConfig,
    SendSelection,
    WebLink(&'static str),
    Shortcuts,
    EntryMenu(PathBuf, f32),
    Layout(Layout),
    Sidebar,
    Home,
    OpenProject,
    Project(Option<PathBuf>),
    ProjectConfirmed(PathBuf, bool),
    WindowClose(iced::window::Id),
    WindowCloseConfirmed(iced::window::Id, bool),
    ShowClone,
    CloneUrl(String),
    CloneName(String),
    CloneSubmit,
    Cloned(Result<Option<PathBuf>, String>),
    Cleanup,
    Cleaned(Result<usize, String>),
    Browse(PathBuf),
    ToggleFollow,
    ToggleFiles,
    NewEntry(bool),
    EntryName(String),
    CreateEntry,
    DeleteEntry,
    DeleteConfirmed(PathBuf, PathBuf, bool),
    OpenFile(PathBuf),
    CloseFile(PathBuf),
    FileClosed(PathBuf, bool),
    Edit(text_editor::Action, usize),
    Editor(EditorCommand),
    Paste(PathBuf, Option<String>),
    FindText(String),
    GoTo(usize, usize),
    Problems,
    LintFile,
    Linted(PathBuf, String, Result<Vec<diagnostics::Problem>, String>),
    Diagnostics(PathBuf, String, Vec<diagnostics::Problem>),
    Save,
    ConfirmReload,
    ReloadConfirmed(PathBuf, bool),
    Reload,
    Tick,
    Launch(Launch),
    Terminal(iced_term::Event),
    SelectTerminal(u64),
    CloseTerminal(u64),
    ManagedFinished(PathBuf, Result<(), String>),
    Notice(&'static str),
    Escape,
}

struct Session {
    id: u64,
    title: String,
    terminal: Terminal,
    runtime: bool,
}

struct App {
    project: Option<PathBuf>,
    tree: project::Tree,
    recents: Vec<PathBuf>,
    follow: bool,
    recent_changes: VecDeque<PathBuf>,
    files_open: bool,
    new_entry: Option<(bool, PathBuf, String)>,
    documents: Vec<Document>,
    active_document: Option<PathBuf>,
    runtime: Option<runtime::Runtime>,
    terminals: Vec<Session>,
    active: Option<u64>,
    next_id: u64,
    home: bool,
    sidebar: bool,
    layout: Layout,
    menu: Option<Menu>,
    notice: String,
    logo: image::Handle,
    clone_form: Option<CloneForm>,
    cloning: bool,
    settings: settings::Settings,
    find: Option<String>,
    compare: bool,
    inventory: Option<runtime::RuntimeInventory>,
    polling_runtime: bool,
    runtime_open: bool,
    context_y: f32,
    shortcuts: bool,
    show_problems: bool,
}

#[derive(Default)]
struct CloneForm {
    url: String,
    name: String,
}

impl Default for App {
    fn default() -> Self {
        Self {
            project: None,
            tree: project::Tree::default(),
            recents: project::recents(),
            follow: false,
            recent_changes: VecDeque::new(),
            files_open: true,
            new_entry: None,
            documents: Vec::new(),
            active_document: None,
            runtime: None,
            terminals: Vec::new(),
            active: None,
            next_id: 0,
            home: true,
            sidebar: true,
            layout: Layout::Split,
            menu: None,
            notice: String::new(),
            logo: image::Handle::from_bytes(LOGO),
            clone_form: None,
            cloning: false,
            settings: settings::Settings::default(),
            find: None,
            compare: false,
            inventory: None,
            polling_runtime: false,
            runtime_open: true,
            context_y: 120.0,
            shortcuts: false,
            show_problems: false,
        }
    }
}

impl App {
    fn active_file(&self) -> Option<&Document> {
        let path = self.active_document.as_ref()?;
        self.documents.iter().find(|file| &file.path == path)
    }

    fn active_file_mut(&mut self) -> Option<&mut Document> {
        let path = self.active_document.as_ref()?;
        self.documents.iter_mut().find(|file| &file.path == path)
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subscriptions: Vec<_> = self
            .terminals
            .iter()
            .map(|session| session.terminal.subscription().map(Message::Terminal))
            .collect();
        subscriptions.push(iced::window::close_requests().map(Message::WindowClose));
        subscriptions.push(iced::event::listen_with(|event, status, _| {
            use keyboard::key::Named;
            if let iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event
            {
                return match key.as_ref() {
                    keyboard::Key::Character("h") if modifiers.control() && modifiers.alt() => {
                        Some(Message::SendSelection)
                    }
                    keyboard::Key::Character("f") if modifiers.control() => {
                        Some(Message::Editor(EditorCommand::Find))
                    }
                    keyboard::Key::Character("z") if modifiers.control() && modifiers.shift() => {
                        Some(Message::Editor(EditorCommand::Redo))
                    }
                    keyboard::Key::Character("z") if modifiers.control() => {
                        Some(Message::Editor(EditorCommand::Undo))
                    }
                    keyboard::Key::Character("y") if modifiers.control() => {
                        Some(Message::Editor(EditorCommand::Redo))
                    }
                    keyboard::Key::Character("s") if modifiers.control() => Some(Message::Save),
                    keyboard::Key::Character("b") if modifiers.control() => Some(Message::Sidebar),
                    keyboard::Key::Character("o") if modifiers.control() => {
                        Some(Message::OpenProject)
                    }
                    keyboard::Key::Character("1") if modifiers.control() => {
                        Some(Message::Layout(Layout::Split))
                    }
                    keyboard::Key::Character("2") if modifiers.control() => {
                        Some(Message::Layout(Layout::Agents))
                    }
                    keyboard::Key::Character("3") if modifiers.control() => {
                        Some(Message::Layout(Layout::Editor))
                    }
                    keyboard::Key::Character("4") if modifiers.control() => {
                        Some(Message::Layout(Layout::Terminal))
                    }
                    keyboard::Key::Named(Named::Escape)
                        if status == iced::event::Status::Ignored =>
                    {
                        Some(Message::Escape)
                    }
                    _ => None,
                };
            }
            None
        }));
        if !self.documents.is_empty() || self.project.is_some() {
            subscriptions
                .push(iced::time::every(Duration::from_millis(300)).map(|_| Message::Tick));
        }
        if self.runtime_open && self.terminals.iter().any(|session| session.runtime) {
            subscriptions
                .push(iced::time::every(Duration::from_secs(2)).map(|_| Message::RuntimePoll));
        }
        Subscription::batch(subscriptions)
    }

    fn update(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::Menu(menu) => self.menu = (self.menu != Some(menu)).then_some(menu),
            Message::DismissMenu => self.menu = None,
            Message::Settings(action) => {
                self.menu = None;
                return self.settings.update(action);
            }
            Message::RuntimeOperation(operation) => return self.runtime_action(operation),
            Message::ToggleRuntime => {
                self.menu = None;
                self.runtime_open = !self.runtime_open;
            }
            Message::RuntimeConfig => {
                self.menu = None;
                match get_runtime(&mut self.runtime) {
                    Ok(runtime) => {
                        let path = runtime.config.clone();
                        self.home = false;
                        if self.project.is_none() {
                            self.layout = Layout::Editor;
                        }
                        return self.update(Message::OpenFile(path));
                    }
                    Err(error) => self.notice = error,
                }
            }
            Message::SendSelection => return self.send_selection(),
            Message::WebLink(link) => return self.open_terminal_link(link),
            Message::Shortcuts => {
                self.menu = None;
                self.shortcuts = !self.shortcuts;
            }
            Message::EntryMenu(path, y) => {
                self.tree.selected = Some(path);
                self.context_y = y;
                self.menu = Some(Menu::Explorer);
            }
            Message::RuntimePoll => {
                if !self.polling_runtime {
                    if let (Some(runtime), Some(project)) = (&self.runtime, self.project.clone()) {
                        self.polling_runtime = true;
                        let client = runtime::RuntimeClient::new(runtime, &project);
                        return Task::perform(
                            async move {
                                let inventory =
                                    tokio::task::spawn_blocking(move || client.inventory().ok())
                                        .await
                                        .ok()
                                        .flatten();
                                (project, inventory)
                            },
                            |(project, inventory)| Message::RuntimeStatus(project, inventory),
                        );
                    }
                }
            }
            Message::RuntimeStatus(project, inventory) => {
                if self.project.as_ref() == Some(&project) {
                    self.polling_runtime = false;
                    self.inventory = inventory;
                }
            }
            Message::Layout(layout) => {
                self.layout = layout;
                self.menu = None;
                if self.project.is_some() && !self.home {
                    if layout == Layout::Agents {
                        return self.update(Message::Launch(Launch::Runtime));
                    }
                    if layout == Layout::Terminal {
                        if let Some(shell) = self
                            .terminals
                            .iter()
                            .find(|session| session.title == "PowerShell")
                        {
                            return self.update(Message::SelectTerminal(shell.id));
                        }
                        return self.update(Message::Launch(Launch::Shell));
                    }
                }
            }
            Message::Sidebar => {
                self.sidebar = !self.sidebar;
                self.menu = None;
            }
            Message::Home => {
                self.home = true;
                self.menu = None;
                self.clone_form = None;
                self.notice.clear();
            }
            Message::Escape => {
                self.menu = None;
                self.settings.page = None;
                self.clone_form = None;
                self.find = None;
                self.compare = false;
                self.new_entry = None;
                self.shortcuts = false;
            }
            Message::Notice(notice) => {
                self.notice = notice.into();
                self.menu = None;
            }
            Message::OpenProject => {
                self.menu = None;
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .pick_folder()
                            .await
                            .map(|folder| folder.path().to_owned())
                    },
                    Message::Project,
                );
            }
            Message::WindowClose(id) => {
                if self.documents.iter().any(|file| file.dirty) {
                    return Task::perform(
                        discard_dialog(
                            "Close Kestrel",
                            "Discard all unsaved edits and close Kestrel?",
                        ),
                        move |confirmed| Message::WindowCloseConfirmed(id, confirmed),
                    );
                }
                return iced::window::close(id);
            }
            Message::WindowCloseConfirmed(id, confirmed) => {
                if confirmed {
                    return iced::window::close(id);
                }
            }
            Message::ProjectConfirmed(path, confirmed) => {
                if confirmed {
                    self.documents.clear();
                    self.active_document = None;
                    return self.update(Message::Project(Some(path)));
                }
            }
            Message::Project(Some(path)) => {
                self.clone_form = None;
                self.menu = None;
                let path = match fs::canonicalize(&path) {
                    Ok(path) => PathBuf::from(runtime::display_path(&path)),
                    Err(error) => {
                        self.notice = error.to_string();
                        return Task::none();
                    }
                };
                if self.project.as_ref() != Some(&path) {
                    if self.documents.iter().any(|file| file.dirty) {
                        return Task::perform(
                            discard_dialog(
                                "Switch project",
                                "Discard unsaved edits in the current project?",
                            ),
                            move |confirmed| Message::ProjectConfirmed(path.clone(), confirmed),
                        );
                    }
                    let tree = match project::Tree::open(&path) {
                        Ok(tree) => tree,
                        Err(error) => {
                            self.notice = error;
                            return Task::none();
                        }
                    };
                    self.terminals.clear();
                    self.active = None;
                    self.inventory = None;
                    self.polling_runtime = false;
                    self.documents.clear();
                    self.active_document = None;
                    self.layout = Layout::Split;
                    self.tree = tree;
                    self.recent_changes.clear();
                    project::remember(&mut self.recents, &path);
                    self.new_entry = None;
                    self.project = Some(path);
                }
                self.home = false;
                self.notice.clear();
                return self.update(Message::Launch(Launch::Runtime));
            }
            Message::Project(None) => {}
            Message::ShowClone => {
                self.home = true;
                self.menu = None;
                self.notice.clear();
                self.clone_form = Some(CloneForm::default());
            }
            Message::CloneUrl(url) => {
                if let Some(form) = &mut self.clone_form {
                    form.url = url;
                }
            }
            Message::CloneName(name) => {
                if let Some(form) = &mut self.clone_form {
                    form.name = name;
                }
            }
            Message::CloneSubmit => {
                if let Some(form) = self.clone_form.as_ref().filter(|_| !self.cloning) {
                    self.cloning = true;
                    self.notice.clear();
                    let (url, name) = (form.url.clone(), form.name.clone());
                    return Task::perform(
                        async move {
                            let Some(parent) = rfd::AsyncFileDialog::new()
                                .set_title("Choose where to clone")
                                .pick_folder()
                                .await
                            else {
                                return Ok(None);
                            };
                            let parent = runtime::display_path(parent.path());
                            tokio::task::spawn_blocking(move || {
                                project_files::clone_project(url, parent, name)
                            })
                            .await
                            .map_err(|error| error.to_string())?
                            .map(|path| Some(PathBuf::from(path)))
                        },
                        Message::Cloned,
                    );
                }
            }
            Message::Cloned(result) => {
                self.cloning = false;
                match result {
                    Ok(Some(path)) => return self.update(Message::Project(Some(path))),
                    Ok(None) => {}
                    Err(error) => self.notice = error,
                }
            }
            Message::Cleanup => return Task::perform(clean_installers(), Message::Cleaned),
            Message::Cleaned(result) => match result {
                Ok(0) => {}
                Ok(count) => self.notice = format!("Removed {count} old installer(s)."),
                Err(error) => self.notice = error,
            },
            Message::Browse(path) => {
                if let Err(error) = self.tree.toggle(&path) {
                    self.notice = error;
                }
            }
            Message::ToggleFollow => {
                self.menu = None;
                self.follow = !self.follow;
            }
            Message::ToggleFiles => self.files_open = !self.files_open,
            Message::NewEntry(directory) => {
                self.menu = None;
                if let Some(root) = &self.project {
                    let parent = self
                        .tree
                        .selected
                        .as_ref()
                        .and_then(|path| {
                            if path.is_dir() {
                                Some(path.as_path())
                            } else {
                                path.parent()
                            }
                        })
                        .unwrap_or(root);
                    self.new_entry = Some((directory, parent.to_owned(), String::new()));
                    return iced::widget::operation::focus("project-entry");
                }
            }
            Message::EntryName(name) => {
                if let Some((_, _, input)) = &mut self.new_entry {
                    *input = name;
                }
            }
            Message::CreateEntry => {
                if let (Some(root), Some((directory, parent, name))) =
                    (&self.project, &self.new_entry)
                {
                    match project::create(root, parent, name, *directory) {
                        Ok(path) => {
                            let is_dir = *directory;
                            let _ = self.tree.refresh(parent);
                            self.new_entry = None;
                            if !is_dir {
                                return self.update(Message::OpenFile(path));
                            }
                            self.tree.selected = Some(path);
                        }
                        Err(error) => self.notice = error,
                    }
                }
            }
            Message::DeleteEntry => {
                self.menu = None;
                if let (Some(root), Some(path)) = (self.project.clone(), self.tree.selected.clone())
                {
                    return Task::perform(
                        async move {
                            let decision = rfd::AsyncMessageDialog::new()
                                .set_title("Delete from project")
                                .set_description(format!("Permanently delete {}?", path.display()))
                                .set_level(rfd::MessageLevel::Warning)
                                .set_buttons(rfd::MessageButtons::YesNo)
                                .show()
                                .await;
                            (root, path, decision == rfd::MessageDialogResult::Yes)
                        },
                        |(root, path, confirmed)| Message::DeleteConfirmed(root, path, confirmed),
                    );
                }
            }
            Message::DeleteConfirmed(root, path, confirmed) => {
                if confirmed && self.project.as_ref() == Some(&root) {
                    match project::delete(&root, &path) {
                        Ok(()) => {
                            self.documents
                                .retain(|file| !file.path.starts_with(&path) || file.dirty);
                            if self.active_file().is_none() {
                                self.active_document =
                                    self.documents.last().map(|file| file.path.clone());
                            }
                            if let Some(parent) = path.parent() {
                                let _ = self.tree.refresh(parent);
                            }
                            self.tree.selected = None;
                        }
                        Err(error) => self.notice = error,
                    }
                }
            }
            Message::OpenFile(path) => {
                let path = fs::canonicalize(&path)
                    .map(|real| PathBuf::from(runtime::display_path(&real)))
                    .unwrap_or(path);
                if !self.documents.iter().any(|file| file.path == path) {
                    match Document::open(path.clone()) {
                        Ok(file) => self.documents.push(file),
                        Err(error) => {
                            self.notice = error.to_string();
                            return Task::none();
                        }
                    }
                }
                self.active_document = Some(path);
                self.tree.selected = self.active_document.clone();
                self.compare = false;
                self.notice.clear();
                if matches!(self.layout, Layout::Terminal | Layout::Agents) {
                    self.layout = Layout::Split;
                }
            }
            Message::CloseFile(path) => {
                self.menu = None;
                if self
                    .documents
                    .iter()
                    .any(|file| file.path == path && file.dirty)
                {
                    return Task::perform(
                        async move {
                            let decision = rfd::AsyncMessageDialog::new()
                                .set_title("Close file")
                                .set_description("Discard the unsaved changes in this file?")
                                .set_level(rfd::MessageLevel::Warning)
                                .set_buttons(rfd::MessageButtons::YesNo)
                                .show()
                                .await;
                            (path, decision == rfd::MessageDialogResult::Yes)
                        },
                        |(path, confirmed)| Message::FileClosed(path, confirmed),
                    );
                }
                return self.update(Message::FileClosed(path, true));
            }
            Message::FileClosed(path, confirmed) => {
                if confirmed {
                    if let Some(index) = self.documents.iter().position(|file| file.path == path) {
                        self.documents.remove(index);
                        if self.active_document.as_ref() == Some(&path) {
                            self.active_document = self
                                .documents
                                .get(index)
                                .or_else(|| self.documents.last())
                                .map(|file| file.path.clone());
                        }
                    }
                }
            }
            Message::Edit(action, visible) => {
                if let Some(file) = self.active_file_mut() {
                    file.edit(action, visible);
                }
            }
            Message::Editor(command) => return self.editor_command(command),
            Message::FindText(value) => self.find = Some(value),
            Message::GoTo(line, column) => {
                if let Some(file) = self.active_file_mut() {
                    file.jump(line, column);
                }
            }
            Message::Problems => self.show_problems = !self.show_problems,
            Message::LintFile => {
                self.menu = None;
                if let (Some(file), Some(root)) = (self.active_file(), self.project.clone()) {
                    let path = file.path.clone();
                    let source = file.content.text();
                    return Task::perform(async move {
                        tokio::task::spawn_blocking(move || {
                            let result = diagnostics::eslint(&root, &path, &source);
                            (path, source, result)
                        }).await.ok()
                    }, |result| match result {
                        Some((path, source, issues)) => Message::Linted(path, source, issues),
                        None => Message::Notice("The lint job did not finish."),
                    });
                }
            }
            Message::Linted(path, source, result) => match result {
                Ok(issues) => {
                    if let Some(file) = self.documents.iter_mut().find(|file| file.path == path && file.content.text() == source) {
                        self.notice = format!("ESLint found {} issue(s).", issues.len());
                        self.show_problems = true;
                        file.lint = issues;
                    }
                }
                Err(error) => self.notice = error,
            },
            Message::Paste(path, Some(value)) => {
                if self.active_document.as_ref() == Some(&path) {
                    if let Some(file) = self.active_file_mut() {
                        file.edit(
                            text_editor::Action::Edit(text_editor::Edit::Paste(value.into())),
                            file.visible,
                        );
                    }
                }
            }
            Message::Paste(_, None) => {}
            Message::Diagnostics(path, checked, problems) => {
                if let Some(file) = self.documents.iter_mut().find(|file| {
                    file.path == path && file.check_at.is_none() && file.content.text() == checked
                }) {
                    file.checks = problems;
                }
            }
            Message::ConfirmReload => {
                self.menu = None;
                if let Some(file) = self.active_file() {
                    if !file.dirty {
                        return self.update(Message::Reload);
                    }
                    let path = file.path.clone();
                    return Task::perform(
                        async move {
                            let decision = rfd::AsyncMessageDialog::new()
                                .set_title("Reload file from disk")
                                .set_description("Discard your unsaved edits and reload the file?")
                                .set_level(rfd::MessageLevel::Warning)
                                .set_buttons(rfd::MessageButtons::YesNo)
                                .show()
                                .await;
                            (path, decision == rfd::MessageDialogResult::Yes)
                        },
                        |(path, confirmed)| Message::ReloadConfirmed(path, confirmed),
                    );
                }
            }
            Message::ReloadConfirmed(path, confirmed) => {
                if confirmed && self.active_file().is_some_and(|file| file.path == path) {
                    return self.update(Message::Reload);
                }
            }
            Message::Tick | Message::Reload => {
                let reload = matches!(msg, Message::Reload);
                let mut checks = Vec::new();
                for file in &mut self.documents {
                    let force = reload && self.active_document.as_ref() == Some(&file.path);
                    if force || (!reload && file.changed_on_disk()) {
                        match file.refresh(force) {
                            Ok(true) if self.active_document.as_ref() == Some(&file.path) => {
                                self.notice = "File updated from disk.".into();
                            }
                            Ok(_) => {}
                            Err(error) => {
                                file.conflict = true;
                                if self.active_document.as_ref() == Some(&file.path) {
                                    self.notice = format!("File on disk unavailable. {error}");
                                }
                            }
                        }
                    }
                    if file.check_at.is_some_and(|due| due <= Instant::now()) {
                        file.check_at = None;
                        let path = file.path.clone();
                        let source = file.content.text();
                        checks.push(Task::perform(
                            async move {
                                tokio::task::spawn_blocking(move || {
                                    let problems = diagnostics::inspect(&path, &source);
                                    (path, source, problems)
                                })
                                .await
                                .ok()
                            },
                            |result| match result {
                                Some((path, source, problems)) => {
                                    Message::Diagnostics(path, source, problems)
                                }
                                None => Message::Notice("The syntax check could not finish."),
                            },
                        ));
                    }
                }
                if reload {
                    self.menu = None;
                }
                if !reload {
                    if let Some(root) = &self.project {
                        let paths = self.tree.changes(root);
                        for path in paths.iter().filter(|path| path.is_file()) {
                            self.recent_changes.retain(|previous| previous != path);
                            self.recent_changes.push_front(path.clone());
                        }
                        self.recent_changes.truncate(8);
                        if self.follow
                            && !self.home
                            && !self.active_file().is_some_and(|file| file.dirty)
                        {
                            if let Some(path) = paths.into_iter().find_map(|path| {
                                let inactive = self.active_document.as_ref() != Some(&path);
                                (inactive && path.extension().is_some() && path.is_file())
                                    .then(|| project::resolve(root, &path).ok())
                                    .flatten()
                            }) {
                                checks.push(self.update(Message::OpenFile(path)));
                            }
                        }
                    }
                }
                return Task::batch(checks);
            }
            Message::Save => {
                self.menu = None;
                if let Some(file) = self.active_file_mut() {
                    self.notice = match file.save() {
                        Ok(()) => "Saved.".into(),
                        Err(error) => error,
                    };
                }
            }
            Message::Launch(launch) => {
                self.menu = None;
                if let Launch::Managed(target) = launch {
                    return self.launch_managed(target);
                }
                match self.launch(launch) {
                    Ok(id) => return self.update(Message::SelectTerminal(id)),
                    Err(error) => self.notice = error,
                }
            }
            Message::ManagedFinished(project, result) => {
                if self.project.as_ref() == Some(&project) {
                    self.notice = result.err().unwrap_or_default();
                }
            }
            Message::SelectTerminal(id) => {
                if let Some(session) = self.terminals.iter().find(|session| session.id == id) {
                    self.active = Some(id);
                    if self.layout == Layout::Editor {
                        self.layout = Layout::Split;
                    }
                    return TerminalView::focus(session.terminal.widget_id().clone());
                }
            }
            Message::CloseTerminal(id) => {
                self.terminals.retain(|session| session.id != id);
                if self.active == Some(id) {
                    self.active = self.terminals.last().map(|session| session.id);
                }
            }
            Message::Terminal(iced_term::Event::BackendCall(id, command)) => {
                if let Some(session) = self.terminals.iter_mut().find(|session| session.id == id) {
                    match session
                        .terminal
                        .handle(iced_term::Command::ProxyToBackend(command))
                    {
                        iced_term::actions::Action::Shutdown => {
                            return self.update(Message::CloseTerminal(id));
                        }
                        iced_term::actions::Action::OpenLink(link) => {
                            return self.open_terminal_link(&link);
                        }
                        iced_term::actions::Action::ChangeTitle(_)
                        | iced_term::actions::Action::Ignore => {}
                    }
                }
            }
        }
        Task::none()
    }

    fn launch(&mut self, launch: Launch) -> Result<u64, String> {
        let is_runtime = matches!(launch, Launch::Runtime);
        if is_runtime {
            if let Some(session) = self.terminals.iter().find(|session| session.runtime) {
                return Ok(session.id);
            }
        }
        let cwd = self.project.as_ref().ok_or("Open a project first.")?;
        let (name, program, args, env) = match launch {
            Launch::Shell => (
                "PowerShell".to_owned(),
                runtime::shell(),
                vec!["-NoLogo".into()],
                HashMap::new(),
            ),
            Launch::Runtime => {
                let runtime = get_runtime(&mut self.runtime)?;
                runtime.refresh_config()?;
                let env = runtime::runtime_env(runtime, cwd)
                    .into_iter()
                    .map(|(key, value)| (key.into(), value.to_string_lossy().into_owned()))
                    .collect();
                ("Runtime".to_owned(), runtime.exe.clone(), Vec::new(), env)
            }
            Launch::Agent(id) => {
                let request = self.settings.launch(&id)?;
                let name = request.name().to_owned();
                let runtime = get_runtime(&mut self.runtime)?;
                let command = request.command(cwd, &runtime.data)?;
                let mut argv = command.get_argv().iter();
                let program = PathBuf::from(argv.next().ok_or("Agent command is empty.")?);
                let args = argv
                    .map(|value| value.to_string_lossy().into_owned())
                    .collect();
                let env = command
                    .iter_extra_env_as_str()
                    .map(|(key, value)| (key.into(), value.into()))
                    .collect();
                (name, program, args, env)
            }
            Launch::Managed(_) => unreachable!("Managed agents use the runtime API."),
        };
        self.next_id += 1;
        let id = self.next_id;
        let mut settings = iced_term::settings::Settings::default();
        settings.font.font_type = MONO;
        settings.font.size = 13.0;
        settings.backend = BackendSettings {
            program: program.to_string_lossy().into_owned(),
            args,
            env,
            working_directory: Some(cwd.clone()),
        };
        let terminal = Terminal::new(id, settings).map_err(|error| format!("{name}: {error}"))?;
        self.terminals.push(Session {
            id,
            title: name,
            terminal,
            runtime: is_runtime,
        });
        self.notice.clear();
        Ok(id)
    }

    fn launch_managed(&mut self, target: &'static str) -> Task<Message> {
        let id = match self.launch(Launch::Runtime) {
            Ok(id) => id,
            Err(error) => {
                self.notice = error;
                return Task::none();
            }
        };
        let project = self.project.clone().unwrap();
        let client = runtime::RuntimeClient::new(self.runtime.as_ref().unwrap(), &project);
        let focus = self.update(Message::SelectTerminal(id));
        let start = Task::perform(
            async move {
                let result =
                    tokio::task::spawn_blocking(move || agents::launch_managed(&client, target))
                        .await
                        .unwrap_or_else(|error| Err(error.to_string()));
                (project, result)
            },
            |(project, result)| Message::ManagedFinished(project, result),
        );
        Task::batch([focus, start])
    }

    fn runtime_action(&mut self, operation: RuntimeOperation) -> Task<Message> {
        self.menu = None;
        let id = match self.launch(Launch::Runtime) {
            Ok(id) => id,
            Err(error) => {
                self.notice = error;
                return Task::none();
            }
        };
        let project = self.project.clone().unwrap();
        let client = runtime::RuntimeClient::new(self.runtime.as_ref().unwrap(), &project);
        let focus = self.update(Message::SelectTerminal(id));
        let execute = Task::perform(
            async move {
                let result = tokio::task::spawn_blocking(move || match operation {
                    RuntimeOperation::Shell => client.open_shell(),
                    RuntimeOperation::Split(direction) => client.split(direction),
                    RuntimeOperation::Focus(tab) => client.focus(&tab),
                })
                .await
                .unwrap_or_else(|error| Err(error.to_string()));
                (project, result)
            },
            |(project, result)| Message::ManagedFinished(project, result),
        );
        Task::batch([focus, execute])
    }

    fn send_selection(&mut self) -> Task<Message> {
        self.menu = None;
        let Some(file) = self.active_file() else {
            return Task::none();
        };
        let Some(value) = file
            .content
            .selection()
            .filter(|text| !text.trim().is_empty())
        else {
            self.notice = "Select some code in the editor first.".into();
            return Task::none();
        };
        let cursor = file.content.cursor();
        let first = cursor.position.line;
        let second = cursor.selection.map_or(first, |start| start.line);
        let path = runtime::display_path(&file.path);
        let payload = format!(
            "{path}:{}-{}\n{value}",
            first.min(second) + 1,
            first.max(second) + 1
        );
        let clean = payload
            .chars()
            .filter(|ch| !ch.is_control() || matches!(ch, '\n' | '\t'))
            .collect::<String>();
        if let Some(session) = self
            .terminals
            .iter_mut()
            .find(|session| Some(session.id) == self.active)
        {
            session.terminal.handle(iced_term::Command::ProxyToBackend(
                iced_term::BackendCommand::Write(
                    format!("\x1b[200~{clean}\x1b[201~]").into_bytes(),
                ),
            ));
            self.notice = "Selection sent to the active terminal.".into();
            let id = session.id;
            return self.update(Message::SelectTerminal(id));
        }
        self.notice = "Open a terminal first.".into();
        Task::none()
    }

    fn open_terminal_link(&mut self, link: &str) -> Task<Message> {
        use std::os::windows::process::CommandExt;
        self.menu = None;
        if let Ok(url) = url::Url::parse(link) {
            if matches!(url.scheme(), "http" | "https") && url.has_host() {
                let windows =
                    std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
                if let Err(error) =
                    std::process::Command::new(PathBuf::from(windows).join("explorer.exe"))
                        .arg(url.as_str())
                        .creation_flags(runtime::NO_WINDOW)
                        .spawn()
                {
                    self.notice = error.to_string();
                }
                return Task::none();
            }
        }
        if let (Some(root), Some((path, line, column))) =
            (&self.project, project::terminal_location(link))
        {
            match project::resolve(root, &path) {
                Ok(path) => {
                    let open = self.update(Message::OpenFile(path.clone()));
                    if self.active_document.as_ref() == Some(&path) {
                        let jump = self.update(Message::GoTo(line, column));
                        return Task::batch([open, jump]);
                    }
                    return open;
                }
                Err(error) => self.notice = error,
            }
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let menu_bar = row![
            image(self.logo.clone()).width(19).height(19),
            menu_button("File", Menu::File),
            menu_button("Edit", Menu::Edit),
            menu_button("View", Menu::View),
            menu_button("Help", Menu::Help),
            space::horizontal(),
            text("Kestrel").size(13).color(color(0xa0a7b4)),
        ]
        .spacing(5)
        .align_y(iced::Center);
        let bar = container(menu_bar)
            .padding([4, 12])
            .width(Fill)
            .style(|_| surface(0x1b1c20));
        let body = if self.home {
            self.home_view()
        } else {
            self.workbench()
        };
        let mut frame = column![bar, body].height(Fill);
        if !self.notice.is_empty() {
            frame = frame.push(
                container(text(&self.notice).size(12))
                    .padding([5, 12])
                    .width(Fill)
                    .style(|_| surface(0x1b1c20)),
            );
        }
        if self.settings.page.is_some() {
            let backdrop = mouse_area(container(space::vertical()).width(Fill).height(Fill).style(
                |_| container::Style::default().background(Color::from_rgba(0.0, 0.0, 0.0, 0.55)),
            ))
            .on_press(Message::Settings(settings::Action::Close));
            return stack![
                frame,
                backdrop,
                container(opaque(self.settings.view())).center(Fill)
            ]
            .into();
        }
        if self.shortcuts {
            let close = mouse_area(container(space::vertical()).width(Fill).height(Fill).style(
                |_| container::Style::default().background(Color::from_rgba(0.0, 0.0, 0.0, 0.55)),
            ))
            .on_press(Message::Shortcuts);
            let content = column![
                row![
                    text("Keyboard shortcuts").size(19),
                    space::horizontal(),
                    quiet("Close", Message::Shortcuts)
                ],
                text("Ctrl+1 Split    Ctrl+2 Agents    Ctrl+3 Code    Ctrl+4 CLI"),
                text("Ctrl+B Toggle sidebar    Ctrl+O Open project"),
                text("Ctrl+S Save    Ctrl+F Find    Ctrl+Z Undo    Ctrl+Y Redo"),
                text("Ctrl+Alt+H Send selection to agent"),
            ]
            .spacing(13);
            return stack![
                frame,
                close,
                container(opaque(
                    container(content)
                        .padding(19)
                        .width(550)
                        .style(|_| surface(0x23252a))
                ))
                .center(Fill)
            ]
            .into();
        }
        if let Some(menu) = self.menu {
            let (x, y) = match menu {
                Menu::File => (34., 35.),
                Menu::Edit => (76., 35.),
                Menu::View => (120., 35.),
                Menu::Help => (165., 35.),
                Menu::Launch => (if self.sidebar { 243. } else { 7. }, 109.),
                Menu::Explorer => (28., self.context_y),
            };
            let backdrop = mouse_area(container(space::vertical()).width(Fill).height(Fill))
                .on_press(Message::DismissMenu);
            return stack![frame, backdrop, pin(opaque(self.menu_view(menu))).x(x).y(y)].into();
        }
        frame.into()
    }

    fn home_view(&self) -> Element<'_, Message> {
        if let Some(form) = &self.clone_form {
            let destination =
                (!self.cloning && !form.url.trim().is_empty() && !form.name.trim().is_empty())
                    .then_some(Message::CloneSubmit);
            let clone = column![
                text("Git clone").size(19),
                text_input("Repository URL", &form.url)
                    .on_input(Message::CloneUrl)
                    .padding(8),
                text_input("New folder name", &form.name)
                    .on_input(Message::CloneName)
                    .padding(8),
                row![
                    button("Cancel")
                        .style(button::secondary)
                        .on_press(Message::Home),
                    button(if self.cloning {
                        "Cloning…"
                    } else {
                        "Choose destination"
                    })
                    .on_press_maybe(destination),
                ]
                .spacing(8),
            ]
            .spacing(12)
            .width(390);
            return container(clone).center(Fill).into();
        }
        let actions = column![
            home_action("Open project", Message::OpenProject, true),
            home_action("Git clone", Message::ShowClone, false),
            home_action("Delete previous versions", Message::Cleanup, false),
        ]
        .spacing(10);
        container(actions).center(Fill).into()
    }

    fn workbench(&self) -> Element<'_, Message> {
        let panes = match self.layout {
            Layout::Editor => row![self.editor_view()],
            Layout::Terminal | Layout::Agents => row![self.terminal_view()],
            Layout::Split => row![
                container(self.terminal_view())
                    .width(iced::Length::FillPortion(58))
                    .height(Fill),
                container(self.editor_view())
                    .width(iced::Length::FillPortion(42))
                    .height(Fill),
            ]
            .spacing(1),
        };
        let content = if self.sidebar && self.project.is_some() {
            row![self.sidebar_view(), panes].spacing(1)
        } else {
            panes
        };
        let mut modes = row![quiet("Home", Message::Home), quiet("Sidebar", Message::Sidebar)].spacing(5);
        if self.project.is_some() {
            for (label, mode) in [("Split", Layout::Split), ("Agents", Layout::Agents),
                ("Code", Layout::Editor), ("CLI", Layout::Terminal)] {
                let mut control = quiet(label, Message::Layout(mode));
                if self.layout == mode { control = control.style(button::secondary); }
                modes = modes.push(control);
            }
        }
        column![container(modes).padding([6, 10]).height(41).width(Fill).style(|_| surface(0x1b1c20)),
            content].height(Fill).into()
    }

    fn sidebar_view(&self) -> Element<'_, Message> {
        let project = self.project.as_ref().unwrap();
        let title = project
            .file_name()
            .unwrap_or(project.as_os_str())
            .to_string_lossy();
        let mut files = column![].spacing(1);
        if self.files_open {
            for (index, (depth, entry, open)) in self.tree.visible(project).into_iter().enumerate()
            {
                let icon = if entry.directory {
                    if open { "⌄ " } else { "› " }
                } else {
                    "  "
                };
                let action = if entry.directory {
                    Message::Browse(entry.path.clone())
                } else {
                    Message::OpenFile(entry.path.clone())
                };
                let mut item = quiet(format!("{icon}{}", entry.name), action).width(Fill);
                if self.tree.selected.as_ref() == Some(&entry.path) {
                    item = item.style(button::secondary);
                }
                files = files.push(
                    mouse_area(
                        container(item)
                            .padding(iced::Padding {
                                left: 12. * depth.min(8) as f32,
                                ..Default::default()
                            })
                            .width(Fill),
                    )
                    .on_right_press(Message::EntryMenu(
                        entry.path.clone(),
                        (145. + 27. * index as f32).min(400.),
                    )),
                );
            }
        }
        let mut explorer = column![
            row![
                quiet(
                    if self.files_open {
                        "⌄  Files"
                    } else {
                        "›  Files"
                    },
                    Message::ToggleFiles
                ),
                space::horizontal(),
                quiet("+ File", Message::NewEntry(false)),
                quiet("+ Folder", Message::NewEntry(true)),
            ]
            .align_y(iced::Center)
        ];
        if let Some((is_dir, _, value)) = &self.new_entry {
            explorer = explorer.push(
                row![
                    text_input(if *is_dir { "Folder name" } else { "File name" }, value)
                        .id("project-entry")
                        .on_input(Message::EntryName)
                        .on_submit(Message::CreateEntry),
                    quiet("✓", Message::CreateEntry),
                    quiet("×", Message::Escape)
                ]
                .align_y(iced::Center),
            );
        }
        if self.tree.selected.is_some() {
            explorer = explorer.push(quiet("Delete selected…", Message::DeleteEntry));
        }
        let mut runtime_section = column![quiet(
            if self.runtime_open {
                "⌄  Runtime sessions"
            } else {
                "›  Runtime sessions"
            },
            Message::ToggleRuntime
        )];
        if self.runtime_open {
            if let Some(inventory) = &self.inventory {
                let mut items = column![].spacing(2);
                for workspace in &inventory.workspaces {
                    items = items.push(text(&workspace.label).size(12).color(color(0xa0a7b4)));
                    for tab in inventory
                        .tabs
                        .iter()
                        .filter(|tab| tab.workspace_id == workspace.workspace_id)
                    {
                        let label = format!(
                            "{}{}  ·  {}  ·  {}",
                            if tab.focused { "› " } else { "" },
                            tab.label,
                            tab.pane_count,
                            tab.agent_status
                        );
                        items = items.push(quiet(
                            label,
                            Message::RuntimeOperation(RuntimeOperation::Focus(tab.tab_id.clone())),
                        ));
                    }
                }
                runtime_section =
                    runtime_section.push(container(scrollable(items)).max_height(145));
            }
        }
        let changes = self.recent_changes.iter().take(3).fold(column![].spacing(1), |list, path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            list.push(quiet(name, Message::OpenFile(path.clone())))
        });
        let sidebar = column![
            quiet("‹ Home", Message::Home),
            text(title).size(14),
            explorer,
            scrollable(files)
                .direction(scrollable::Direction::Vertical(
                    scrollable::Scrollbar::new().width(6).scroller_width(5)
                ))
                .height(Fill),
            row![text("Live changes").size(12), space::horizontal(),
                quiet(if self.follow { "Following" } else { "Follow" }, Message::ToggleFollow)].align_y(iced::Center),
            changes,
            quiet("Open Runtime", Message::Launch(Launch::Runtime)).width(Fill),
            runtime_section,
            quiet("Send selection", Message::SendSelection).width(Fill),
            quiet(
                "Agent settings…",
                Message::Settings(settings::Action::Page(settings::Page::Launchers))
            )
            .width(Fill),
        ]
        .spacing(7);
        container(sidebar)
            .width(236)
            .height(Fill)
            .padding(10)
            .style(|_| surface(0x1c1d21))
            .into()
    }
    fn terminal_view(&self) -> Element<'_, Message> {
        let mut tabs = row![].align_y(iced::Center).spacing(4);
        for session in &self.terminals {
            let mut tab = quiet(&session.title, Message::SelectTerminal(session.id));
            if self.active == Some(session.id) {
                tab = tab.style(button::secondary);
            }
            tabs = tabs.push(row![tab, quiet("×", Message::CloseTerminal(session.id))]);
        }
        let toolbar = row![
            scrollable(tabs).direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new().width(2).scroller_width(2)
            )),
            quiet("+", Message::Menu(Menu::Launch)),
        ]
        .align_y(iced::Center);
        let pane = column![
            container(toolbar)
                .padding([3, 8])
                .width(Fill)
                .style(|_| surface(0x1c1d21))
        ]
        .height(Fill);
        let terminal = self
            .terminals
            .iter()
            .find(|session| Some(session.id) == self.active);
        if let Some(session) = terminal {
            let view: Element<'_, iced_term::Event> = TerminalView::show(&session.terminal).into();
            pane.push(view.map(Message::Terminal)).into()
        } else {
            pane.push(container(quiet("New terminal", Message::Menu(Menu::Launch))).center(Fill))
                .into()
        }
    }

    fn menu_view(&self, menu: Menu) -> Element<'_, Message> {
        let mut actions = Vec::new();
        let mut add = |label: &str, action| actions.push((label.to_owned(), action));
        match menu {
            Menu::File => {
                add("Home", Message::Home);
                add("Git clone…", Message::ShowClone);
                add("Delete previous versions…", Message::Cleanup);
                add("Open project          Ctrl+O", Message::OpenProject);
                for path in self.recents.iter().take(5) {
                    let name = path
                        .file_name()
                        .unwrap_or(path.as_os_str())
                        .to_string_lossy();
                    add(
                        &format!("Open recent: {name}"),
                        Message::Project(Some(path.clone())),
                    );
                }
                if self.project.is_some() {
                    add("New file…", Message::NewEntry(false));
                }
                add("Save                        Ctrl+S", Message::Save);
                if let Some(path) = &self.active_document {
                    add("Close file", Message::CloseFile(path.clone()));
                }
            }
            Menu::Edit => {
                for (label, command) in [
                    ("Undo                      Ctrl+Z", EditorCommand::Undo),
                    ("Redo                      Ctrl+Y", EditorCommand::Redo),
                    ("Cut                         Ctrl+X", EditorCommand::Cut),
                    ("Copy                      Ctrl+C", EditorCommand::Copy),
                    ("Paste                     Ctrl+V", EditorCommand::Paste),
                    ("Find                       Ctrl+F", EditorCommand::Find),
                    ("Select all               Ctrl+A", EditorCommand::SelectAll),
                    ("Compare with disk", EditorCommand::Compare),
                ] {
                    add(label, Message::Editor(command));
                }
                add("Reload file from disk", Message::ConfirmReload);
                add("Run project ESLint", Message::LintFile);
            }
            Menu::View => {
                add(
                    "Split                         Ctrl+1",
                    Message::Layout(Layout::Split),
                );
                add(
                    "Agents                     Ctrl+2",
                    Message::Layout(Layout::Agents),
                );
                add(
                    "Editor                      Ctrl+3",
                    Message::Layout(Layout::Editor),
                );
                add(
                    "CLI terminal            Ctrl+4",
                    Message::Layout(Layout::Terminal),
                );
                add("Toggle sidebar      Ctrl+B", Message::Sidebar);
                add(
                    "Agent settings…",
                    Message::Settings(settings::Action::Page(settings::Page::Connections)),
                );
                add("Runtime sessions", Message::ToggleRuntime);
                add("Edit Runtime config", Message::RuntimeConfig);
                add(
                    if self.follow {
                        "Stop following file changes"
                    } else {
                        "Follow file changes"
                    },
                    Message::ToggleFollow,
                );
            }
            Menu::Help => {
                add("Keyboard shortcuts", Message::Shortcuts);
                add(
                    "Kestrel on GitHub",
                    Message::WebLink("https://github.com/RajmaPlAyZ/Kestrel"),
                );
                add(
                    "About Kestrel Native",
                    Message::Notice("Kestrel Native · Iced / WGPU / Alacritty Terminal"),
                );
            }
            Menu::Explorer => {
                add("New file…", Message::NewEntry(false));
                add("New folder…", Message::NewEntry(true));
                add("Delete…", Message::DeleteEntry);
            }
            Menu::Launch => {
                add("PowerShell", Message::Launch(Launch::Shell));
                add("Runtime", Message::Launch(Launch::Runtime));
                add(
                    "Agent shell",
                    Message::RuntimeOperation(RuntimeOperation::Shell),
                );
                for (id, name) in self.settings.launchers() {
                    add(&name, Message::Launch(Launch::Agent(id)));
                }
                add(
                    "Codex in Runtime",
                    Message::Launch(Launch::Managed("codex")),
                );
                add(
                    "OpenCode in Runtime",
                    Message::Launch(Launch::Managed("opencode")),
                );
                add(
                    "Claude Code in Runtime",
                    Message::Launch(Launch::Managed("claude")),
                );
                add(
                    "Antigravity in Runtime",
                    Message::Launch(Launch::Managed("agy")),
                );
                add(
                    "Configure launchers…",
                    Message::Settings(settings::Action::Page(settings::Page::Launchers)),
                );
                add(
                    "Split Runtime right",
                    Message::RuntimeOperation(RuntimeOperation::Split("right")),
                );
                add(
                    "Split Runtime down",
                    Message::RuntimeOperation(RuntimeOperation::Split("down")),
                );
            }
        }
        let items = column(
            actions
                .into_iter()
                .map(|(label, action)| quiet(label, action).width(Fill).into()),
        )
        .spacing(2)
        .width(230);
        container(items)
            .padding(6)
            .style(|_| surface(0x23252a))
            .into()
    }
}

async fn clean_installers() -> Result<usize, String> {
    let Some(paths) = rfd::AsyncFileDialog::new()
        .set_title("Choose previous Kestrel installers")
        .add_filter("Windows installers", &["exe"])
        .pick_files()
        .await
    else {
        return Ok(0);
    };
    let installers = project_files::inspect_installers(
        paths
            .iter()
            .map(|file| runtime::display_path(file.path()))
            .collect(),
    )?;
    let names = installers
        .iter()
        .map(|installer| installer.name.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let decision = rfd::AsyncMessageDialog::new()
        .set_title("Delete previous installers")
        .set_description(format!(
            "Permanently delete these installer files?\n\n{names}"
        ))
        .set_level(rfd::MessageLevel::Warning)
        .set_buttons(rfd::MessageButtons::YesNo)
        .show()
        .await;
    if decision != rfd::MessageDialogResult::Yes {
        return Ok(0);
    }
    let count = installers.len();
    for installer in installers {
        project_files::delete_installer(installer.path)?;
    }
    Ok(count)
}

async fn discard_dialog(title: &'static str, text: &'static str) -> bool {
    rfd::AsyncMessageDialog::new()
        .set_title(title)
        .set_description(text)
        .set_level(rfd::MessageLevel::Warning)
        .set_buttons(rfd::MessageButtons::YesNo)
        .show()
        .await
        == rfd::MessageDialogResult::Yes
}

fn get_runtime(slot: &mut Option<runtime::Runtime>) -> Result<&runtime::Runtime, String> {
    if slot.is_none() {
        *slot = Some(
            runtime::Runtime::install(RUNTIME, r"Kestrel\Native Preview", false)
                .map_err(|error| error.to_string())?,
        );
    }
    Ok(slot.as_ref().unwrap())
}

fn menu_button(label: &'static str, menu: Menu) -> button::Button<'static, Message> {
    quiet(label, Message::Menu(menu))
}

fn home_action(
    label: &'static str,
    action: Message,
    primary: bool,
) -> button::Button<'static, Message> {
    button(text(label).size(14).center())
        .width(285)
        .height(51)
        .style(move |_, status| {
            let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let (background, border) = match (primary, hover) {
                (true, true) => (0x43496e, 0x777eb2),
                (true, false) => (0x343957, 0x525882),
                (false, true) => (0x2c2e37, 0x535669),
                (false, false) => (0x22242a, 0x383a45),
            };
            button::Style {
                background: Some(color(background).into()),
                border: iced::border::rounded(9).color(color(border)).width(1),
                text_color: color(0xe8e9ef),
                ..Default::default()
            }
        })
        .on_press(action)
}

fn quiet<'a>(label: impl Into<String>, message: Message) -> button::Button<'a, Message> {
    button(text(label.into()).size(13))
        .padding([5, 8])
        .style(button::text)
        .on_press(message)
}

fn color(rgb: u32) -> Color {
    Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

fn surface(rgb: u32) -> container::Style {
    container::Style::default().background(color(rgb))
}

fn theme(_: &App) -> Theme {
    Theme::custom(
        "Kestrel",
        iced::theme::Palette {
            background: color(0x151619),
            text: color(0xd8dfed),
            primary: color(0x727dc9),
            success: color(0x76b894),
            warning: color(0xe0b970),
            danger: color(0xdc727e),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;
    use std::time::Instant;

    #[test]
    fn editor_tabs_keep_unsaved_buffers_and_per_file_history() {
        let directory = tempfile::tempdir().unwrap();
        let first = directory.path().join("first.rs");
        let second = directory.path().join("second.rs");
        fs::write(&first, "fn first() {}\n").unwrap();
        fs::write(&second, "fn second() {}\n").unwrap();
        let mut app = App::default();
        drop(app.update(Message::OpenFile(first.clone())));
        drop(app.update(Message::Edit(text_editor::Action::Edit(text_editor::Edit::Insert('x')), 10)));
        drop(app.update(Message::OpenFile(second)));
        assert_eq!(app.documents.len(), 2);
        assert!(!app.active_file().unwrap().dirty);
        drop(app.update(Message::OpenFile(first)));
        assert!(app.active_file().unwrap().dirty);
        assert!(app.active_file().unwrap().content.text().starts_with('x'));
        app.home = false;
        drop(app.update(Message::Editor(EditorCommand::Undo)));
        assert_eq!(app.active_file().unwrap().content.text(), "fn first() {}\n");
        assert!(!app.active_file().unwrap().dirty);
    }

    #[test]
    fn atomic_agent_edit_reloads_clean_files_and_protects_unsaved_edits() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("agent.rs");
        fs::write(&path, b"fn first() {}\r\n").unwrap();
        let mut document = Document::open(path.clone()).unwrap();
        assert!(document.watcher.is_some());

        runtime::replace_file(&path, b"fn second() {}\r\n").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !document.changed_on_disk() {
            assert!(
                Instant::now() < deadline,
                "Atomic replacement was not reported"
            );
            thread::sleep(Duration::from_millis(20));
        }
        assert!(document.refresh(false).unwrap());
        assert_eq!(document.content.text(), "fn second() {}\r\n");

        document
            .content
            .perform(text_editor::Action::Edit(text_editor::Edit::Insert('x')));
        document.dirty = true;
        let local = document.content.text();
        runtime::replace_file(&path, b"fn third() {}\r\n").unwrap();
        assert!(!document.refresh(false).unwrap());
        assert!(document.conflict);
        assert_eq!(document.content.text(), local);
        assert!(document.save().is_err());
        assert_eq!(fs::read(&path).unwrap(), b"fn third() {}\r\n");
    }
}
