#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agents;
mod changes;
mod chat;
mod diagnostics;
mod editor;
mod file_safety;
mod git;
mod home;
mod icons;
mod palette;
mod preview;
mod process;
mod project;
mod project_files;
mod pty;
mod runtime;
mod settings;

use editor::{Document, EditorCommand};
use iced::widget::{
    button, column, container, image, mouse_area, opaque, pin, row, scrollable, space, stack, text,
    text_editor, text_input,
};
use iced::{Color, Element, Fill, Font, Subscription, Task, Theme, keyboard};
use iced_term::{Terminal, TerminalView, settings::BackendSettings};
use icons::{entry_icon, icon};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const RUNTIME: &[u8] = include_bytes!(env!("KESTREL_EMBEDDED_RUNTIME"));
const LOGO: &[u8] = include_bytes!("../assets/kestrel.png");
const MONO: Font = Font::with_name("Cascadia Mono");

// Function To Configure GPU Acceleration Across Devices - DO NOT CHANGE THIS !.
fn configure_graphics_backend() {
    // Iced's wgpu compositor defaults to `Backends::all()`, which initializes WGL and can
    // crash in `atio6axx.dll` during `ChoosePixelFormat` on AMD OpenGL drivers.
    if cfg!(target_os = "windows")
        && std::env::var_os("WGPU_BACKEND").is_none_or(|value| value.is_empty())
    {
        // SAFETY: Called at the start of `main` before any threads are spawned.
        unsafe {
            std::env::set_var("WGPU_BACKEND", "dx12,vulkan");
        }
    }
}

fn main() -> iced::Result {
    let startup = std::env::args_os().nth(1);
    if startup.as_deref() == Some(std::ffi::OsStr::new("--runtime-smoke")) {
        let result = runtime::smoke(RUNTIME);
        eprintln!("Runtime smoke: {result:?}");
        std::process::exit(if result.is_ok() { 0 } else { 1 });
    }
    configure_graphics_backend();
    eprintln!("kestrel-native: main entered");
    let result = iced::application(
        move || App::boot(startup.clone().map(PathBuf::from)),
        App::update,
        App::view,
    )
    .title("Kestrel")
    .theme(theme)
    .subscription(App::subscription)
    .default_font(Font::with_name("Segoe UI"))
    .font(icons::FONT_BYTES)
    .window(iced::window::Settings {
        size: iced::Size::new(1360.0, 850.0),
        min_size: Some(iced::Size::new(800.0, 530.0)),
        decorations: false,
        icon: iced::window::icon::from_file_data(LOGO, None).ok(),
        exit_on_close_request: false,
        ..Default::default()
    })
    .run();
    eprintln!("kestrel-native: exited {result:?}");
    result
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Layout {
    Group,
    Editor,
    Terminal,
    Agents,
    #[default]
    Split,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum SidebarPage {
    Chat,
    #[default]
    Files,
    Git,
    Runtime,
    Changes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Menu {
    File,
    Edit,
    View,
    Help,
    Launch,
    Agents,
    Explorer,
    RuntimeTab,
    EditorFiles,
    EditorPath,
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
    Shell(Option<String>),
    Split(&'static str),
    Focus(String),
    Rename(String, String),
    Close(String),
}

#[derive(Debug, Clone, Copy)]
enum WindowAction {
    Drag,
    Scale(f32),
    Minimize,
    Maximize,
    Close,
    Resize(iced::window::Direction),
}

#[derive(Debug, Clone, Copy)]
enum ResizeTarget {
    Sidebar,
    Split { vertical: bool, span: f32 },
    Drawer { span: f32 },
    Compare { span: f32 },
    Settings,
}

#[derive(Debug, Clone)]
enum Message {
    Chat(chat::Action),
    MascotTick(Instant),
    BeginResize(ResizeTarget),
    PointerMoved(iced::Point),
    EndResize,
    PointerReleased,
    BeginEntryDrag(PathBuf, bool),
    EntryHover(PathBuf, bool, DropZone),
    EntryLeave(PathBuf),
    ExplorerHovered(bool),
    DeleteExplorerSelection,
    TerminalScroll(u64, i32),
    ScanAgents,
    AgentsDetected(agents::Discovery),
    InstallAgent(String),
    InstallAgentConfirmed(String, bool),
    AgentInstalled(String, Result<(), String>),
    DebugStop(usize),
    SendDebug,
    HotReload,
    EditorHovered(bool),
    EditorPan(iced::mouse::ScrollDelta),
    SidebarPage(SidebarPage),
    RevealFolder(PathBuf),
    GitStatus(u64, Result<git::Status, String>),
    RefreshGit,
    ResizeWindow(iced::window::Id, iced::Size, Option<iced::Size>, f32),
    EditorTerminal,
    Navigate(i32),
    ChangesLoaded(u64, bool, Result<changes::Report, String>),
    RefreshChanges,
    ReviewChange(PathBuf),
    UndoChanges(Option<PathBuf>),
    UndoChangesConfirmed(u64, Vec<changes::Change>, bool),
    WindowAction(WindowAction),
    WindowControlsHovered(bool),
    WindowCommand(iced::window::Id, WindowAction),
    WindowResized(iced::window::Id, iced::Size),
    WindowMaximized(bool),
    Menu(Menu),
    DismissMenu,
    Settings(settings::Action),
    RuntimeOperation(RuntimeOperation),
    RuntimeTabMenu(String),
    RuntimeRename(String),
    RuntimeRenameEdit(String),
    RuntimeRenameSave,
    RuntimeRenameCancel,
    RuntimeClose(String),
    RuntimeCloseConfirmed(PathBuf, String, bool),
    RuntimePoll,
    RuntimeRefresh,
    RuntimeStatus(PathBuf, Option<runtime::RuntimeInventory>),
    ToggleRuntime,
    RuntimeConfig,
    SendSelection,
    WebLink(&'static str),
    Shortcuts,
    EntryMenu(PathBuf),
    RenameEntry,
    ChooseMoveFolder,
    MoveEntryTo(PathBuf, PathBuf, PathBuf),
    CopyRelativePath(PathBuf),
    RevealInExplorer(PathBuf),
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
    RefreshFiles,
    CollapseFolders,
    NewEntry(bool),
    EntryName(String),
    CreateEntry,
    CancelEntry,
    DeleteEntry,
    DeleteConfirmed(PathBuf, PathBuf, bool),
    OpenFile(PathBuf),
    EditorFocus,
    CopyFilePath(PathBuf),
    PreviewPage(bool),
    RefreshPreview,
    SvgSource,
    SvgImage,
    TogglePreviewEncoding,
    CloseFile(PathBuf),
    FileClosed(PathBuf, bool),
    Edit(text_editor::Action, usize),
    Editor(EditorCommand),
    Paste(PathBuf, Option<String>),
    FindText(String),
    GoTo(usize, usize),
    Problems,
    LintFile,
    LintConfirmed(PathBuf, PathBuf, String, bool),
    FileRead(PathBuf, u64, u64, Option<String>, Result<String, String>),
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
    RestartTerminal(u64),
    CloseTerminal(u64),
    ManagedFinished(PathBuf, Result<(), String>),
    Notice(&'static str),
    /// Inject a debug payload via bracketed-paste into the terminal with the
    /// given session id, after the agent has had time to start.
    Escape,
}

struct Session {
    id: u64,
    title: String,
    terminal: Terminal,
    runtime: bool,
    agent: Option<String>,
    ended: bool,
    exit_code: Option<i32>,
    launch: Launch,
}

const EXPLORER_ROW_HEIGHT: f32 = 26.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DropZone {
    Above,
    Into,
    Below,
}

struct EntryDrag {
    source: PathBuf,
    origin: iced::Point,
    moved: bool,
    target: Option<(PathBuf, bool, DropZone)>,
}

impl EntryDrag {
    fn destination(&self) -> Option<&Path> {
        let (target, _, zone) = self.target.as_ref()?;
        let folder = match zone {
            DropZone::Into => target.as_path(),
            DropZone::Above | DropZone::Below => target.parent()?,
        };
        (self.moved && self.source.parent() != Some(folder) && !folder.starts_with(&self.source))
            .then_some(folder)
    }
}

struct App {
    project: Option<PathBuf>,
    tree: project::Tree,
    recents: Vec<PathBuf>,
    follow: bool,
    recent_changes: VecDeque<PathBuf>,
    files_open: bool,
    new_entry: Option<(bool, PathBuf, String)>,
    rename_entry: Option<(PathBuf, String)>,
    entry_drag: Option<EntryDrag>,
    explorer_hovered: bool,
    documents: Vec<Document>,
    active_document: Option<PathBuf>,
    runtime: Option<runtime::Runtime>,
    terminals: Vec<Session>,
    active: Option<u64>,
    next_id: u64,
    home: bool,
    mascot: home::Mascot,
    sidebar: bool,
    chat: chat::State,
    sidebar_page: SidebarPage,
    git_status: Option<Result<git::Status, String>>,
    git_polling: bool,
    git_due: Instant,
    maximized: bool,
    window_controls_hovered: bool,
    editor_hovered: bool,
    window_size: iced::Size,
    sidebar_width: f32,
    split_fraction: f32,
    stack_fraction: f32,
    drawer_fraction: f32,
    compare_fraction: f32,
    settings_size: iced::Size,
    pointer: iced::Point,
    resizing: Option<(ResizeTarget, iced::Point, iced::Size)>,
    layout: Layout,
    menu: Option<Menu>,
    menu_origin: iced::Point,
    notice: String,
    logo: image::Handle,
    wordmark: image::Handle,
    clone_form: Option<CloneForm>,
    cloning: bool,
    settings: settings::Settings,
    find: Option<String>,
    compare: bool,
    inventory: Option<runtime::RuntimeInventory>,
    runtime_menu_tab: Option<String>,
    runtime_rename: Option<(String, String)>,
    polling_runtime: bool,
    runtime_open: bool,
    shortcuts: bool,
    show_problems: bool,
    agent_paths: HashMap<String, Option<PathBuf>>,
    discovered_agents: Vec<agents::DetectedAgent>,
    scanning_agents: bool,
    installing_agent: Option<String>,
    editor_terminal: bool,
    editor_focus: bool,
    history: Vec<PathBuf>,
    history_index: Option<usize>,
    navigating: bool,
    change_generation: u64,
    change_baseline: Option<changes::Snapshot>,
    change_snapshot: Option<changes::Snapshot>,
    changes: Vec<changes::Change>,
    change_selection: Option<PathBuf>,
    change_polling: bool,
    change_due: Instant,
    change_recheck: Instant,
    change_invalidated: BTreeSet<PathBuf>,
    change_error: Option<String>,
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
            rename_entry: None,
            entry_drag: None,
            explorer_hovered: false,
            documents: Vec::new(),
            active_document: None,
            runtime: None,
            terminals: Vec::new(),
            active: None,
            next_id: 0,
            home: true,
            mascot: home::Mascot::default(),
            sidebar: true,
            chat: chat::State::default(),
            sidebar_page: SidebarPage::Files,
            git_status: None,
            git_polling: false,
            git_due: Instant::now(),
            maximized: false,
            window_controls_hovered: false,
            editor_hovered: false,
            window_size: iced::Size::new(1360., 850.),
            sidebar_width: 240.,
            split_fraction: 0.58,
            stack_fraction: 0.6,
            drawer_fraction: 0.6,
            compare_fraction: 0.5,
            settings_size: iced::Size::new(690., 540.),
            pointer: iced::Point::ORIGIN,
            resizing: None,
            layout: Layout::Split,
            menu: None,
            menu_origin: iced::Point::ORIGIN,
            notice: String::new(),
            logo: image::Handle::from_bytes(LOGO),
            wordmark: image::Handle::from_bytes(
                include_bytes!("../assets/kestrel-wordmark.png").as_slice(),
            ),
            clone_form: None,
            cloning: false,
            settings: settings::Settings::default(),
            find: None,
            compare: false,
            inventory: None,
            runtime_menu_tab: None,
            runtime_rename: None,
            polling_runtime: false,
            runtime_open: true,
            shortcuts: false,
            show_problems: false,
            agent_paths: HashMap::new(),
            discovered_agents: Vec::new(),
            scanning_agents: false,
            installing_agent: None,
            editor_terminal: false,
            editor_focus: false,
            history: Vec::new(),
            history_index: None,
            navigating: false,
            change_generation: 0,
            change_baseline: None,
            change_snapshot: None,
            changes: Vec::new(),
            change_selection: None,
            change_polling: false,
            change_due: Instant::now(),
            change_recheck: Instant::now(),
            change_invalidated: BTreeSet::new(),
            change_error: None,
        }
    }
}

impl App {
    fn boot(startup: Option<PathBuf>) -> (Self, Task<Message>) {
        let mut app = Self::default();
        let detect = app.update(Message::ScanAgents);
        let open = startup.map_or_else(Task::none, |path| {
            match fs::canonicalize(&path).map(|path| PathBuf::from(runtime::display_path(&path))) {
                Ok(path) if path.is_dir() => app.update(Message::Project(Some(path))),
                Ok(path) if path.is_file() => {
                    let project = app.update(Message::Project(path.parent().map(PathBuf::from)));
                    if app.project.is_some() {
                        Task::batch([project, app.update(Message::OpenFile(path))])
                    } else {
                        project
                    }
                }
                Ok(_) => app.update(Message::Notice("Choose a file or folder.")),
                Err(error) => {
                    app.notice = format!("Cannot open {}: {error}", path.display());
                    Task::none()
                }
            }
        });
        (app, Task::batch([detect, open]))
    }

    fn active_file(&self) -> Option<&Document> {
        let path = self.active_document.as_ref()?;
        self.documents.iter().find(|file| &file.path == path)
    }

    fn active_file_mut(&mut self) -> Option<&mut Document> {
        let path = self.active_document.as_ref()?;
        self.documents
            .iter_mut()
            .find(|file| &file.path == path && file.preview.is_none())
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subscriptions: Vec<_> = self
            .terminals
            .iter()
            .filter(|session| !session.ended)
            .map(|session| session.terminal.subscription().map(Message::Terminal))
            .collect();
        subscriptions.push(iced::time::every(Duration::from_secs(30)).map(|_| Message::ScanAgents));
        subscriptions.push(iced::window::close_requests().map(Message::WindowClose));
        subscriptions
            .push(iced::window::resize_events().map(|(id, size)| Message::WindowResized(id, size)));
        subscriptions.push(iced::event::listen_with(|event, status, _| {
            use keyboard::key::Named;
            match &event {
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                    return Some(Message::PointerMoved(*position));
                }
                iced::Event::Mouse(iced::mouse::Event::WheelScrolled { delta }) => {
                    return Some(Message::EditorPan(*delta));
                }
                iced::Event::Window(iced::window::Event::Unfocused) => {
                    return Some(Message::EndResize);
                }
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )) => return Some(Message::PointerReleased),
                _ => {}
            }
            if let iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event
            {
                return match key.as_ref() {
                    keyboard::Key::Named(Named::Delete)
                        if modifiers.shift() && status == iced::event::Status::Ignored =>
                    {
                        Some(Message::DeleteExplorerSelection)
                    }
                    keyboard::Key::Named(Named::F5) if modifiers.control() => {
                        Some(Message::HotReload)
                    }
                    keyboard::Key::Named(Named::F9) => Some(Message::DebugStop(usize::MAX)),

                    keyboard::Key::Character("+" | "=") if modifiers.control() => {
                        Some(Message::WindowAction(WindowAction::Scale(1.1)))
                    }
                    keyboard::Key::Character("-" | "_") if modifiers.control() => {
                        Some(Message::WindowAction(WindowAction::Scale(1.0 / 1.1)))
                    }
                    keyboard::Key::Character("5") if modifiers.control() => {
                        Some(Message::Layout(Layout::Group))
                    }
                    keyboard::Key::Character("`") if modifiers.control() => {
                        Some(Message::EditorTerminal)
                    }
                    keyboard::Key::Named(Named::ArrowLeft) if modifiers.alt() => {
                        Some(Message::Navigate(-1))
                    }
                    keyboard::Key::Named(Named::ArrowRight) if modifiers.alt() => {
                        Some(Message::Navigate(1))
                    }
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
        if self.home && self.settings.page.is_none() {
            subscriptions
                .push(iced::time::every(Duration::from_millis(16)).map(Message::MascotTick));
        }
        Subscription::batch(subscriptions)
    }

    fn update(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::Chat(action) => return self.update_chat(action),
            Message::MascotTick(now) => self.mascot.advance(now),
            Message::BeginResize(target) => {
                let start = match target {
                    ResizeTarget::Sidebar => iced::Size::new(self.sidebar_width, 0.),
                    ResizeTarget::Split { vertical, .. } => iced::Size::new(
                        if vertical {
                            self.stack_fraction
                        } else {
                            self.split_fraction
                        },
                        0.,
                    ),
                    ResizeTarget::Drawer { .. } => iced::Size::new(self.drawer_fraction, 0.),
                    ResizeTarget::Compare { .. } => iced::Size::new(self.compare_fraction, 0.),
                    ResizeTarget::Settings => iced::Size::new(
                        self.settings_size
                            .width
                            .min((self.window_size.width - 32.).max(400.)),
                        self.settings_size
                            .height
                            .min((self.window_size.height - 32.).max(260.)),
                    ),
                };
                self.resizing = Some((target, self.pointer, start));
            }
            Message::PointerMoved(point) => {
                self.pointer = point;
                if let Some(drag) = &mut self.entry_drag {
                    let distance = point - drag.origin;
                    drag.moved |= distance.x.abs().max(distance.y.abs()) >= 6.;
                }
                if let Some((target, origin, start)) = self.resizing {
                    let delta = point - origin;
                    match target {
                        ResizeTarget::Sidebar => {
                            let (min, max) = if self.sidebar_page == SidebarPage::Chat {
                                (280., 800.)
                            } else {
                                (180., 500.)
                            };
                            self.sidebar_width = (start.width + delta.x)
                                .clamp(min, (self.window_size.width - 348.).clamp(min, max))
                        }
                        ResizeTarget::Split { vertical, span } => {
                            let value = resize_fraction(
                                start.width,
                                if vertical { delta.y } else { delta.x },
                                span,
                            );
                            if vertical {
                                self.stack_fraction = value
                            } else {
                                self.split_fraction = value
                            }
                        }
                        ResizeTarget::Drawer { span } => {
                            self.drawer_fraction = resize_fraction(start.width, delta.y, span)
                        }
                        ResizeTarget::Compare { span } => {
                            self.compare_fraction = resize_fraction(start.width, delta.x, span)
                        }
                        ResizeTarget::Settings => {
                            self.settings_size = iced::Size::new(
                                (start.width + delta.x * 2.)
                                    .clamp(400., (self.window_size.width - 32.).max(400.)),
                                (start.height + delta.y * 2.)
                                    .clamp(260., (self.window_size.height - 32.).max(260.)),
                            )
                        }
                    }
                }
            }
            Message::EndResize => {
                self.resizing = None;
                self.entry_drag = None;
            }
            Message::BeginEntryDrag(path, directory) => {
                self.tree.selected = Some(path.clone());
                self.entry_drag = Some(EntryDrag {
                    source: path.clone(),
                    origin: self.pointer,
                    moved: false,
                    target: Some((path, directory, DropZone::Into)),
                });
            }
            Message::EntryHover(path, directory, zone) => {
                if let Some(drag) = &mut self.entry_drag {
                    drag.target = Some((path, directory, zone));
                }
            }
            Message::EntryLeave(path) => {
                if let Some(drag) = &mut self.entry_drag
                    && drag
                        .target
                        .as_ref()
                        .is_some_and(|(target, _, _)| *target == path)
                {
                    drag.target = None;
                }
            }
            Message::PointerReleased => {
                self.resizing = None;
                if let Some(drag) = self.entry_drag.take() {
                    if let Some(folder) = drag.destination()
                        && let Some(root) = self.project.clone()
                    {
                        let folder = folder.to_owned();
                        return self.update(Message::MoveEntryTo(root, drag.source, folder));
                    }
                    if !drag.moved
                        && let Some((target, directory, _)) = drag.target
                        && target == drag.source
                    {
                        return self.update(if directory {
                            Message::Browse(target)
                        } else {
                            Message::OpenFile(target)
                        });
                    }
                }
            }
            Message::ExplorerHovered(hovered) => self.explorer_hovered = hovered,
            Message::DeleteExplorerSelection => {
                if self.explorer_hovered
                    && self.sidebar
                    && self.sidebar_page == SidebarPage::Files
                    && !self.home
                    && !self.editor_focus
                    && self.settings.page.is_none()
                    && self.rename_entry.is_none()
                    && self.new_entry.is_none()
                    && matches!(self.menu, None | Some(Menu::Explorer))
                {
                    return self.update(Message::DeleteEntry);
                }
            }
            Message::TerminalScroll(id, offset) => {
                if let Some(session) = self.terminals.iter_mut().find(|s| s.id == id) {
                    let (_, current) = session.terminal.scrollback();
                    let delta = offset.saturating_sub(current.min(i32::MAX as usize) as i32);
                    session.terminal.handle(iced_term::Command::ProxyToBackend(
                        iced_term::BackendCommand::Scroll(delta),
                    ));
                }
            }
            Message::RuntimeRefresh => {
                return Task::batch([
                    self.update(Message::ScanAgents),
                    self.update(Message::RuntimePoll),
                ]);
            }
            Message::ScanAgents => {
                if self.scanning_agents {
                    return Task::none();
                }
                self.scanning_agents = true;
                let candidates = self.settings.discovery();
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || agents::discover(candidates))
                            .await
                            .unwrap_or_default()
                    },
                    Message::AgentsDetected,
                );
            }
            Message::AgentsDetected(discovery) => {
                self.scanning_agents = false;
                self.agent_paths = discovery.paths;
                self.discovered_agents = discovery.found;
                self.refresh_team();
            }
            Message::InstallAgent(id) => {
                if self.installing_agent.is_some() {
                    self.notice = "An agent installation is already running".into();
                    return Task::none();
                }
                if !self.settings.can_install(&id) {
                    self.notice = "Set this launcher's executable in Agent settings".into();
                    return Task::none();
                }
                let Some((package, source)) = agents::installation(&id) else {
                    return Task::none();
                };
                let selected = id.clone();
                return Task::perform(
                    async move {
                        let answer=rfd::AsyncMessageDialog::new().set_title("Install AI agent")
                        .set_description(format!("{selected} is not available. Install it on this computer?\n\nInstaller: {package}\nOfficial source: {source}\n\nThis downloads software and changes your local agent installation. For Codex or Gemini, this also installs Node.js LTS through WinGet (OpenJS.NodeJS.LTS) if npm is missing. Authentication stays in the agent's own terminal. No code is sent by installing."))
                        .set_buttons(rfd::MessageButtons::YesNo).show().await==rfd::MessageDialogResult::Yes;
                        (selected, answer)
                    },
                    |(id, yes)| Message::InstallAgentConfirmed(id, yes),
                );
            }
            Message::InstallAgentConfirmed(id, true) => {
                if self.installing_agent.is_some() || !self.settings.can_install(&id) {
                    return Task::none();
                }
                self.installing_agent = Some(id.clone());
                let target = id.clone();
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || agents::install(&target))
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    move |result| Message::AgentInstalled(id.clone(), result),
                );
            }
            Message::InstallAgentConfirmed(_, false) => {}
            Message::AgentInstalled(id, result) => {
                self.installing_agent = None;
                self.notice = match result {
                    Ok(()) => format!("{id} installed · checking availability"),
                    Err(e) => e,
                };
                return self.update(Message::ScanAgents);
            }
            Message::DebugStop(line) => {
                if let Some(file) = self.active_file_mut() {
                    let line = if line == usize::MAX {
                        file.content.cursor().position.line
                    } else {
                        line.min(file.content.line_count().saturating_sub(1))
                    };
                    file.debug_stop = if file.debug_stop == Some(line) {
                        None
                    } else {
                        Some(line)
                    };
                }
            }
            Message::SendDebug => {
                let Some(file) = self.active_file() else {
                    return Task::none();
                };
                let payload = match file.debug_text() {
                    Ok(text) => text,
                    Err(error) => {
                        self.notice = error.into();
                        return Task::none();
                    }
                };
                return self.paste_into_terminal(&payload, "Debug code");
            }
            Message::HotReload => {
                if self
                    .active_file()
                    .is_some_and(|file| file.preview.is_some())
                {
                    return self.update(Message::RefreshPreview);
                }
                if let Some(file) = self.active_file_mut()
                    && let Err(e) = file.save()
                {
                    self.notice = e;
                    return Task::none();
                }
                self.change_due = Instant::now();
                self.notice="Saved · reloading editor and diagnostics; the project's dev server handles app hot reload".into();
                return self.update(Message::Reload);
            }
            Message::EditorTerminal => {
                self.editor_terminal = !self.editor_terminal;
                if self.editor_terminal && self.terminals.is_empty() && self.project.is_some() {
                    return self.update(Message::Launch(Launch::Shell));
                }
            }
            Message::Navigate(delta) => {
                if let Some(current) = self.history_index {
                    let next = current as i32 + delta;
                    if next >= 0 && (next as usize) < self.history.len() {
                        self.history_index = Some(next as usize);
                        self.navigating = true;
                        let task =
                            self.update(Message::OpenFile(self.history[next as usize].clone()));
                        self.navigating = false;
                        return task;
                    }
                }
            }
            Message::ResizeWindow(id, size, monitor, factor) => {
                let monitor = monitor.unwrap_or(iced::Size::new(1920., 1080.));
                let target = iced::Size::new(
                    (size.width * factor).clamp(800., monitor.width.max(800.)),
                    (size.height * factor).clamp(530., monitor.height.max(530.)),
                );
                return iced::window::maximize(id, false).chain(iced::window::resize(id, target));
            }
            Message::ChangesLoaded(generation, initial, result) => {
                if generation == self.change_generation {
                    self.change_polling = false;
                    self.change_due = Instant::now() + Duration::from_millis(650);
                    match result {
                        Ok(report) => {
                            if initial {
                                self.change_baseline = Some(report.snapshot.clone());
                            }
                            let limited = report.snapshot.1
                                || self
                                    .change_baseline
                                    .as_ref()
                                    .is_some_and(|snapshot| snapshot.1);
                            self.change_snapshot = Some(report.snapshot);
                            self.changes = report.changes;
                            if self.change_selection.as_ref().is_none_or(|path| {
                                !self.changes.iter().any(|change| &change.path == path)
                            }) {
                                self.change_selection =
                                    self.changes.first().map(|change| change.path.clone());
                            }
                            self.change_error = limited.then(|| "Some files exceed the snapshot limits. Their file status is available, but line diffs and undo may be unavailable.".into());
                        }
                        Err(error) => {
                            self.change_error = Some(error);
                            self.change_recheck = Instant::now();
                        }
                    }
                }
            }
            Message::RefreshChanges => {
                self.change_due = Instant::now();
                self.change_recheck = Instant::now();
                return self.update(Message::Tick);
            }
            Message::ReviewChange(path) => {
                self.editor_focus = false;
                self.change_selection = Some(path);
                self.layout = Layout::Group;
                self.home = false;
            }
            Message::UndoChanges(path) => {
                let selected: Vec<_> = self
                    .changes
                    .iter()
                    .filter(|change| change.can_undo())
                    .filter(|c| path.as_ref().is_none_or(|p| p == &c.path))
                    .cloned()
                    .collect();
                if selected.is_empty() {
                    return Task::none();
                }
                let generation = self.change_generation;
                let names = selected
                    .iter()
                    .map(|c| c.path.display().to_string())
                    .collect::<Vec<_>>()
                    .join("\n");
                return Task::perform(
                    async move {
                        let confirmed=rfd::AsyncMessageDialog::new().set_title("Undo project changes")
                        .set_description(format!("Restore these files to their contents when this project was opened? Files changed again or with unsaved edits will be skipped.\n\n{names}"))
                        .set_buttons(rfd::MessageButtons::YesNo).show().await==rfd::MessageDialogResult::Yes;
                        (selected, confirmed)
                    },
                    move |(selected, confirmed)| {
                        Message::UndoChangesConfirmed(generation, selected, confirmed)
                    },
                );
            }
            Message::UndoChangesConfirmed(generation, selected, true)
                if generation == self.change_generation =>
            {
                if let Some(root) = &self.project {
                    let mut restored = 0;
                    let mut errors = Vec::new();
                    for change in selected {
                        if self
                            .documents
                            .iter()
                            .any(|d| d.path == root.join(&change.path) && d.dirty)
                        {
                            errors.push(format!("{} has unsaved edits", change.path.display()));
                            continue;
                        }
                        match changes::undo(root, &change) {
                            Ok(()) => restored += 1,
                            Err(e) => errors.push(e),
                        }
                    }
                    self.notice = format!("Restored {restored} files. {}", errors.join("; "));
                    self.change_due = Instant::now();
                    self.change_recheck = Instant::now();
                }
            }
            Message::UndoChangesConfirmed(..) => {}
            Message::RevealFolder(path) => {
                self.menu = None;
                if let Some(root) = &self.project
                    && path.starts_with(root)
                    && path.is_dir()
                {
                    let folders: Vec<_> = path
                        .ancestors()
                        .take_while(|p| p.starts_with(root))
                        .map(|p| p.to_owned())
                        .collect();
                    for folder in folders.into_iter().rev() {
                        if let Err(error) = self.tree.refresh(&folder) {
                            self.notice = error;
                            break;
                        }
                    }
                    self.tree.selected = Some(path);
                    self.editor_focus = false;
                    self.sidebar = true;
                    self.leave_chat();
                    self.sidebar_page = SidebarPage::Files;
                }
            }
            Message::SidebarPage(page) => {
                if page == SidebarPage::Chat {
                    self.editor_focus = false;
                    self.menu = None;
                    self.clone_form = None;
                    if self.sidebar_page != page {
                        self.chat.files_width = Some(self.sidebar_width);
                        self.sidebar_width = self
                            .chat
                            .width
                            .min((self.window_size.width - 348.).max(280.));
                    }
                } else if self.project.is_none() {
                    return Task::none();
                }
                if page != SidebarPage::Chat {
                    self.leave_chat();
                }
                self.sidebar = true;
                self.home = false;
                self.sidebar_page = page;
                if page == SidebarPage::Chat {
                    return self.update_chat(chat::Action::Open);
                }
                if page == SidebarPage::Git {
                    self.git_due = Instant::now();
                    return self.update(Message::Tick);
                }
                if page == SidebarPage::Runtime {
                    self.runtime_open = true;
                    return Task::batch([
                        self.update(Message::RuntimePoll),
                        self.update(Message::ScanAgents),
                    ]);
                }
            }
            Message::GitStatus(generation, result) => {
                if generation == self.change_generation {
                    self.git_status = Some(result);
                    self.git_polling = false;
                    self.git_due = Instant::now() + Duration::from_secs(2);
                }
            }
            Message::RefreshGit => {
                self.git_due = Instant::now();
                return self.update(Message::Tick);
            }
            Message::Menu(menu) => {
                self.menu = (self.menu != Some(menu)).then_some(menu);
                self.menu_origin = self.pointer;
                if self.menu == Some(Menu::Agents) {
                    return self.update(Message::ScanAgents);
                }
            }
            Message::DismissMenu => self.menu = None,
            Message::Settings(action) => {
                self.menu = None;
                let rescan = matches!(
                    action,
                    settings::Action::SaveLauncher | settings::Action::RemoveLauncher
                );
                let task = self.settings.update(action);
                return if rescan {
                    Task::batch([task, self.update(Message::ScanAgents)])
                } else {
                    task
                };
            }
            Message::RuntimeOperation(operation) => return self.runtime_action(operation),
            Message::RuntimeTabMenu(tab_id) => {
                if self.runtime_tab(&tab_id).is_some() {
                    self.menu_origin = self.pointer;
                    self.runtime_menu_tab = Some(tab_id);
                    self.menu = Some(Menu::RuntimeTab);
                }
            }
            Message::RuntimeRename(tab_id) => {
                self.menu = None;
                if let Some(label) = self.runtime_tab(&tab_id).map(|tab| tab.label.clone()) {
                    self.runtime_rename = Some((tab_id, label));
                    return iced::widget::operation::focus("runtime-rename");
                }
            }
            Message::RuntimeRenameEdit(label) => {
                if let Some((_, draft)) = &mut self.runtime_rename {
                    *draft = label;
                }
            }
            Message::RuntimeRenameSave => {
                if self.runtime_rename.as_ref().is_some_and(|(_, label)| {
                    !label.trim().is_empty() && !label.chars().any(char::is_control)
                }) && let Some((tab, label)) = self.runtime_rename.take()
                {
                    return self.runtime_action(RuntimeOperation::Rename(tab, label));
                }
            }
            Message::RuntimeRenameCancel => self.runtime_rename = None,
            Message::RuntimeClose(tab_id) => {
                self.menu = None;
                if let (Some(project), Some(tab)) =
                    (self.project.clone(), self.runtime_tab(&tab_id))
                {
                    let label = tab.label.clone();
                    return Task::perform(
                        async move {
                            let decision = rfd::AsyncMessageDialog::new()
                                .set_title("Close Runtime tab")
                                .set_description(format!(
                                    "Close “{label}” and stop the processes in its panes?"
                                ))
                                .set_buttons(rfd::MessageButtons::YesNo)
                                .set_level(rfd::MessageLevel::Warning)
                                .show()
                                .await;
                            (project, tab_id, decision == rfd::MessageDialogResult::Yes)
                        },
                        |(project, tab, confirmed)| {
                            Message::RuntimeCloseConfirmed(project, tab, confirmed)
                        },
                    );
                }
            }
            Message::RuntimeCloseConfirmed(project, tab_id, confirmed) => {
                if confirmed && self.project.as_ref() == Some(&project) {
                    return self.runtime_action(RuntimeOperation::Close(tab_id));
                }
            }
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
            Message::EntryMenu(path) => {
                self.tree.selected = Some(path);
                self.menu_origin = self.pointer;
                self.menu = Some(Menu::Explorer);
            }
            Message::RenameEntry => {
                self.menu = None;
                if let Some(path) = &self.tree.selected
                    && let Some(name) = path.file_name()
                {
                    self.new_entry = None;
                    self.rename_entry = Some((path.clone(), name.to_string_lossy().into_owned()));
                    return iced::widget::operation::focus("project-entry")
                        .chain(iced::widget::operation::select_all("project-entry"));
                }
            }
            Message::ChooseMoveFolder => {
                self.menu = None;
                if let (Some(root), Some(source)) =
                    (self.project.clone(), self.tree.selected.clone())
                {
                    return Task::perform(
                        async move {
                            let folder = rfd::AsyncFileDialog::new()
                                .set_directory(&root)
                                .pick_folder()
                                .await;
                            folder.map(|folder| (root, source, folder.path().to_owned()))
                        },
                        |choice| match choice {
                            Some((root, source, folder)) => {
                                Message::MoveEntryTo(root, source, folder)
                            }
                            None => Message::DismissMenu,
                        },
                    );
                }
            }
            Message::MoveEntryTo(root, source, folder) => {
                if self.project.as_ref() == Some(&root)
                    && let Some(name) = source.file_name()
                {
                    self.relocate_entry(&source, &folder.join(name));
                }
            }
            Message::CopyRelativePath(path) => {
                self.menu = None;
                if let Some(relative) = self
                    .project
                    .as_ref()
                    .and_then(|root| path.strip_prefix(root).ok())
                {
                    return iced::clipboard::write(relative.to_string_lossy().into_owned());
                }
            }
            Message::RevealInExplorer(path) => {
                use std::os::windows::process::CommandExt;
                self.menu = None;
                let windows =
                    std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
                if let Err(error) =
                    std::process::Command::new(PathBuf::from(windows).join("explorer.exe"))
                        .raw_arg(format!("/select,\"{}\"", path.display()))
                        .creation_flags(runtime::NO_WINDOW)
                        .spawn()
                {
                    self.notice = error.to_string();
                }
            }
            Message::RuntimePoll => {
                if !self.polling_runtime
                    && let (Some(runtime), Some(project)) = (&self.runtime, self.project.clone())
                {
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
            Message::RuntimeStatus(project, inventory) => {
                if self.project.as_ref() == Some(&project) {
                    self.polling_runtime = false;
                    self.inventory = inventory;
                }
            }
            Message::Layout(layout) => {
                self.editor_focus = false;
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
            Message::Sidebar if self.project.is_none() && !self.home => {
                return self.update(Message::Home);
            }
            Message::Sidebar => {
                self.sidebar = !self.sidebar;
                self.menu = None;
            }
            Message::Home => {
                self.editor_focus = false;
                self.home = true;
                self.menu = None;
                self.clone_form = None;
                self.notice.clear();
            }
            Message::Escape => {
                if self.editor_focus
                    && self.menu.is_none()
                    && self.find.is_none()
                    && self.settings.page.is_none()
                    && !self.compare
                    && !self.shortcuts
                {
                    self.editor_focus = false;
                }
                self.menu = None;
                self.runtime_rename = None;
                self.settings.page = None;
                self.clone_form = None;
                self.find = None;
                self.compare = false;
                self.new_entry = None;
                self.rename_entry = None;
                self.entry_drag = None;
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
            Message::WindowControlsHovered(hovered) => self.window_controls_hovered = hovered,
            Message::WindowAction(action) => {
                return iced::window::latest()
                    .and_then(move |id| Task::done(Message::WindowCommand(id, action)));
            }
            Message::WindowCommand(id, action) => {
                return match action {
                    WindowAction::Drag => iced::window::drag(id),
                    WindowAction::Scale(factor) => iced::window::size(id).then(move |size| {
                        iced::window::monitor_size(id)
                            .map(move |monitor| Message::ResizeWindow(id, size, monitor, factor))
                    }),
                    WindowAction::Minimize => iced::window::minimize(id, true),
                    WindowAction::Maximize => iced::window::toggle_maximize(id),
                    WindowAction::Close => self.update(Message::WindowClose(id)),
                    WindowAction::Resize(direction) => iced::window::drag_resize(id, direction),
                };
            }
            Message::WindowResized(id, size) => {
                self.window_size = size;
                let min = if self.sidebar_page == SidebarPage::Chat {
                    280.
                } else {
                    180.
                };
                self.sidebar_width = self.sidebar_width.min((size.width - 348.).max(min));
                return iced::window::is_maximized(id).map(Message::WindowMaximized);
            }
            Message::WindowMaximized(value) => self.maximized = value,
            Message::WindowClose(id) => {
                if self.chat.has_drafts() || self.documents.iter().any(|file| file.dirty) {
                    return Task::perform(
                        discard_dialog(
                            "Close Kestrel",
                            "Discard unsaved edits and chat drafts and close Kestrel?",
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
                    self.chat.reset_sessions();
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
                    if self.chat.has_drafts() || self.documents.iter().any(|file| file.dirty) {
                        return Task::perform(
                            discard_dialog(
                                "Switch project",
                                "Discard unsaved edits and chat drafts and switch projects?",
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
                    self.leave_chat();
                    self.chat.reset_sessions();
                    self.terminals.clear();
                    self.active = None;
                    self.inventory = None;
                    self.runtime_menu_tab = None;
                    self.runtime_rename = None;
                    self.polling_runtime = false;
                    self.documents.clear();
                    self.active_document = None;
                    self.layout = Layout::Split;
                    self.tree = tree;
                    self.recent_changes.clear();
                    self.history.clear();
                    self.history_index = None;
                    self.sidebar_page = SidebarPage::Files;
                    self.git_status = None;
                    self.git_polling = false;
                    self.git_due = Instant::now();
                    self.change_generation += 1;
                    self.change_baseline = None;
                    self.change_snapshot = None;
                    self.changes.clear();
                    self.change_selection = None;
                    self.change_polling = false;
                    self.change_due = Instant::now();
                    self.change_recheck = Instant::now();
                    self.change_invalidated.clear();
                    self.change_error = None;
                    self.editor_terminal = false;
                    self.editor_focus = false;
                    project::remember(&mut self.recents, &path);
                    self.new_entry = None;
                    self.rename_entry = None;
                    self.entry_drag = None;
                    self.project = Some(path);
                }
                self.home = false;
                self.notice.clear();
                return Task::batch([
                    self.update(Message::Tick),
                    self.update(Message::Launch(Launch::Runtime)),
                ]);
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
            Message::RefreshFiles => {
                if let Some(root) = &self.project
                    && let Err(error) = self.tree.refresh(root)
                {
                    self.notice = error;
                }
            }
            Message::CollapseFolders => {
                self.menu = None;
                if let Some(root) = &self.project {
                    self.tree.collapse_folders(root);
                }
            }
            Message::ToggleFiles => self.files_open = !self.files_open,
            Message::NewEntry(directory) => {
                self.menu = None;
                self.rename_entry = None;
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
                if let Some((_, input)) = &mut self.rename_entry {
                    *input = name;
                } else if let Some((_, _, input)) = &mut self.new_entry {
                    *input = name;
                }
            }
            Message::CancelEntry => {
                self.new_entry = None;
                self.rename_entry = None;
            }
            Message::CreateEntry => {
                if let Some((source, name)) = self.rename_entry.clone() {
                    match project::entry_name(&name) {
                        Ok(name) => {
                            if self.relocate_entry(&source, &source.with_file_name(name)) {
                                self.rename_entry = None;
                            }
                        }
                        Err(error) => self.notice = error,
                    }
                    return Task::none();
                }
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
                    && path != root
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
                    if self
                        .documents
                        .iter()
                        .any(|file| file.path.starts_with(&path) && file.dirty)
                    {
                        self.notice =
                            "Save or close the unsaved files before deleting this entry.".into();
                        return Task::none();
                    }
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
                if self.menu == Some(Menu::EditorFiles) {
                    self.menu = None;
                }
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
                if !self.navigating
                    && self.history_index.and_then(|i| self.history.get(i)) != Some(&path)
                {
                    self.history
                        .truncate(self.history_index.map_or(0, |i| i + 1));
                    self.history.push(path.clone());
                    self.history_index = Some(self.history.len() - 1);
                }
                self.active_document = Some(path);
                self.tree.selected = self.active_document.clone();
                self.compare = false;
                self.notice.clear();
                if self.layout == Layout::Group {
                    self.layout = Layout::Editor;
                }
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
            Message::EditorFocus => {
                self.menu = None;
                self.editor_focus = !self.editor_focus;
            }
            Message::CopyFilePath(path) => {
                self.menu = None;
                return iced::clipboard::write(runtime::display_path(&path));
            }
            Message::FileClosed(path, confirmed) => {
                if confirmed
                    && let Some(index) = self.documents.iter().position(|file| file.path == path)
                {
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
            Message::EditorHovered(hovered) => self.editor_hovered = hovered,
            Message::EditorPan(delta) => {
                if self.editor_hovered && self.menu.is_none() && self.settings.page.is_none() {
                    let x = match delta {
                        iced::mouse::ScrollDelta::Pixels { x, .. } => -x,
                        iced::mouse::ScrollDelta::Lines { x, .. } => -x * 32.,
                    };
                    if x != 0. {
                        return iced::widget::operation::scroll_by(
                            "kestrel-code-scroll",
                            scrollable::AbsoluteOffset { x, y: 0. },
                        );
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
                if let (Some(file), Some(root)) = (
                    self.active_file().filter(|file| file.preview.is_none()),
                    self.project.clone(),
                ) {
                    let path = file.path.clone();
                    let source = file.content.text();
                    return Task::perform(
                        async move {
                            let confirmed = rfd::AsyncMessageDialog::new().set_title("Run project code")
                            .set_description("ESLint executes JavaScript from this project and its dependencies with your account's permissions. Run it only if you trust this project.")
                            .set_buttons(rfd::MessageButtons::YesNo).show().await == rfd::MessageDialogResult::Yes;
                            (root, path, source, confirmed)
                        },
                        |(root, path, source, confirmed)| {
                            Message::LintConfirmed(root, path, source, confirmed)
                        },
                    );
                }
            }
            Message::LintConfirmed(root, path, source, true)
                if self.project.as_ref() == Some(&root) =>
            {
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let result = diagnostics::eslint(&root, &path, &source);
                            (path, source, result)
                        })
                        .await
                        .ok()
                    },
                    |result| match result {
                        Some((path, source, issues)) => Message::Linted(path, source, issues),
                        None => Message::Notice("The lint job did not finish."),
                    },
                );
            }
            Message::LintConfirmed(..) => {}
            Message::FileRead(path, id, version, expected, result) => {
                if let Some(file) = self
                    .documents
                    .iter_mut()
                    .find(|file| file.path == path && file.id == id && file.read_version == version)
                {
                    file.refreshing = false;
                    let force = expected.is_some_and(|text| file.content.text() == text);
                    match result.and_then(|current| {
                        file.apply_disk(current, force)
                            .map_err(|error| error.to_string())
                    }) {
                        Ok(true) if self.active_document.as_ref() == Some(&path) => {
                            self.notice = "File updated from disk.".into()
                        }
                        Ok(_) => {}
                        Err(error) => {
                            file.conflict = true;
                            if self.active_document.as_ref() == Some(&path) {
                                self.notice = format!("File on disk unavailable. {error}");
                            }
                        }
                    }
                }
            }
            Message::Linted(path, source, result) => match result {
                Ok(issues) => {
                    if let Some(file) = self
                        .documents
                        .iter_mut()
                        .find(|file| file.path == path && file.content.text() == source)
                    {
                        self.notice = format!("ESLint found {} issue(s).", issues.len());
                        self.show_problems = true;
                        file.lint = issues;
                    }
                }
                Err(error) => self.notice = error,
            },
            Message::Paste(path, Some(value)) => {
                if self.active_document.as_ref() == Some(&path)
                    && let Some(file) = self.active_file_mut()
                {
                    file.edit(
                        text_editor::Action::Edit(text_editor::Edit::Paste(value.into())),
                        file.visible,
                    );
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
                    if file.preview.is_some() {
                        return self.update(Message::RefreshPreview);
                    }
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
                let paths = if !reload {
                    self.project.as_ref().map_or_else(Vec::new, |root| {
                        let paths = self.tree.changes(root);
                        self.change_invalidated.extend(
                            paths
                                .iter()
                                .filter_map(|path| path.strip_prefix(root).ok().map(PathBuf::from)),
                        );
                        paths
                    })
                } else {
                    Vec::new()
                };
                if self.sidebar_page == SidebarPage::Git
                    && !self.git_polling
                    && Instant::now() >= self.git_due
                    && let Some(root) = self.project.clone()
                {
                    self.git_polling = true;
                    let generation = self.change_generation;
                    checks.push(Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || git::status(&root))
                                .await
                                .unwrap_or_else(|e| Err(e.to_string()))
                        },
                        move |result| Message::GitStatus(generation, result),
                    ));
                }
                if !self.change_polling
                    && Instant::now() >= self.change_due
                    && let Some(root) = self.project.clone()
                {
                    self.change_polling = true;
                    let baseline = self.change_baseline.clone();
                    let previous = if Instant::now() >= self.change_recheck {
                        self.change_recheck = Instant::now() + Duration::from_secs(20);
                        None
                    } else {
                        self.change_snapshot.clone()
                    };
                    let invalidated = std::mem::take(&mut self.change_invalidated);
                    let buffers = self
                        .documents
                        .iter()
                        .filter_map(|file| file.unsaved_change(&root))
                        .collect();
                    let initial = baseline.is_none();
                    let generation = self.change_generation;
                    checks.push(Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || {
                                let snapshot =
                                    changes::scan(&root, previous.as_ref(), &invalidated)?;
                                let mut report = changes::report(
                                    baseline.as_ref().unwrap_or(&snapshot),
                                    snapshot.clone(),
                                );
                                report.include_buffers(buffers);
                                Ok(report)
                            })
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                        },
                        move |result| Message::ChangesLoaded(generation, initial, result),
                    ));
                }
                for file in &mut self.documents {
                    if file.preview.is_some() {
                        continue;
                    }
                    let force = reload && self.active_document.as_ref() == Some(&file.path);
                    if force || (!file.refreshing && !reload && file.changed_on_disk()) {
                        file.refreshing = true;
                        file.read_version = file.read_version.wrapping_add(1);
                        let version = file.read_version;
                        let path = file.path.clone();
                        let id = file.id;
                        let expected = force.then(|| file.content.text());
                        checks.push(Task::perform(
                            async move {
                                let read_path = path.clone();
                                let result = tokio::task::spawn_blocking(move || {
                                    Document::read(&read_path).map_err(|error| error.to_string())
                                })
                                .await
                                .unwrap_or_else(|error| Err(error.to_string()));
                                (path, id, version, expected, result)
                            },
                            |(path, id, version, expected, result)| {
                                Message::FileRead(path, id, version, expected, result)
                            },
                        ));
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
                if !reload && let Some(root) = &self.project {
                    for path in paths.iter().filter(|path| path.is_file()) {
                        self.recent_changes.retain(|previous| previous != path);
                        self.recent_changes.push_front(path.clone());
                    }

                    if self.follow
                        && !self.home
                        && !self.active_file().is_some_and(|file| file.dirty)
                        && let Some(path) = paths.into_iter().find_map(|path| {
                            let inactive = self.active_document.as_ref() != Some(&path);
                            (inactive && path.extension().is_some() && path.is_file())
                                .then(|| project::resolve(root, &path).ok())
                                .flatten()
                        })
                    {
                        checks.push(self.update(Message::OpenFile(path)));
                    }
                }
                return Task::batch(checks);
            }
            Message::Save => {
                self.menu = None;
                if let Some(file) = self.active_file_mut() {
                    self.notice = match file.save() {
                        Ok(()) => {
                            self.change_due = Instant::now();
                            "Saved.".into()
                        }
                        Err(error) => error,
                    };
                } else if self
                    .active_file()
                    .is_some_and(|file| file.preview.is_some())
                {
                    self.notice = "This file is open as a read-only preview.".into();
                }
            }
            Message::PreviewPage(next) => {
                if let Some(file) = self
                    .documents
                    .iter_mut()
                    .find(|file| self.active_document.as_ref() == Some(&file.path))
                    && let Some((offset, text)) =
                        file.preview.as_ref().and_then(|preview| preview.step(next))
                {
                    match preview::Preview::page(&file.path, offset, text) {
                        Ok(preview) => {
                            file.preview = Some(preview);
                            self.notice.clear();
                            return iced::widget::operation::scroll_to(
                                "kestrel-preview",
                                scrollable::AbsoluteOffset { x: 0., y: 0. },
                            );
                        }
                        Err(error) => self.notice = error.to_string(),
                    }
                }
            }
            Message::RefreshPreview
            | Message::SvgSource
            | Message::SvgImage
            | Message::TogglePreviewEncoding => {
                self.menu = None;
                if let Some(file) = self
                    .documents
                    .iter_mut()
                    .find(|file| self.active_document.as_ref() == Some(&file.path))
                {
                    use preview::Preview;
                    let result = match msg {
                        Message::SvgSource if Preview::is_svg(&file.path) => {
                            if file.svg_source_loaded {
                                file.preview = None;
                                Ok(())
                            } else {
                                Document::open_mode(file.path.clone(), true)
                                    .map(|source| *file = source)
                            }
                        }
                        Message::SvgImage if Preview::is_svg(&file.path) => {
                            let source = if file.svg_source_loaded {
                                Ok(file.content.text())
                            } else {
                                Document::read(&file.path)
                            };
                            source
                                .and_then(|text| Preview::svg(text.into_bytes()))
                                .map(|image| file.preview = Some(image))
                        }
                        Message::RefreshPreview
                            if file.svg_source_loaded
                                && matches!(file.preview, Some(Preview::Svg(_))) =>
                        {
                            Preview::svg(file.content.text().into_bytes())
                                .map(|image| file.preview = Some(image))
                        }
                        Message::TogglePreviewEncoding | Message::RefreshPreview => {
                            if let Some((offset, text)) =
                                file.preview.as_ref().and_then(Preview::page_mode)
                            {
                                let text = text ^ matches!(msg, Message::TogglePreviewEncoding);
                                Preview::page(&file.path, offset, text)
                                    .map(|page| file.preview = Some(page))
                            } else if file.preview.is_some()
                                && matches!(msg, Message::RefreshPreview)
                            {
                                Document::open(file.path.clone()).map(|reopened| *file = reopened)
                            } else {
                                return Task::none();
                            }
                        }
                        _ => return Task::none(),
                    };
                    self.notice = result
                        .err()
                        .map_or_else(String::new, |error| error.to_string());
                }
            }
            Message::Launch(launch) => {
                self.menu = None;
                if let Launch::Agent(id) = &launch {
                    match self.agent_paths.get(id) {
                        Some(None) => return self.update(Message::InstallAgent(id.clone())),
                        None => {
                            self.notice =
                                "Checking agent availability · try again when detection finishes"
                                    .into();
                            return self.update(Message::ScanAgents);
                        }
                        _ => {}
                    }
                }
                if let Launch::Managed(target) = launch {
                    if self.agent_paths.get(target).is_some_and(Option::is_none) {
                        return self.update(Message::InstallAgent(target.into()));
                    }
                    return self.launch_managed(target);
                }
                match self.launch(launch) {
                    Ok(id) => return self.update(Message::SelectTerminal(id)),
                    Err(error) => self.notice = error,
                }
            }
            Message::ManagedFinished(project, result) => {
                if self.project.as_ref() == Some(&project) {
                    match result {
                        Ok(()) => {
                            self.notice.clear();
                            return self.update(Message::RuntimePoll);
                        }
                        Err(error) => self.notice = error,
                    }
                }
            }
            Message::RestartTerminal(id) => {
                if let Some(session) = self.terminals.iter().find(|session| session.id == id) {
                    let launch = session.launch.clone();
                    match self.launch(launch) {
                        Ok(new_id) => {
                            self.terminals.retain(|session| session.id != id);
                            return self.update(Message::SelectTerminal(new_id));
                        }
                        Err(error) => self.notice = error,
                    }
                }
            }
            Message::SelectTerminal(id) => {
                if let Some(session) = self.terminals.iter().find(|session| session.id == id) {
                    self.active = Some(id);
                    if self.layout == Layout::Editor && !self.editor_terminal {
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
                            session.ended = true;
                        }
                        iced_term::actions::Action::Exited(code) => session.exit_code = Some(code),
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
        let launch_request = launch.clone();
        let is_runtime = matches!(launch, Launch::Runtime);
        let agent = match &launch {
            Launch::Agent(id) => Some(id.clone()),
            _ => None,
        };
        if is_runtime
            && let Some(session) = self
                .terminals
                .iter()
                .find(|session| session.runtime && !session.ended)
        {
            return Ok(session.id);
        }
        let cwd = self.project.as_ref().ok_or("Open a project first.")?;
        let (name, program, args, env) = match launch {
            Launch::Shell => {
                let runtime = get_runtime(&mut self.runtime)?;
                let path = runtime.shell_path().to_string_lossy().into_owned();
                (
                    "PowerShell".to_owned(),
                    runtime::shell(),
                    vec!["-NoLogo".into()],
                    HashMap::from([("PATH".into(), path)]),
                )
            }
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
                let request = self.agent_request(&id)?;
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
        settings.theme =
            iced_term::settings::ThemeSettings::new(Box::new(iced_term::ColorPalette {
                background: palette::hex(palette::BACKGROUND),
                foreground: palette::hex(palette::TEXT),
                black: palette::hex(palette::BACKGROUND),
                bright_black: palette::hex(palette::MUTED),
                blue: palette::hex(0x75b4ea),
                bright_blue: palette::hex(palette::ACCENT),
                dim_foreground: palette::hex(palette::MUTED),
                ..Default::default()
            }));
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
            title: if let Some(agent_id) = &agent {
                let count = self
                    .terminals
                    .iter()
                    .filter(|session| session.agent.as_ref() == Some(agent_id))
                    .count();
                if count == 0 {
                    name
                } else {
                    format!("{name} · {}", id)
                }
            } else {
                name
            },
            terminal,
            runtime: is_runtime,
            agent,
            ended: false,
            exit_code: None,
            launch: launch_request,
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

    fn runtime_tab(&self, id: &str) -> Option<&runtime::RuntimeTab> {
        self.inventory
            .as_ref()?
            .tabs
            .iter()
            .find(|tab| tab.tab_id == id)
    }

    fn runtime_action(&mut self, operation: RuntimeOperation) -> Task<Message> {
        self.menu = None;
        let focus = if matches!(
            &operation,
            RuntimeOperation::Rename(..) | RuntimeOperation::Close(_)
        ) {
            Task::none()
        } else {
            match self.launch(Launch::Runtime) {
                Ok(id) => self.update(Message::SelectTerminal(id)),
                Err(error) => {
                    self.notice = error;
                    return Task::none();
                }
            }
        };
        let (Some(project), Some(runtime)) = (self.project.clone(), self.runtime.as_ref()) else {
            return Task::none();
        };
        let client = runtime::RuntimeClient::new(runtime, &project);
        let execute = Task::perform(
            async move {
                let result = tokio::task::spawn_blocking(move || match operation {
                    RuntimeOperation::Shell(workspace) => client.open_shell(workspace.as_deref()),
                    RuntimeOperation::Split(direction) => client.split(direction),
                    RuntimeOperation::Focus(tab) => client.focus(&tab),
                    RuntimeOperation::Rename(tab, name) => client.rename(&tab, &name),
                    RuntimeOperation::Close(tab) => client.close(&tab),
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
        self.paste_into_terminal(&payload, "Selection")
    }

    fn terminal_paste_target(&self) -> Option<usize> {
        self.terminals
            .iter()
            .position(|session| Some(session.id) == self.active && !session.ended)
            .or_else(|| {
                self.terminals
                    .iter()
                    .rposition(|session| !session.ended && session.agent.is_some())
            })
            .or_else(|| self.terminals.iter().rposition(|session| !session.ended))
    }

    fn paste_into_terminal(&mut self, payload: &str, label: &str) -> Task<Message> {
        self.menu = None;
        if let Some(index) = self.terminal_paste_target() {
            let session = &mut self.terminals[index];
            session.terminal.handle(iced_term::Command::ProxyToBackend(
                iced_term::BackendCommand::Write(terminal_paste_bytes(payload)),
            ));
            self.notice = format!("{label} pasted into {}.", session.title);
            let id = session.id;
            return self.update(Message::SelectTerminal(id));
        }
        self.notice = "Open a terminal first.".into();
        Task::none()
    }

    fn open_terminal_link(&mut self, link: &str) -> Task<Message> {
        use std::os::windows::process::CommandExt;
        self.menu = None;
        if let Ok(url) = url::Url::parse(link)
            && matches!(url.scheme(), "http" | "https")
            && url.has_host()
        {
            let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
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
        let menus = row![
            container(image(self.logo.clone()).width(16).height(16)).padding([0, 6]),
            menu_button("File", Menu::File, self.menu == Some(Menu::File)),
            menu_button("Edit", Menu::Edit, self.menu == Some(Menu::Edit)),
            menu_button("View", Menu::View, self.menu == Some(Menu::View)),
            menu_button("Help", Menu::Help, self.menu == Some(Menu::Help)),
            icon_button("sidebar", "Toggle sidebar (Ctrl+B)", Message::Sidebar),
        ]
        .spacing(3)
        .align_y(iced::Center);
        let bar = mouse_area(
            container(
                row![
                    menus,
                    space::horizontal(),
                    mouse_area(
                        row![
                            window_control(
                                WindowAction::Minimize,
                                self.maximized,
                                self.window_controls_hovered
                            ),
                            window_control(
                                WindowAction::Maximize,
                                self.maximized,
                                self.window_controls_hovered
                            ),
                            window_control(
                                WindowAction::Close,
                                self.maximized,
                                self.window_controls_hovered
                            ),
                        ]
                        .spacing(2)
                        .align_y(iced::Center),
                    )
                    .on_enter(Message::WindowControlsHovered(true))
                    .on_exit(Message::WindowControlsHovered(false)),
                ]
                .align_y(iced::Center),
            )
            .padding(iced::Padding {
                left: 7.,
                right: 8.,
                ..Default::default()
            })
            .height(34)
            .width(Fill)
            .style(move |_| page_chrome(self.home || self.full_chat())),
        )
        .on_press(Message::WindowAction(WindowAction::Drag))
        .on_double_click(Message::WindowAction(WindowAction::Maximize));
        let body = if self.home {
            self.home_view()
        } else if self.full_chat() {
            self.chat_view(true)
        } else {
            self.workbench()
        };
        let body = row![self.activity_rail(), body].spacing(1).height(Fill);
        let mut frame = column![bar, body].height(Fill);
        if !self.notice.is_empty() {
            frame = frame.push(
                container(text(&self.notice).size(12))
                    .padding([5, 12])
                    .width(Fill)
                    .style(|_| chrome(palette::SIDEBAR)),
            );
        }
        let frame = resize_frame(frame.into(), self.maximized, self.home || self.full_chat());
        let frame: Element<'_, Message> = if self.home || self.full_chat() {
            stack![frame]
                .push_under(self.home_background())
                .width(Fill)
                .height(Fill)
                .into()
        } else {
            frame
        };
        if let Some((_, label)) = &self.runtime_rename {
            let valid = !label.trim().is_empty() && !label.chars().any(char::is_control);
            let backdrop = mouse_area(container(space::vertical()).width(Fill).height(Fill).style(
                |_| container::Style::default().background(Color::from_rgba(0.0, 0.0, 0.0, 0.55)),
            ))
            .on_press(Message::RuntimeRenameCancel);
            let form = column![
                text("Rename Runtime tab").size(17),
                text_input("Tab name", label)
                    .id("runtime-rename")
                    .padding(8)
                    .on_input(Message::RuntimeRenameEdit)
                    .on_submit(Message::RuntimeRenameSave),
                row![
                    space::horizontal(),
                    quiet("Cancel", Message::RuntimeRenameCancel),
                    button(text("Rename").size(13))
                        .padding([6, 10])
                        .on_press_maybe(valid.then_some(Message::RuntimeRenameSave))
                        .style(|_, status| control_style(status, true))
                ]
                .spacing(6),
            ]
            .spacing(10);
            return stack![
                frame,
                backdrop,
                container(opaque(container(form).width(350).padding(16).style(|_| {
                    surface(palette::PANEL).border(
                        iced::border::rounded(10)
                            .color(color(palette::BORDER))
                            .width(1),
                    )
                })))
                .center(Fill)
            ]
            .into();
        }
        if self.settings.page.is_some() {
            let backdrop = mouse_area(container(space::vertical()).width(Fill).height(Fill).style(
                |_| container::Style::default().background(Color::from_rgba(0.0, 0.0, 0.0, 0.55)),
            ))
            .on_press(Message::Settings(settings::Action::Close));
            return stack![
                frame,
                backdrop,
                container(
                    stack![
                        opaque(
                            self.settings.view(iced::Size::new(
                                self.settings_size
                                    .width
                                    .min((self.window_size.width - 32.).max(400.)),
                                self.settings_size
                                    .height
                                    .min((self.window_size.height - 32.).max(260.))
                            ))
                        ),
                        container(self.resize_handle(ResizeTarget::Settings))
                            .width(Fill)
                            .height(Fill)
                            .align_x(iced::Right)
                            .align_y(iced::Bottom),
                    ]
                    .width(
                        self.settings_size
                            .width
                            .min((self.window_size.width - 32.).max(400.))
                    )
                    .height(
                        self.settings_size
                            .height
                            .min((self.window_size.height - 32.).max(260.))
                    )
                )
                .center(Fill)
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
                text("Ctrl+B Toggle sidebar    Ctrl+O Open project    Ctrl+5 Group changes"),
                text(
                    "Ctrl+plus Enlarge window    Ctrl+minus Shrink window    Ctrl+` Editor terminal"
                ),
                text("Alt+Left / Alt+Right Navigate files"),
                text("F9 Set debug stop    Ctrl+F5 Save and hot reload"),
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
                        .style(|_| surface(palette::PANEL))
                ))
                .center(Fill)
            ]
            .into();
        }
        if let Some(menu) = self.menu {
            let inset = if self.maximized { 0. } else { 5. };
            let (x, y) = match menu {
                Menu::File => (40., 34. + inset),
                Menu::Edit => (83., 34. + inset),
                Menu::View => (125., 34. + inset),
                Menu::Help => (171., 34. + inset),
                Menu::Launch => (
                    (self.menu_origin.x - 254.).clamp(8., (self.window_size.width - 280.).max(8.)),
                    (self.menu_origin.y + 18.).clamp(
                        34. + inset,
                        (self.window_size.height - 372.).max(34. + inset),
                    ),
                ),
                Menu::Agents => (
                    (self.menu_origin.x - 408.).clamp(8., (self.window_size.width - 428.).max(8.)),
                    (self.menu_origin.y + 18.).clamp(
                        34. + inset,
                        (self.window_size.height - 428.).max(34. + inset),
                    ),
                ),
                Menu::Explorer => (
                    self.menu_origin
                        .x
                        .clamp(8., (self.window_size.width - 274.).max(8.)),
                    self.menu_origin.y.clamp(
                        34. + inset,
                        (self.window_size.height - 300.).max(34. + inset),
                    ),
                ),
                Menu::RuntimeTab => (
                    self.menu_origin
                        .x
                        .clamp(8., (self.window_size.width - 274.).max(8.)),
                    self.menu_origin.y.clamp(
                        34. + inset,
                        (self.window_size.height - 150.).max(34. + inset),
                    ),
                ),
                Menu::EditorFiles | Menu::EditorPath => (
                    (self.menu_origin.x - 180.).clamp(8., (self.window_size.width - 338.).max(8.)),
                    (self.menu_origin.y + 16.).clamp(
                        34. + inset,
                        (self.window_size.height - 330.).max(34. + inset),
                    ),
                ),
            };
            let backdrop = mouse_area(container(space::vertical()).width(Fill).height(Fill))
                .on_press(Message::DismissMenu)
                .on_right_press(Message::DismissMenu);
            return stack![frame, backdrop, pin(opaque(self.menu_view(menu))).x(x).y(y)].into();
        }
        frame
    }

    fn activity_rail(&self) -> Element<'_, Message> {
        let control =
            |glyph: &'static str, label: &'static str, selected: bool, action: Option<Message>| {
                iced::widget::tooltip(
                    button(icons::rail(glyph, selected))
                        .width(34)
                        .height(34)
                        .padding(7)
                        .on_press_maybe(action)
                        .style(move |_, status| {
                            let hovered =
                                matches!(status, button::Status::Hovered | button::Status::Pressed);
                            button::Style {
                                background: (selected || hovered).then(|| {
                                    color(if selected {
                                        palette::ACTIVE
                                    } else {
                                        palette::HOVER
                                    })
                                    .into()
                                }),
                                border: iced::border::rounded(8),
                                text_color: color(palette::TEXT),
                                ..Default::default()
                            }
                        }),
                    text(label).size(12),
                    iced::widget::tooltip::Position::Right,
                )
                .gap(10)
                .padding(7)
                .delay(std::time::Duration::from_millis(350))
                .snap_within_viewport(true)
                .style(tooltip_style)
            };
        let mut items = column![control("home", "Home", self.home, Some(Message::Home))]
            .spacing(8)
            .align_x(iced::Center);
        for (page, glyph, label) in [
            (SidebarPage::Files, "files", "Files"),
            (SidebarPage::Chat, "chat", "Chat"),
            (SidebarPage::Changes, "changes", "Changes"),
            (SidebarPage::Git, "git", "Git"),
            (SidebarPage::Runtime, "runtime", "Runtime"),
        ] {
            if page == SidebarPage::Git {
                items = items.push(
                    container(space::horizontal())
                        .width(24)
                        .height(1)
                        .style(|_| surface(palette::DIVIDER)),
                );
            }
            items = items.push(control(
                glyph,
                label,
                !self.home && self.sidebar && self.sidebar_page == page,
                (page == SidebarPage::Chat || self.project.is_some())
                    .then_some(Message::SidebarPage(page)),
            ));
        }
        items = items.push(space::vertical()).push(control(
            "settings",
            "Agent settings",
            false,
            Some(Message::Settings(settings::Action::Page(
                settings::Page::Launchers,
            ))),
        ));
        container(items.height(Fill))
            .width(48)
            .height(Fill)
            .padding([7, 7])
            .style(move |_| page_chrome(self.home || self.full_chat()))
            .into()
    }

    fn resize_handle(&self, target: ResizeTarget) -> Element<'_, Message> {
        let corner = matches!(target, ResizeTarget::Settings);
        let split = matches!(target, ResizeTarget::Split { .. });
        let split_dragging = split
            && self
                .resizing
                .is_some_and(|(target, _, _)| matches!(target, ResizeTarget::Split { .. }));
        let moves_y = matches!(
            target,
            ResizeTarget::Split { vertical: true, .. } | ResizeTarget::Drawer { .. }
        );
        let line: Element<'_, Message> = if corner {
            text("◢").size(12).color(color(palette::MUTED)).into()
        } else {
            container(space::horizontal())
                .width(if moves_y { Fill } else { 1.into() })
                .height(if moves_y { 1.into() } else { Fill })
                .style(move |_| {
                    surface(if split_dragging {
                        palette::ACCENT
                    } else if split {
                        palette::DIVIDER
                    } else {
                        palette::BORDER
                    })
                })
                .into()
        };
        mouse_area(
            container(line)
                .width(if corner {
                    16.into()
                } else if moves_y {
                    Fill
                } else {
                    6.into()
                })
                .height(if corner {
                    16.into()
                } else if moves_y {
                    6.into()
                } else {
                    Fill
                })
                .align_x(iced::Center)
                .align_y(iced::Center)
                .style(move |_| {
                    chrome(if split {
                        palette::BACKGROUND
                    } else {
                        palette::SIDEBAR
                    })
                }),
        )
        .interaction(if corner {
            iced::mouse::Interaction::ResizingDiagonallyDown
        } else if moves_y {
            iced::mouse::Interaction::ResizingVertically
        } else {
            iced::mouse::Interaction::ResizingHorizontally
        })
        .on_press(Message::BeginResize(target))
        .into()
    }

    fn workbench(&self) -> Element<'_, Message> {
        if self.editor_focus {
            return self.editor_pane();
        }
        let panes = iced::widget::responsive(move |size| {
            let panes = match self.layout {
                Layout::Split if size.width < 760. => row![
                    column![
                        container(self.editor_pane()).height(share(self.stack_fraction)),
                        self.resize_handle(ResizeTarget::Split {
                            vertical: true,
                            span: (size.height - 8.).max(120.)
                        }),
                        container(self.terminal_view()).height(share(1. - self.stack_fraction)),
                    ]
                    .spacing(1)
                    .width(Fill)
                    .height(Fill)
                ],
                Layout::Group => row![self.changes_view()],
                Layout::Editor => {
                    let mut editor =
                        column![container(self.editor_pane()).height(share(self.drawer_fraction))]
                            .height(Fill);
                    if self.editor_terminal {
                        editor = editor
                            .push(self.resize_handle(ResizeTarget::Drawer {
                                span: (size.height - 36.).max(120.),
                            }))
                            .push(
                                container(self.terminal_view())
                                    .height(share(1. - self.drawer_fraction)),
                            );
                    }
                    editor = editor.push(
                        container(
                            row![
                                icon_label(
                                    "terminal",
                                    if self.editor_terminal {
                                        "Hide terminal"
                                    } else {
                                        "Open terminal"
                                    },
                                    Message::EditorTerminal
                                ),
                                space::horizontal(),
                                text("Ctrl+`").size(11).color(color(palette::MUTED))
                            ]
                            .align_y(iced::Center),
                        )
                        .padding([3, 10])
                        .width(Fill)
                        .style(|_| surface(palette::SIDEBAR)),
                    );
                    row![editor]
                }
                Layout::Terminal | Layout::Agents => row![self.terminal_view()],
                Layout::Split => row![
                    container(self.terminal_view())
                        .width(share(self.split_fraction))
                        .height(Fill),
                    self.resize_handle(ResizeTarget::Split {
                        vertical: false,
                        span: (size.width - 8.).max(120.)
                    }),
                    container(self.editor_pane())
                        .width(share(1. - self.split_fraction))
                        .height(Fill),
                ]
                .spacing(1),
            };
            container(panes.width(Fill).height(Fill))
                .width(Fill)
                .height(Fill)
                .clip(true)
                .into()
        });
        let mut modes = row![].spacing(4).align_y(iced::Center);
        for (label, glyph, mode) in [
            ("Split view · Ctrl+1", "split", Layout::Split),
            ("Agents · Ctrl+2", "smart_toy", Layout::Agents),
            ("Code editor · Ctrl+3", "code", Layout::Editor),
            ("CLI terminal · Ctrl+4", "terminal", Layout::Terminal),
            ("Group changes · Ctrl+5", "difference", Layout::Group),
        ] {
            let selected = self.layout == mode;
            modes = modes.push(
                iced::widget::tooltip(
                    button(icons::toolbar(glyph, 17))
                        .padding(6)
                        .style(move |_, status| control_style(status, selected))
                        .on_press(Message::Layout(mode)),
                    text(label).size(12),
                    iced::widget::tooltip::Position::Bottom,
                )
                .gap(6)
                .padding(7)
                .delay(std::time::Duration::from_millis(350))
                .snap_within_viewport(true)
                .style(tooltip_style),
            );
            if mode == Layout::Agents {
                modes = modes.push(icon_button(
                    "plus",
                    "Launch an installed agent",
                    Message::Menu(Menu::Agents),
                ));
            }
        }
        let toolbar = container(
            scrollable(modes)
                .style(scrollbar_style)
                .direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::new().width(7).scroller_width(6),
                ))
                .width(Fill),
        )
        .height(40)
        .padding([2, 12])
        .width(Fill)
        .style(|_| chrome(palette::SIDEBAR));
        let workspace = column![toolbar, panes].height(Fill).width(Fill);
        if self.sidebar && self.project.is_some() {
            row![
                self.sidebar_view(),
                self.resize_handle(ResizeTarget::Sidebar),
                workspace
            ]
            .spacing(1)
            .height(Fill)
            .into()
        } else {
            workspace.into()
        }
    }

    fn relocate_entry(&mut self, source: &Path, target: &Path) -> bool {
        let Some(root) = &self.project else {
            return false;
        };
        if self
            .documents
            .iter()
            .any(|file| file.path.starts_with(target) && !file.path.starts_with(source))
        {
            self.notice = "Close the document at the destination before moving this entry.".into();
            return false;
        }
        let target = match project::move_entry(root, source, target) {
            Ok(target) => target,
            Err(error) => {
                self.notice = error;
                return false;
            }
        };
        let remap = |path: &Path| {
            path.strip_prefix(source).ok().map(|relative| {
                if relative.as_os_str().is_empty() {
                    target.clone()
                } else {
                    target.join(relative)
                }
            })
        };
        for file in &mut self.documents {
            if let Some(path) = remap(&file.path) {
                file.relocate(path);
            }
        }
        for path in self
            .active_document
            .iter_mut()
            .chain(self.history.iter_mut())
        {
            if let Some(new_path) = remap(path) {
                *path = new_path;
            }
        }
        self.tree.relocated(source, &target);
        self.git_due = Instant::now();
        self.change_due = Instant::now();
        self.change_recheck = Instant::now();
        self.notice = format!("Moved to {}", target.display());
        true
    }

    fn drop_zone(&self, path: &Path) -> Option<DropZone> {
        let drag = self.entry_drag.as_ref()?;
        drag.destination()?;
        let (target, _, zone) = drag.target.as_ref()?;
        (target == path).then_some(*zone)
    }

    fn editor_pane(&self) -> Element<'_, Message> {
        column![self.editor_view()].height(Fill).width(Fill).into()
    }

    fn sidebar_view(&self) -> Element<'_, Message> {
        let project = self.project.as_ref().unwrap();
        let title = project
            .file_name()
            .unwrap_or(project.as_os_str())
            .to_string_lossy();
        let mut files = column![].spacing(1);
        if self.files_open {
            for (depth, entry, open) in self.tree.visible(project) {
                let chevron: Element<'_, Message> = if entry.directory {
                    icons::jetbrains(if open { "down" } else { "chevron" }, 12).into()
                } else {
                    space::horizontal().width(12).into()
                };
                // Account for the tree inset, scroll gutter, chevron, and file icon first.
                let name_room = (self.sidebar_width - 76.).max(0.);
                let indent = (14. * depth.min(12) as f32).min((name_room - 84.).max(0.));
                let content = row![
                    chevron,
                    icons::jetbrains(entry_icon(&entry.name, entry.directory), 16),
                    text(editor::compact_label(&entry.name, name_room - indent, 12.))
                        .font(MONO)
                        .size(12)
                        .width(Fill)
                        .wrapping(iced::widget::text::Wrapping::None)
                ]
                .spacing(6)
                .align_y(iced::Center)
                .clip(true);
                let selected = self.tree.selected.as_ref() == Some(&entry.path)
                    || self.active_document.as_ref() == Some(&entry.path);
                let drop_zone = self.drop_zone(&entry.path);
                let drop_target = drop_zone == Some(DropZone::Into);
                let item = container(content)
                    .padding([4, 6])
                    .height(EXPLORER_ROW_HEIGHT)
                    .align_y(iced::Center)
                    .width(Fill)
                    .style(move |_| {
                        let style = control_style(button::Status::Active, selected || drop_target);
                        container::Style {
                            text_color: Some(style.text_color),
                            background: style.background,
                            border: if drop_target {
                                iced::border::rounded(6)
                                    .width(1.)
                                    .color(color(palette::ACCENT))
                            } else {
                                style.border
                            },
                            ..Default::default()
                        }
                    });
                let item: Element<'_, Message> =
                    match drop_zone {
                        Some(zone @ (DropZone::Above | DropZone::Below)) => stack![
                            item,
                            container(container(space::vertical()).width(Fill).height(2).style(
                                |_| container::Style::default().background(color(palette::ACCENT))
                            ))
                            .width(Fill)
                            .height(Fill)
                            .align_y(if zone == DropZone::Above {
                                iced::alignment::Vertical::Top
                            } else {
                                iced::alignment::Vertical::Bottom
                            })
                        ]
                        .into(),
                        _ => item.into(),
                    };
                let path = entry.path.clone();
                let directory = entry.directory;
                files = files.push(
                    mouse_area(
                        container(editor::editor_hint(
                            item,
                            runtime::display_path(&entry.path),
                        ))
                        .padding(iced::Padding {
                            left: indent,
                            ..Default::default()
                        })
                        .width(Fill)
                        .clip(true),
                    )
                    .on_press(Message::BeginEntryDrag(path.clone(), directory))
                    .on_right_press(Message::EntryMenu(path.clone()))
                    .on_exit(Message::EntryLeave(path.clone()))
                    .on_move(move |point| {
                        let zone = if point.y < EXPLORER_ROW_HEIGHT * 0.25 {
                            DropZone::Above
                        } else if directory && point.y < EXPLORER_ROW_HEIGHT * 0.75 {
                            DropZone::Into
                        } else if !directory && point.y < EXPLORER_ROW_HEIGHT * 0.5 {
                            DropZone::Above
                        } else {
                            DropZone::Below
                        };
                        Message::EntryHover(path.clone(), directory, zone)
                    })
                    .interaction(
                        if self.entry_drag.as_ref().is_some_and(|drag| drag.moved) {
                            iced::mouse::Interaction::Grabbing
                        } else {
                            iced::mouse::Interaction::Pointer
                        },
                    ),
                );
            }
        }
        let mut explorer = column![
            row![
                mouse_area(editor::editor_hint(
                    button(
                        container(
                            row![
                                icons::jetbrains(
                                    if self.files_open { "down" } else { "chevron" },
                                    12
                                ),
                                text(editor::compact_label(
                                    &title,
                                    self.sidebar_width - 120.,
                                    12.
                                ))
                                .font(MONO)
                                .size(12)
                                .width(Fill)
                                .wrapping(iced::widget::text::Wrapping::None)
                            ]
                            .spacing(5)
                            .align_y(iced::Center)
                            .clip(true)
                        )
                        .clip(true)
                    )
                    .padding([5, 4])
                    .width(Fill)
                    .style(move |_, status| control_style(
                        status,
                        self.drop_zone(project).is_some()
                    ))
                    .on_press(Message::ToggleFiles),
                    runtime::display_path(project)
                ))
                .on_move(move |_| Message::EntryHover(project.clone(), true, DropZone::Into))
                .on_exit(Message::EntryLeave(project.clone()))
                .on_right_press(Message::EntryMenu(project.clone())),
                sidebar_button("new-file", "New file", Message::NewEntry(false)),
                sidebar_button("new-folder", "New folder", Message::NewEntry(true)),
                sidebar_button("refresh", "Refresh files", Message::RefreshFiles)
            ]
            .spacing(1)
            .align_y(iced::Center)
            .clip(true)
        ];
        let field = self
            .rename_entry
            .as_ref()
            .map(|(_, value)| ("New name", value))
            .or_else(|| {
                self.new_entry.as_ref().map(|(directory, _, value)| {
                    (
                        if *directory {
                            "Folder name"
                        } else {
                            "File name"
                        },
                        value,
                    )
                })
            });
        if let Some((placeholder, value)) = field {
            let action = |glyph, tint, hint: &str, message| {
                editor::editor_hint(
                    button(container(icons::toolbar_tinted(glyph, 14, tint)).center(26))
                        .padding(0)
                        .style(|_, status| control_style(status, false))
                        .on_press(message),
                    hint.into(),
                )
            };
            explorer = explorer.push(
                container(
                    row![
                        text_input(placeholder, value)
                            .id("project-entry")
                            .font(MONO)
                            .size(12)
                            .padding([6, 8])
                            .width(Fill)
                            .style(|_, status| text_input::Style {
                                background: color(palette::FIELD).into(),
                                border: iced::border::rounded(5).width(1).color(color(
                                    if matches!(status, text_input::Status::Focused { .. }) {
                                        palette::SCROLL_THUMB
                                    } else {
                                        palette::DIVIDER
                                    },
                                )),
                                icon: color(palette::MUTED),
                                placeholder: color(palette::MUTED),
                                value: color(palette::TEXT),
                                selection: color(palette::ACTIVE),
                            })
                            .on_input(Message::EntryName)
                            .on_submit(Message::CreateEntry),
                        action("check", 0x8bd7a3, "Confirm · Enter", Message::CreateEntry),
                        action("close", palette::SECONDARY, "Cancel", Message::CancelEntry),
                    ]
                    .spacing(3)
                    .align_y(iced::Center),
                )
                .padding([4, 3]),
            );
        }
        let panel: Element<'_, Message> = match self.sidebar_page {
            SidebarPage::Chat => self.chat_view(false),
            SidebarPage::Files => mouse_area(
                column![
                    container(explorer).padding([4, 6]),
                    container(
                        scrollable(files)
                            .style(scrollbar_style)
                            .direction(scrollable::Direction::Vertical(
                                scrollable::Scrollbar::new().width(8).scroller_width(7)
                            ))
                            .height(Fill)
                    )
                    .padding([0, 8])
                    .height(Fill),
                ]
                .spacing(4)
                .height(Fill),
            )
            .on_enter(Message::ExplorerHovered(true))
            .on_exit(Message::ExplorerHovered(false))
            .into(),
            SidebarPage::Git => {
                let mut content = column![
                    row![
                        text("Git").size(15).color(color(palette::TEXT)),
                        space::horizontal(),
                        sidebar_button("refresh", "Refresh Git status", Message::RefreshGit)
                    ]
                    .align_y(iced::Center)
                ]
                .spacing(10)
                .width(Fill);
                match &self.git_status {
                    Some(Ok(status)) => {
                        let columns = ((self.sidebar_width - 91.0) / 7.2).max(9.0) as usize;
                        let (branch, upstream) = status
                            .branch
                            .split_once("...")
                            .map_or((status.branch.as_str(), None), |(branch, upstream)| {
                                (branch, Some(upstream))
                            });
                        let mut branch_label = column![
                            text(compact_git_label(branch, columns, false))
                                .size(13)
                                .color(color(palette::TEXT))
                        ]
                        .spacing(3)
                        .width(Fill);
                        if let Some(upstream) = upstream {
                            branch_label = branch_label.push(
                                text(compact_git_label(upstream, columns, false))
                                    .size(11)
                                    .color(color(palette::SECONDARY)),
                            );
                        }
                        content = content.push(
                            container(
                                row![
                                    icon("account_tree", 17).color(color(palette::ACCENT)),
                                    branch_label,
                                ]
                                .spacing(9)
                                .align_y(iced::Center),
                            )
                            .padding([8, 9])
                            .width(Fill)
                            .clip(true)
                            .style(|_| {
                                surface(palette::PANEL).border(
                                    iced::border::rounded(8)
                                        .width(1)
                                        .color(color(palette::DIVIDER)),
                                )
                            }),
                        );
                        if status.files.is_empty() {
                            content = content.push(
                                container(
                                    text("Working tree clean")
                                        .size(12)
                                        .color(color(palette::SECONDARY)),
                                )
                                .padding([5, 9]),
                            );
                        } else {
                            content = content.push(
                                row![
                                    text("Changed files")
                                        .size(12)
                                        .color(color(palette::SECONDARY)),
                                    space::horizontal(),
                                    text(status.files.len())
                                        .size(11)
                                        .color(color(palette::SECONDARY)),
                                ]
                                .padding([0, 8])
                                .align_y(iced::Center),
                            );
                            let entries = status.files.iter().fold(
                                column![].spacing(2).width(Fill),
                                |rows, file| {
                                    let path = project.join(&file.path);
                                    let active = self.active_document.as_ref() == Some(&path);
                                    let name = file
                                        .path
                                        .file_name()
                                        .unwrap_or(file.path.as_os_str())
                                        .to_string_lossy();
                                    let mut labels = column![
                                        text(compact_git_label(&name, columns, false))
                                            .size(13)
                                            .color(color(palette::TEXT))
                                    ]
                                    .spacing(3)
                                    .width(Fill);
                                    if let Some(parent) = file
                                        .path
                                        .parent()
                                        .filter(|path| !path.as_os_str().is_empty())
                                    {
                                        labels = labels.push(
                                            text(compact_git_label(
                                                &parent.to_string_lossy(),
                                                columns,
                                                true,
                                            ))
                                            .size(11)
                                            .color(color(palette::SECONDARY)),
                                        );
                                    }
                                    let (ink, badge) = if file.status.contains('U') {
                                        (0xf6a984, 0x3b2927)
                                    } else if file.status.contains('D') {
                                        (0xf09696, 0x39272e)
                                    } else if file.status == "??" || file.status.contains('A') {
                                        (0x86dbb3, 0x22362f)
                                    } else {
                                        (0xe4c389, 0x37302a)
                                    };
                                    let action = button(
                                        row![
                                            icons::jetbrains(entry_icon(&name, false), 16),
                                            container(labels).width(Fill).clip(true),
                                            container(
                                                text(file.status.trim())
                                                    .font(MONO)
                                                    .size(10)
                                                    .color(color(ink))
                                            )
                                            .center_x(29)
                                            .padding([3, 0])
                                            .style(move |_| surface(badge)
                                                .border(iced::border::rounded(4))),
                                        ]
                                        .spacing(8)
                                        .align_y(iced::Center),
                                    )
                                    .padding([7, 8])
                                    .width(Fill)
                                    .style(move |_, status| control_style(status, active))
                                    .on_press_maybe(
                                        file.openable.then_some(Message::OpenFile(path)),
                                    );
                                    rows.push(
                                        iced::widget::tooltip(
                                            action,
                                            text(file.path.to_string_lossy().into_owned()).size(11),
                                            iced::widget::tooltip::Position::Right,
                                        )
                                        .delay(Duration::from_millis(450))
                                        .padding(7)
                                        .snap_within_viewport(true)
                                        .style(tooltip_style),
                                    )
                                },
                            );
                            content = content
                                .push(scrollable(entries).style(scrollbar_style).height(Fill));
                        }
                    }
                    Some(Err(error)) => {
                        content = content
                            .push(text("Git status unavailable").size(13))
                            .push(text(error).size(12).color(color(palette::SECONDARY)))
                    }
                    None => {
                        content = content.push(
                            text("Reading Git status…")
                                .size(12)
                                .color(color(palette::SECONDARY)),
                        )
                    }
                }
                container(content).padding([10, 12]).height(Fill).into()
            }
            SidebarPage::Runtime => self.runtime_panel(),
            SidebarPage::Changes => {
                let mut content = column![
                    row![
                        text(format!("Changes · {}", self.changes.len())).size(14),
                        space::horizontal(),
                        quiet(
                            if self.follow { "Following" } else { "Follow" },
                            Message::ToggleFollow
                        )
                    ]
                    .align_y(iced::Center),
                    icon_label(
                        "difference",
                        "View all changes",
                        Message::Layout(Layout::Group)
                    )
                    .width(Fill)
                ]
                .spacing(12);
                if self.changes.is_empty() {
                    content = content.push(
                        text(if let Some(error) = &self.change_error {
                            error.as_str()
                        } else if self.change_baseline.is_none() {
                            "Taking project snapshot…"
                        } else {
                            "No changes since opening."
                        })
                        .size(12)
                        .color(color(palette::SECONDARY)),
                    );
                }
                let entries = column(
                    self.changes
                        .iter()
                        .map(|change| self.change_row(change, true)),
                )
                .spacing(2)
                .width(Fill);
                content = content.push(scrollable(entries).style(scrollbar_style).height(Fill));
                container(content).padding([10, 12]).height(Fill).into()
            }
        };
        container(panel)
            .width(self.sidebar_width)
            .height(Fill)
            .style(|_| chrome(palette::SIDEBAR))
            .into()
    }

    pub(crate) fn agent_launchers(&self) -> Vec<(String, String)> {
        let mut launchers = self.settings.launchers();
        for agent in &self.discovered_agents {
            if !launchers.iter().any(|(id, _)| id == &agent.id) {
                launchers.push((agent.id.clone(), agent.name.clone()));
            }
        }
        launchers
    }

    fn agent_request(&self, id: &str) -> Result<agents::Launch, String> {
        let detected = self.discovered_agents.iter().find(|agent| agent.id == id);
        let launch = self
            .settings
            .launch(id)
            .or_else(|error| detected.map(agents::Launch::discovered).ok_or(error))?;
        Ok(if let Some(agent) = detected {
            launch.resolved(&agent.path)
        } else {
            launch
        })
    }

    fn agent_menu_view(&self) -> Element<'_, Message> {
        let header = row![
            text("Add agent session").size(14),
            space::horizontal(),
            sidebar_button("refresh", "Rescan CLI installations", Message::ScanAgents)
        ]
        .align_y(iced::Center);
        let mut rows = column![].spacing(4);
        if self.scanning_agents {
            rows = rows.push(
                text("Scanning command paths and installed CLI packages…")
                    .size(12)
                    .color(color(palette::SECONDARY)),
            );
        }
        if self.discovered_agents.is_empty() && !self.scanning_agents {
            rows = rows.push(
                text("No supported agent CLI found. Configure a custom command in Agent settings.")
                    .size(12)
                    .color(color(palette::SECONDARY)),
            );
        }
        for agent in &self.discovered_agents {
            let detail = column![
                text(&agent.name)
                    .size(13)
                    .width(Fill)
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
                text(&agent.command)
                    .width(Fill)
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                    .font(MONO)
                    .size(12)
                    .color(color(palette::SECONDARY)),
                text(agent.path.to_string_lossy())
                    .width(Fill)
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                    .font(MONO)
                    .size(11)
                    .color(color(palette::SECONDARY))
            ]
            .spacing(4)
            .width(Fill);
            rows = rows.push(
                button(
                    row![icons::agent(&agent.id, &agent.name, 20), detail]
                        .spacing(8)
                        .align_y(iced::Center),
                )
                .padding(8)
                .width(Fill)
                .style(|_, status| control_style(status, false))
                .on_press(Message::Launch(Launch::Agent(agent.id.clone()))),
            );
        }
        container(
            column![
                header,
                text("Each selection opens a new tab. Existing sessions keep running.")
                    .size(12)
                    .width(Fill)
                    .color(color(palette::SECONDARY)),
                scrollable(rows)
                    .height(Fill)
                    .width(Fill)
                    .direction(scrollable::Direction::Vertical(
                        scrollable::Scrollbar::new()
                            .width(8)
                            .scroller_width(6)
                            .spacing(6),
                    ))
                    .style(scrollbar_style),
                quiet(
                    "Agent settings",
                    Message::Settings(settings::Action::Page(settings::Page::Launchers))
                )
            ]
            .spacing(12),
        )
        .padding(12)
        .width(420)
        .height(420)
        .style(|_| {
            surface(palette::PANEL).border(
                iced::border::rounded(10)
                    .color(color(palette::BORDER))
                    .width(1),
            )
        })
        .into()
    }

    fn runtime_panel(&self) -> Element<'_, Message> {
        let ready = self
            .agent_paths
            .values()
            .filter(|path| path.is_some())
            .count();
        let header = row![
            column![
                text("Runtime").size(16),
                text(if self.scanning_agents {
                    "Checking agents".into()
                } else {
                    format!("{ready} available")
                })
                .size(11)
                .color(color(palette::SECONDARY))
            ]
            .spacing(4)
            .width(Fill),
            sidebar_button(
                "refresh",
                "Refresh agents and sessions",
                Message::RuntimeRefresh
            )
        ]
        .align_y(iced::Center);
        let mut rows = column![text("Agents").size(12).color(color(palette::SECONDARY))]
            .spacing(6)
            .width(Fill);
        for (id, name) in self.agent_launchers() {
            let detected = self.agent_paths.get(&id);
            let installed = detected.is_some_and(Option::is_some);
            let installing = self.installing_agent.as_ref() == Some(&id);
            let (status, ink) = if installing {
                ("Installing", 0xd2b77b)
            } else if installed {
                ("Available", 0x8dc4aa)
            } else if detected.is_none() {
                ("Checking", palette::SECONDARY)
            } else {
                ("Not found", palette::SECONDARY)
            };
            let can_install = self.settings.can_install(&id);
            let action = if installed {
                Message::Launch(Launch::Agent(id.clone()))
            } else if can_install {
                Message::InstallAgent(id.clone())
            } else {
                Message::Settings(settings::Action::Page(settings::Page::Launchers))
            };
            let label = if installed {
                "Start"
            } else if can_install {
                "Install"
            } else {
                "Set path"
            };
            let control = button(text(if installing { "…" } else { label }).size(11))
                .padding([4, 8])
                .on_press_maybe((!installing && detected.is_some()).then_some(action))
                .style(|_, status| control_style(status, false));
            rows = rows.push(
                container(
                    row![
                        column![
                            text(name).size(13).width(Fill),
                            text(status).size(11).color(color(ink)).width(Fill)
                        ]
                        .spacing(4)
                        .width(Fill),
                        control
                    ]
                    .spacing(8)
                    .align_y(iced::Center),
                )
                .padding([8, 8])
                .width(Fill)
                .style(|_| {
                    surface(palette::PANEL).border(
                        iced::border::rounded(8)
                            .color(color(palette::DIVIDER))
                            .width(1),
                    )
                }),
            );
        }
        let mut sessions = column![
            row![
                text("Sessions").size(12).color(color(palette::SECONDARY)),
                space::horizontal(),
                icon_button(
                    "plus",
                    "New Runtime shell",
                    Message::RuntimeOperation(RuntimeOperation::Shell(None))
                )
            ]
            .align_y(iced::Center)
        ]
        .spacing(8)
        .width(Fill);
        let mut count = 0;
        if let Some(inventory) = &self.inventory {
            for workspace in &inventory.workspaces {
                sessions = sessions.push(
                    text(&workspace.label)
                        .size(11)
                        .color(color(palette::SECONDARY))
                        .width(Fill),
                );
                for tab in inventory
                    .tabs
                    .iter()
                    .filter(|tab| tab.workspace_id == workspace.workspace_id)
                {
                    count += 1;
                    let focused = tab.focused;
                    let label = row![
                        icon("terminal", 16),
                        column![
                            text(&tab.label).size(12).width(Fill),
                            text(format!("{} panes · {}", tab.pane_count, tab.agent_status))
                                .size(11)
                                .color(color(palette::SECONDARY))
                                .width(Fill)
                        ]
                        .spacing(4)
                        .width(Fill)
                    ];
                    let menu = Message::RuntimeTabMenu(tab.tab_id.clone());
                    sessions = sessions.push(
                        mouse_area(
                            row![
                                button(label.spacing(8).align_y(iced::Center))
                                    .padding(8)
                                    .width(Fill)
                                    .style(move |_, status| control_style(status, focused))
                                    .on_press(Message::RuntimeOperation(RuntimeOperation::Focus(
                                        tab.tab_id.clone(),
                                    ))),
                                icon_button("more_horiz", "Manage Runtime tab", menu.clone()),
                            ]
                            .align_y(iced::Center),
                        )
                        .on_right_press(menu),
                    );
                }
            }
        }
        if count == 0 {
            sessions = sessions.push(
                text(if self.polling_runtime {
                    "Connecting to Runtime"
                } else {
                    "Open a Runtime to start a session"
                })
                .size(12)
                .color(color(palette::SECONDARY))
                .width(Fill),
            );
        }
        let content = column![
            rows,
            container(space::horizontal())
                .height(1)
                .width(Fill)
                .style(|_| surface(palette::DIVIDER)),
            sessions,
            icon_label("terminal", "Open Runtime", Message::Launch(Launch::Runtime)).width(Fill),
            text("Missing agents install only after confirmation")
                .size(11)
                .color(color(palette::SECONDARY))
                .width(Fill),
        ]
        .spacing(16)
        .width(Fill);
        container(
            column![
                header,
                scrollable(content)
                    .direction(scrollable::Direction::Vertical(
                        scrollable::Scrollbar::new()
                            .width(8)
                            .scroller_width(6)
                            .spacing(8),
                    ))
                    .style(scrollbar_style)
                    .width(Fill)
                    .height(Fill),
            ]
            .spacing(12)
            .width(Fill)
            .height(Fill),
        )
        .padding(12)
        .width(Fill)
        .height(Fill)
        .clip(true)
        .into()
    }

    fn terminal_view(&self) -> Element<'_, Message> {
        let terminal = self
            .terminals
            .iter()
            .find(|session| Some(session.id) == self.active);
        let mut tabs = row![].align_y(iced::Center).spacing(4);
        for session in &self.terminals {
            let selected = self.active == Some(session.id);
            let tab = icon_label(
                "terminal",
                &format!(
                    "{}{}",
                    session.title,
                    if session.ended { " · stopped" } else { "" }
                ),
                Message::SelectTerminal(session.id),
            )
            .style(move |_, status| control_style(status, selected));
            tabs = tabs.push(row![tab, quiet("×", Message::CloseTerminal(session.id))]);
        }
        let toolbar = row![
            scrollable(tabs)
                .width(Fill)
                .style(scrollbar_style)
                .direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::new().width(7).scroller_width(6)
                )),
            icon_button(
                "terminal",
                "New shell or Runtime",
                Message::Menu(Menu::Launch)
            ),
            icon_button("plus", "Add agent session", Message::Menu(Menu::Agents)),
            text(match terminal {
                Some(session) if session.ended => "Stopped",
                Some(_) => "Connected",
                None => "No session",
            })
            .size(12)
            .color(color(if terminal.is_some_and(|session| !session.ended) {
                0x63d6af
            } else {
                palette::SECONDARY
            })),
        ]
        .align_y(iced::Center);
        let mut pane = column![
            container(toolbar)
                .height(40)
                .padding([4, 8])
                .width(Fill)
                .style(|_| chrome(palette::SIDEBAR))
        ]
        .height(Fill);
        if let Some(session) = terminal {
            if session.ended {
                let message = match session.exit_code {
                    Some(0) => "Session finished. Terminal output is preserved.".to_owned(),
                    Some(code) => format!(
                        "Process exited with code {code}. See terminal output for the error."
                    ),
                    None => {
                        "Session stopped unexpectedly. See terminal output for details.".to_owned()
                    }
                };
                pane = pane.push(
                    container(
                        row![
                            text(message).size(12).width(Fill),
                            quiet("Restart", Message::RestartTerminal(session.id)),
                            quiet("Close", Message::CloseTerminal(session.id)),
                        ]
                        .spacing(8)
                        .align_y(iced::Center),
                    )
                    .padding([8, 10])
                    .width(Fill)
                    .style(|_| surface(0x30272b)),
                );
            }
            let view: Element<'_, iced_term::Event> = TerminalView::show(&session.terminal);
            let (history, offset) = session.terminal.scrollback();
            let history = history.min(i32::MAX as usize) as i32;
            let offset = offset.min(history as usize) as i32;
            let id = session.id;
            let bar = iced::widget::vertical_slider(0..=history.max(1), offset, move |value| {
                Message::TerminalScroll(id, value)
            })
            .width(8)
            .height(Fill)
            .style(side_slider_style);
            let scrollbar: Element<'_, Message> = if history > 0 {
                bar.into()
            } else {
                space::horizontal().width(8).into()
            };
            pane.push(
                row![
                    container(view.map(Message::Terminal))
                        .width(Fill)
                        .height(Fill),
                    scrollbar
                ]
                .width(Fill)
                .height(Fill),
            )
            .into()
        } else {
            pane.push(
                container(
                    column![
                        text("No sessions open").size(14),
                        row![
                            icon_label("plus", "Add agent", Message::Menu(Menu::Agents)),
                            quiet("New terminal", Message::Menu(Menu::Launch)),
                        ]
                        .spacing(8)
                        .align_y(iced::Center),
                    ]
                    .spacing(12)
                    .align_x(iced::Center),
                )
                .center(Fill),
            )
            .into()
        }
    }

    fn menu_view(&self, menu: Menu) -> Element<'_, Message> {
        if menu == Menu::Agents {
            return self.agent_menu_view();
        }
        if matches!(menu, Menu::EditorFiles | Menu::EditorPath) {
            return self.editor_menu(menu);
        }
        let mut actions = Vec::new();
        let mut add = |label: &str, action| actions.push((label.to_owned(), action));
        match menu {
            Menu::File => {
                add("Home", Message::Home);
                add("Git clone…", Message::ShowClone);
                add("Delete previous versions…", Message::Cleanup);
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
                add(
                    "Group changes          Ctrl+5",
                    Message::Layout(Layout::Group),
                );
                add("Editor terminal            Ctrl+`", Message::EditorTerminal);
                add(
                    "Enlarge window          Ctrl+plus",
                    Message::WindowAction(WindowAction::Scale(1.1)),
                );
                add(
                    "Shrink window            Ctrl+minus",
                    Message::WindowAction(WindowAction::Scale(1.0 / 1.1)),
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
                if let Some(path) = &self.tree.selected {
                    if self.project.as_ref() != Some(path) {
                        add("Rename…", Message::RenameEntry);
                        add("Move to folder…", Message::ChooseMoveFolder);
                        add(
                            "Copy relative path",
                            Message::CopyRelativePath(path.clone()),
                        );
                        add("Delete…  Shift+Delete", Message::DeleteEntry);
                    }
                    add("Copy path", Message::CopyFilePath(path.clone()));
                    add("Collapse folders", Message::CollapseFolders);
                    add(
                        "Reveal in File Explorer",
                        Message::RevealInExplorer(path.clone()),
                    );
                }
            }
            Menu::RuntimeTab => {
                if let Some(tab) = self
                    .runtime_menu_tab
                    .as_deref()
                    .and_then(|id| self.runtime_tab(id))
                {
                    add(
                        "Focus tab",
                        Message::RuntimeOperation(RuntimeOperation::Focus(tab.tab_id.clone())),
                    );
                    add(
                        "New tab",
                        Message::RuntimeOperation(RuntimeOperation::Shell(Some(
                            tab.workspace_id.clone(),
                        ))),
                    );
                    add("Rename tab…", Message::RuntimeRename(tab.tab_id.clone()));
                    add("Close tab…", Message::RuntimeClose(tab.tab_id.clone()));
                }
            }
            Menu::Agents | Menu::EditorFiles | Menu::EditorPath => {}
            Menu::Launch => {
                add("PowerShell", Message::Launch(Launch::Shell));
                add("Runtime", Message::Launch(Launch::Runtime));
                add(
                    "Agent shell",
                    Message::RuntimeOperation(RuntimeOperation::Shell(None)),
                );
                // Discovered agents (standalone terminal tab)
                for agent in &self.discovered_agents {
                    add(
                        &format!("{} · {}", agent.name, agent.command),
                        Message::Launch(Launch::Agent(agent.id.clone())),
                    );
                }
                // "Run in Runtime" entries only for agents not already discovered above
                for (family, label) in [
                    ("codex", "Codex in Runtime"),
                    ("opencode", "OpenCode in Runtime"),
                    ("claude", "Claude Code in Runtime"),
                    ("agy", "Antigravity in Runtime"),
                ] {
                    if !self.discovered_agents.iter().any(|a| a.id == family) {
                        add(label, Message::Launch(Launch::Managed(family)));
                    }
                }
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
        .width(250);
        let items: Element<'_, Message> = if menu == Menu::Launch {
            scrollable(items)
                .direction(scrollable::Direction::Vertical(
                    scrollable::Scrollbar::new()
                        .width(8)
                        .scroller_width(6)
                        .spacing(6),
                ))
                .style(scrollbar_style)
                .height(350)
                .into()
        } else {
            items.into()
        };
        container(items)
            .padding(6)
            .style(|_| {
                surface(palette::PANEL).border(
                    iced::border::rounded(10)
                        .color(color(palette::BORDER))
                        .width(1),
                )
            })
            .into()
    }
}

fn terminal_paste_bytes(payload: &str) -> Vec<u8> {
    let clean: String = payload
        .chars()
        .filter(|ch| !ch.is_control() || matches!(ch, '\n' | '\t'))
        .collect();
    format!("\x1b[200~{clean}\x1b[201~").into_bytes()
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

fn menu_button(
    label: &'static str,
    menu: Menu,
    selected: bool,
) -> button::Button<'static, Message> {
    quiet(label, Message::Menu(menu))
        .padding([4, 8])
        .style(move |_, status| control_style(status, selected))
}

fn quiet<'a>(label: impl Into<String>, message: Message) -> button::Button<'a, Message> {
    button(text(label.into()).size(13))
        .padding([5, 8])
        .style(|_, status| control_style(status, false))
        .on_press(message)
}

pub(crate) fn control_style(status: button::Status, selected: bool) -> button::Style {
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: (selected || hovered).then(|| {
            color(if selected {
                palette::ACTIVE
            } else {
                palette::HOVER
            })
            .into()
        }),
        text_color: color(if matches!(status, button::Status::Disabled) {
            palette::MUTED
        } else {
            palette::TEXT
        }),
        border: iced::border::rounded(6)
            .width(if selected { 1 } else { 0 })
            .color(color(palette::BORDER)),
        ..Default::default()
    }
}

fn icon_label<'a>(glyph: &str, label: &str, action: Message) -> button::Button<'a, Message> {
    button(
        row![icon(glyph, 16), text(label.to_owned()).size(13)]
            .spacing(7)
            .align_y(iced::Center),
    )
    .padding([4, 6])
    .style(|_, status| control_style(status, false))
    .on_press(action)
}

fn icon_button<'a>(glyph: &str, label: &'static str, action: Message) -> Element<'a, Message> {
    iced::widget::tooltip(
        button(icons::toolbar(glyph, 16))
            .padding(5)
            .style(|_, status| control_style(status, false))
            .on_press(action),
        text(label).size(12),
        iced::widget::tooltip::Position::Bottom,
    )
    .gap(6)
    .padding(7)
    .delay(std::time::Duration::from_millis(350))
    .snap_within_viewport(true)
    .style(tooltip_style)
    .into()
}

pub(crate) fn tooltip_style(_: &Theme) -> container::Style {
    surface(palette::HOVER).color(color(palette::TEXT)).border(
        iced::border::rounded(6)
            .color(color(palette::BORDER))
            .width(1),
    )
}

fn window_control(
    action: WindowAction,
    maximized: bool,
    hovered: bool,
) -> Element<'static, Message> {
    let fill = match action {
        WindowAction::Close => 0xff5f57,
        WindowAction::Minimize => 0xffbd2e,
        WindowAction::Maximize => 0x28c841,
        _ => 0x555760,
    };
    let dot = iced::widget::svg(iced::widget::svg::Handle::from_memory(
        format!(
            "<svg xmlns='http://www.w3.org/2000/svg' width='12' height='12' viewBox='0 0 12 12'><circle cx='6' cy='6' r='6' fill='#{fill:06x}'/></svg>"
        )
        .into_bytes(),
    ))
    .width(12)
    .height(12);
    let symbol = match action {
        WindowAction::Close => "<path d='M9.5 9.5l5 5m0-5l-5 5'/>",
        WindowAction::Minimize => "<path d='M9 12h6'/>",
        WindowAction::Maximize if maximized => {
            "<path d='M9 9l2.5 2.5m-2.5 0h2.5V9M15 15l-2.5-2.5m2.5 0h-2.5V15'/>"
        }
        WindowAction::Maximize => {
            "<path d='M9 11.5V9h2.5M9 9l2.5 2.5M15 12.5V15h-2.5M15 15l-2.5-2.5'/>"
        }
        _ => "",
    };
    // Omit the paths entirely when idle: SVG color filtering does not hide them
    // reliably with an alpha-zero color on every renderer.
    let symbol = if hovered { symbol } else { "" };
    let symbol = iced::widget::svg(iced::widget::svg::Handle::from_memory(
        format!(
            "<svg xmlns='http://www.w3.org/2000/svg' width='24' height='24' viewBox='0 0 24 24'><g fill='none' stroke='#352a20' stroke-width='1' stroke-linecap='square' stroke-linejoin='miter'>{symbol}</g></svg>"
        )
        .into_bytes(),
    ))
    .width(24)
    .height(24);
    iced::widget::tooltip(
        button(stack![container(dot).center(24), symbol])
            .padding(0)
            .width(24)
            .height(24)
            .on_press(Message::WindowAction(action))
            .style(|_, _| button::Style {
                background: None,
                text_color: color(palette::TEXT),
                ..Default::default()
            }),
        text(match action {
            WindowAction::Close => "Close",
            WindowAction::Minimize => "Minimize",
            WindowAction::Maximize => "Maximize / restore",
            _ => "",
        })
        .size(12),
        iced::widget::tooltip::Position::Bottom,
    )
    .gap(4)
    .padding(6)
    .delay(std::time::Duration::from_millis(350))
    .snap_within_viewport(true)
    .style(tooltip_style)
    .into()
}

fn resize_frame<'a>(
    content: Element<'a, Message>,
    maximized: bool,
    home: bool,
) -> Element<'a, Message> {
    use iced::{mouse::Interaction as I, window::Direction as D};
    if maximized {
        return content;
    }
    let edge = |direction, cursor, width, height| {
        mouse_area(container(space::horizontal()).width(width).height(height))
            .interaction(cursor)
            .on_press(Message::WindowAction(WindowAction::Resize(direction)))
    };
    let top = row![
        edge(D::NorthWest, I::ResizingDiagonallyDown, 12.into(), 5.into()),
        edge(D::North, I::ResizingVertically, Fill, 5.into()),
        edge(D::NorthEast, I::ResizingDiagonallyUp, 12.into(), 5.into())
    ];
    let middle = row![
        edge(D::West, I::ResizingHorizontally, 5.into(), Fill),
        content,
        edge(D::East, I::ResizingHorizontally, 5.into(), Fill)
    ]
    .height(Fill);
    let bottom = row![
        edge(D::SouthWest, I::ResizingDiagonallyUp, 12.into(), 5.into()),
        edge(D::South, I::ResizingVertically, Fill, 5.into()),
        edge(D::SouthEast, I::ResizingDiagonallyDown, 12.into(), 5.into())
    ];
    container(column![top, middle, bottom].height(Fill))
        .style(move |_| {
            if home {
                container::Style::default()
            } else {
                surface(palette::BACKGROUND)
            }
        })
        .into()
}

fn compact_git_label(label: &str, columns: usize, keep_tail: bool) -> String {
    let length = label.chars().count();
    if length <= columns {
        return label.to_owned();
    }
    if keep_tail {
        let tail: String = label.chars().skip(length - columns + 1).collect();
        format!("…{tail}")
    } else {
        let mut prefix: String = label.chars().take(columns - 1).collect();
        prefix.push('…');
        prefix
    }
}

fn sidebar_button<'a>(glyph: &str, label: &'static str, action: Message) -> Element<'a, Message> {
    iced::widget::tooltip(
        button(icons::toolbar(glyph, 17))
            .padding(4)
            .style(|_, status| control_style(status, false))
            .on_press(action),
        text(label).size(12),
        iced::widget::tooltip::Position::Bottom,
    )
    .gap(6)
    .padding(7)
    .delay(std::time::Duration::from_millis(350))
    .snap_within_viewport(true)
    .style(tooltip_style)
    .into()
}

fn share(fraction: f32) -> iced::Length {
    iced::Length::FillPortion((fraction.clamp(0.05, 0.95) * 1000.).round() as u16)
}

fn resize_fraction(start: f32, delta: f32, span: f32) -> f32 {
    if !span.is_finite() || span <= 0. || !delta.is_finite() {
        return start;
    }
    let minimum = (120. / span).clamp(0.1, 0.45);
    (start + delta / span).clamp(minimum, 1. - minimum)
}

fn side_slider_style(
    theme: &Theme,
    status: iced::widget::slider::Status,
) -> iced::widget::slider::Style {
    let mut style = iced::widget::slider::default(theme, status);
    style.rail.width = 2.;
    style.rail.backgrounds = (
        color(palette::DIVIDER).into(),
        color(palette::DIVIDER).into(),
    );
    style.handle.shape = iced::widget::slider::HandleShape::Rectangle {
        width: 24,
        border_radius: 3.into(),
    };
    style.handle.background = color(if matches!(status, iced::widget::slider::Status::Active) {
        palette::SCROLL_THUMB
    } else {
        palette::MUTED
    })
    .into();
    style.handle.border_width = 0.;
    style
}

fn scrollbar_style(theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let mut style = scrollable::default(theme, status);
    let active = !matches!(status, scrollable::Status::Active { .. });
    for rail in [&mut style.vertical_rail, &mut style.horizontal_rail] {
        rail.background = Some(color(palette::FIELD).into());
        rail.scroller.background = color(if active {
            palette::MUTED
        } else {
            palette::SCROLL_THUMB
        })
        .into();
        rail.scroller.border = iced::border::rounded(3);
    }
    style.gap = Some(color(palette::FIELD).into());
    style
}

fn color(rgb: u32) -> Color {
    Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

fn surface(rgb: u32) -> container::Style {
    container::Style::default().background(color(rgb))
}

fn page_chrome(home: bool) -> container::Style {
    if home {
        container::Style::default().background(color(palette::SIDEBAR).scale_alpha(0.06))
    } else {
        chrome(palette::SIDEBAR)
    }
}

fn chrome(rgb: u32) -> container::Style {
    container::Style::default().background(color(rgb).scale_alpha(0.58))
}

fn theme(_: &App) -> Theme {
    Theme::custom(
        "Kestrel",
        iced::theme::Palette {
            background: color(palette::BACKGROUND),
            text: color(palette::TEXT),
            primary: color(palette::ACTIVE),
            success: color(0x76b894),
            warning: color(0xe0b970),
            danger: color(0xdc727e),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_paste_strips_control_keys_and_leaves_submission_to_the_user() {
        assert_eq!(
            terminal_paste_bytes("first\r\n\tsecond\x1b\u{7}"),
            b"\x1b[200~first\n\tsecond\x1b[201~"
        );
    }

    #[test]
    fn a_confirmed_reload_supersedes_an_older_background_read() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("reload.txt");
        fs::write(&path, "original").unwrap();
        let mut document = Document::open(path.clone()).unwrap();
        let id = document.id;
        document.read_version = 2;
        document.refreshing = true;
        let mut app = App {
            documents: vec![document],
            active_document: Some(path.clone()),
            ..App::default()
        };
        drop(app.update(Message::FileRead(
            path.clone(),
            id,
            1,
            None,
            Ok("stale read".into()),
        )));
        assert_eq!(app.documents[0].content.text(), "original");
        assert!(app.documents[0].refreshing);
        drop(app.update(Message::FileRead(
            path,
            id,
            2,
            Some("original".into()),
            Ok("newest read".into()),
        )));
        assert_eq!(app.documents[0].content.text(), "newest read");
        assert!(!app.documents[0].refreshing);
    }

    #[test]
    fn runtime_installs_from_the_embedded_binary() {
        assert!(RUNTIME.starts_with(b"MZ"));
        let mut slot = None;
        let runtime = get_runtime(&mut slot).unwrap();
        assert!(
            runtime.exe.is_file(),
            "the staged runtime binary must exist at {}",
            runtime.exe.display()
        );
        assert!(
            runtime
                .exe
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("runtime-")),
            "the staged runtime must use the content-stamped name"
        );
    }

    #[test]
    fn runtime_tab_menu_renames_the_clicked_tab_instead_of_the_focused_tab() {
        let mut app = App {
            inventory: Some(runtime::RuntimeInventory {
                tabs: [("first", "Active", true), ("second", "Background", false)]
                    .map(|(id, label, focused)| runtime::RuntimeTab {
                        tab_id: id.into(),
                        workspace_id: "workspace".into(),
                        label: label.into(),
                        pane_count: 1,
                        focused,
                        agent_status: "idle".into(),
                    })
                    .to_vec(),
                workspaces: Vec::new(),
            }),
            ..App::default()
        };
        drop(app.update(Message::RuntimeTabMenu("second".into())));
        assert_eq!(app.menu, Some(Menu::RuntimeTab));
        assert_eq!(app.runtime_menu_tab.as_deref(), Some("second"));
        drop(app.update(Message::RuntimeRename("second".into())));
        assert_eq!(
            app.runtime_rename,
            Some(("second".into(), "Background".into()))
        );
        drop(app.update(Message::RuntimeRenameEdit("Renamed".into())));
        drop(app.update(Message::RuntimeRenameCancel));
        assert!(app.runtime_rename.is_none());
        assert_eq!(app.runtime_tab("second").unwrap().label, "Background");
    }
    use std::thread;
    use std::time::Instant;

    #[test]
    fn failed_agent_keeps_its_tab_and_does_not_close_other_sessions() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = App::default();
        for id in [41, 42] {
            let settings = iced_term::settings::Settings {
                backend: BackendSettings {
                    program: std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap())
                        .join("System32/cmd.exe")
                        .to_string_lossy()
                        .into_owned(),
                    args: vec!["/D".into(), "/Q".into(), "/C".into(), "exit /b 17".into()],
                    env: HashMap::new(),
                    working_directory: Some(directory.path().to_owned()),
                },
                ..iced_term::settings::Settings::default()
            };
            app.terminals.push(Session {
                id,
                title: format!("Agent {id}"),
                terminal: Terminal::new(id, settings).unwrap(),
                runtime: false,
                agent: Some("test-agent".into()),
                ended: false,
                exit_code: None,
                launch: Launch::Shell,
            });
        }
        app.active = Some(41);
        for event in [
            iced_term::AlacrittyEvent::ChildExit(17),
            iced_term::AlacrittyEvent::Exit,
        ] {
            drop(app.update(Message::Terminal(iced_term::Event::BackendCall(
                41,
                iced_term::BackendCommand::ProcessAlacrittyEvent(event),
            ))));
        }
        assert_eq!(app.terminals.len(), 2);
        assert_eq!(app.active, Some(41));
        assert!(app.terminals[0].ended);
        assert_eq!(app.terminals[0].exit_code, Some(17));
        assert_eq!(app.terminals[0].terminal.id, 41);
        assert!(!app.terminals[1].ended);
        drop(app.update(Message::CloseTerminal(41)));
        assert_eq!(app.active, Some(42));
        assert_eq!(app.terminals.len(), 1);
    }

    #[test]
    fn resize_handles_keep_panes_visible_and_stop_after_release() {
        assert_eq!(resize_fraction(0.5, 1000., 600.), 0.8);
        assert_eq!(resize_fraction(0.5, -1000., 600.), 0.2);
        assert_eq!(resize_fraction(0.5, 10., 0.), 0.5);
        let mut app = App::default();
        drop(app.update(Message::BeginResize(ResizeTarget::Sidebar)));
        drop(app.update(Message::PointerMoved(iced::Point::new(1000., 0.))));
        assert_eq!(app.sidebar_width, 500.);
        drop(app.update(Message::EndResize));
        drop(app.update(Message::PointerMoved(iced::Point::new(0., 0.))));
        assert_eq!(app.sidebar_width, 500.);
    }

    #[test]
    fn editor_tabs_keep_unsaved_buffers_and_per_file_history() {
        let directory = tempfile::tempdir().unwrap();
        let first = directory.path().join("first.rs");
        let second = directory.path().join("second.rs");
        fs::write(&first, "fn first() {}\n").unwrap();
        fs::write(&second, "fn second() {}\n").unwrap();
        let mut app = App::default();
        drop(app.update(Message::OpenFile(first.clone())));
        drop(app.update(Message::Edit(
            text_editor::Action::Edit(text_editor::Edit::Insert('x')),
            10,
        )));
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
    fn explorer_rename_and_drop_keep_unsaved_tabs_and_refuse_collisions() {
        let directory = tempfile::tempdir().unwrap();
        let root = PathBuf::from(runtime::display_path(
            &fs::canonicalize(directory.path()).unwrap(),
        ));
        let source = root.join("before.txt");
        let renamed = root.join("after.txt");
        let destination = root.join("folder");
        let moved = destination.join("after.txt");
        fs::create_dir(&destination).unwrap();
        fs::write(&source, "saved").unwrap();
        let mut app = App {
            project: Some(root.clone()),
            tree: project::Tree::open(&root).unwrap(),
            ..App::default()
        };
        drop(app.update(Message::OpenFile(source.clone())));
        drop(app.update(Message::Edit(
            text_editor::Action::Edit(text_editor::Edit::Insert('x')),
            10,
        )));
        let buffer = app.active_file().unwrap().content.text();
        drop(app.update(Message::EntryMenu(source.clone())));
        drop(app.update(Message::RenameEntry));
        drop(app.update(Message::EntryName("after.txt".into())));
        drop(app.update(Message::CreateEntry));
        assert!(!source.exists());
        assert_eq!(app.active_document.as_ref(), Some(&renamed));
        fs::write(&moved, "existing").unwrap();
        drop(app.update(Message::MoveEntryTo(
            root.clone(),
            renamed.clone(),
            destination.clone(),
        )));
        assert_eq!(fs::read_to_string(&moved).unwrap(), "existing");
        assert!(renamed.exists());
        fs::remove_file(&moved).unwrap();
        drop(app.update(Message::BeginEntryDrag(renamed.clone(), false)));
        drop(app.update(Message::PointerMoved(iced::Point::new(30., 30.))));
        drop(app.update(Message::EntryHover(
            destination.clone(),
            true,
            DropZone::Into,
        )));
        drop(app.update(Message::PointerReleased));
        assert!(!renamed.exists());
        assert_eq!(app.active_document.as_ref(), Some(&moved));
        assert_eq!(app.active_file().unwrap().content.text(), buffer);
        assert!(app.active_file().unwrap().dirty);
        assert_eq!(fs::read_to_string(&moved).unwrap(), "saved");
        let sibling = root.join("sibling.txt");
        fs::write(&sibling, "").unwrap();
        drop(app.update(Message::BeginEntryDrag(moved.clone(), false)));
        drop(app.update(Message::PointerMoved(iced::Point::new(100., 100.))));
        drop(app.update(Message::EntryHover(sibling.clone(), false, DropZone::Above)));
        assert_eq!(app.drop_zone(&sibling), Some(DropZone::Above));
        drop(app.update(Message::PointerReleased));
        assert!(!moved.exists());
        assert_eq!(app.active_document.as_ref(), Some(&renamed));
    }

    #[test]
    fn svg_image_source_round_trip_preserves_unsaved_buffer() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("logo.SVG");
        let original = r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16"/></svg>"#;
        fs::write(&path, original).unwrap();
        let mut app = App::default();
        drop(app.update(Message::OpenFile(path.clone())));
        assert!(matches!(
            app.active_file().unwrap().preview,
            Some(preview::Preview::Svg(_))
        ));
        drop(app.update(Message::SvgSource));
        drop(app.update(Message::Edit(
            text_editor::Action::Edit(text_editor::Edit::Insert(' ')),
            10,
        )));
        let edited = app.active_file().unwrap().content.text();
        let id = app.active_file().unwrap().id;
        assert!(app.active_file().unwrap().dirty);
        drop(app.update(Message::SvgImage));
        assert!(matches!(
            app.active_file().unwrap().preview,
            Some(preview::Preview::Svg(_))
        ));
        drop(app.update(Message::SvgSource));
        let file = app.active_file().unwrap();
        assert!(file.preview.is_none() && file.dirty);
        assert_eq!(file.id, id);
        assert_eq!(file.content.text(), edited);
        assert_eq!(fs::read_to_string(path).unwrap(), original);
    }

    #[test]
    fn unknown_file_can_switch_between_paged_hex_and_text() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("sample.unknown");
        fs::write(&path, [0xff; 5000]).unwrap();
        let mut app = App::default();
        drop(app.update(Message::OpenFile(path)));
        drop(app.update(Message::PreviewPage(true)));
        assert_eq!(
            app.active_file()
                .unwrap()
                .preview
                .as_ref()
                .unwrap()
                .page_mode(),
            Some((4096, false))
        );
        drop(app.update(Message::TogglePreviewEncoding));
        assert_eq!(
            app.active_file()
                .unwrap()
                .preview
                .as_ref()
                .unwrap()
                .page_mode(),
            Some((4096, true))
        );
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
