use crate::{
    App, Element, Fill, MONO, Message, ResizeTarget, Task, color, diagnostics, quiet, surface,
};
use iced::advanced::text::highlighter::{Format, Highlighter};
use iced::widget::{
    button, column, container, row, scrollable, space, text, text_editor, text_input,
};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::VecDeque;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

const FILE_LIMIT: u64 = 2 * 1024 * 1024;
const EDITOR_LINE: f32 = 19.0;

#[derive(Clone, PartialEq)]
struct HighlightSettings {
    syntax: iced::highlighter::Settings,
    hit: Option<(usize, Range<usize>)>,
}

struct EditorHighlighter {
    syntax: iced::highlighter::Highlighter,
    settings: HighlightSettings,
}

impl Highlighter for EditorHighlighter {
    type Settings = HighlightSettings;
    type Highlight = Format<iced::Font>;
    type Iterator<'a> = Box<dyn Iterator<Item = (Range<usize>, Self::Highlight)> + 'a>;

    fn new(settings: &Self::Settings) -> Self {
        Self {
            syntax: iced::highlighter::Highlighter::new(&settings.syntax),
            settings: settings.clone(),
        }
    }

    fn update(&mut self, settings: &Self::Settings) {
        if self.settings.syntax != settings.syntax {
            self.syntax.update(&settings.syntax);
        } else if let Some(line) = self
            .settings
            .hit
            .iter()
            .chain(&settings.hit)
            .map(|(line, _)| *line)
            .min()
        {
            self.syntax.change_line(line);
        }
        self.settings.clone_from(settings);
    }

    fn change_line(&mut self, line: usize) {
        self.syntax.change_line(line);
    }

    fn highlight_line(&mut self, line: &str) -> Self::Iterator<'_> {
        let hit = self
            .settings
            .hit
            .as_ref()
            .filter(|(index, range)| {
                *index == self.syntax.current_line() && range.end <= line.len()
            })
            .map(|(_, range)| {
                (
                    range.clone(),
                    Format {
                        color: Some(color(0xffd37f)),
                        font: Some(iced::Font {
                            weight: iced::font::Weight::Bold,
                            ..MONO
                        }),
                    },
                )
            });
        // The search match must remain visible while the search input owns focus.
        Box::new(
            self.syntax
                .highlight_line(line)
                .map(|(range, highlight)| (range, highlight.to_format()))
                .chain(hit),
        )
    }

    fn current_line(&self) -> usize {
        self.syntax.current_line()
    }
}

fn toolbar_action(
    icon: &str,
    color: u32,
    hint: impl Into<String>,
    action: Option<Message>,
) -> Element<'static, Message> {
    iced::widget::tooltip(
        button(container(crate::icons::toolbar_tinted(icon, 16, color)).center(28))
            .padding(0)
            .on_press_maybe(action)
            .style(|_, status| crate::control_style(status, false)),
        text(hint.into()).size(11),
        iced::widget::tooltip::Position::Top,
    )
    .gap(6)
    .padding(7)
    .delay(Duration::from_millis(350))
    .snap_within_viewport(true)
    .style(crate::tooltip_style)
    .into()
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum EditorCommand {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Find,
    FindNext,
    Compare,
}

struct EditorSnapshot {
    text: String,
    cursor: text_editor::Cursor,
    top: usize,
}

pub(crate) struct Document {
    pub(crate) id: u64,
    pub(crate) refreshing: bool,
    pub(crate) read_version: u64,
    pub(crate) path: PathBuf,
    pub(crate) debug_stop: Option<usize>,
    max_columns: usize,
    disk: String,
    pub(crate) content: text_editor::Content,
    pub(crate) dirty: bool,
    pub(crate) conflict: bool,
    external: Option<String>,
    top: usize,
    pub(crate) visible: usize,
    undo: VecDeque<EditorSnapshot>,
    redo: VecDeque<EditorSnapshot>,
    pub(crate) checks: Vec<diagnostics::Problem>,
    pub(crate) lint: Vec<diagnostics::Problem>,
    pub(crate) check_at: Option<Instant>,
    pub(crate) watcher: Option<RecommendedWatcher>,
    watch_changed: Arc<AtomicBool>,
}

impl Document {
    pub(crate) fn read(path: &Path) -> std::io::Result<String> {
        use std::io::Read;
        let mut bytes = Vec::new();
        fs::File::open(path)?
            .take(FILE_LIMIT + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > FILE_LIMIT || bytes.contains(&0) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Choose a text file smaller than 2 MB.",
            ));
        }
        String::from_utf8(bytes).map_err(std::io::Error::other)
    }

    pub(crate) fn open(path: PathBuf) -> std::io::Result<Self> {
        let disk = Self::read(&path)?;
        let watch_changed = Arc::new(AtomicBool::new(false));
        let changed = watch_changed.clone();
        let watched_path = path.clone();
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            if event.as_ref().map_or(true, |event| {
                event.need_rescan() || event.paths.iter().any(|path| path == &watched_path)
            }) {
                changed.store(true, Ordering::Release);
            }
        })
        .and_then(|mut watcher| {
            watcher.watch(path.parent().unwrap(), RecursiveMode::NonRecursive)?;
            Ok(watcher)
        })
        .ok();
        let content = text_editor::Content::with_text(&disk);
        let max_columns = max_columns(&disk);
        Ok(Self {
            id: {
                static NEXT: AtomicU64 = AtomicU64::new(1);
                NEXT.fetch_add(1, Ordering::Relaxed)
            },
            refreshing: false,
            read_version: 0,
            watch_changed,
            path,
            debug_stop: None,
            max_columns,
            disk,
            content,
            dirty: false,
            conflict: false,
            external: None,
            top: 0,
            visible: 1,
            undo: VecDeque::new(),
            redo: VecDeque::new(),
            checks: Vec::new(),
            lint: Vec::new(),
            check_at: Some(Instant::now()),
            watcher,
        })
    }

    pub(crate) fn debug_text(&self) -> Result<String, &'static str> {
        let stop = self
            .debug_stop
            .ok_or("Click a gutter line number or press F9 to set a debug stop.")?;
        let source = self.content.text();
        let code = code_through_line(&source, stop);
        if code.trim().is_empty() {
            return Err("There is no code through the debug stop.");
        }
        Ok(code.to_owned())
    }

    #[cfg(test)]
    pub(crate) fn refresh(&mut self, force: bool) -> std::io::Result<bool> {
        let current = Self::read(&self.path)?;
        self.apply_disk(current, force)
    }

    pub(crate) fn apply_disk(&mut self, current: String, force: bool) -> std::io::Result<bool> {
        if current == self.disk && !force {
            self.conflict = false;
            self.external = None;
            return Ok(false);
        }
        if self.dirty && !force {
            self.conflict = true;
            self.external = Some(current);
            return Ok(false);
        }
        let cursor = self.content.cursor();
        self.content = text_editor::Content::with_text(&current);
        self.jump(cursor.position.line, cursor.position.column);
        self.max_columns = max_columns(&current);
        self.debug_stop = self
            .debug_stop
            .map(|line| line.min(self.content.line_count().saturating_sub(1)));
        self.disk = current;
        self.dirty = false;
        self.conflict = false;
        self.external = None;
        self.undo.clear();
        self.redo.clear();
        self.check_at = Some(Instant::now());
        self.lint.clear();
        Ok(true)
    }

    pub(crate) fn changed_on_disk(&self) -> bool {
        self.watcher.is_none() || self.watch_changed.swap(false, Ordering::AcqRel)
    }

    pub(crate) fn save(&mut self) -> Result<(), String> {
        if !self.dirty {
            return Ok(());
        }
        let content = self.content.text();
        if let Err(error) = crate::file_safety::change(
            &self.path,
            Some(self.disk.as_bytes()),
            Some(content.as_bytes()),
        ) {
            self.conflict = true;
            return Err(error.to_string());
        }
        self.disk = content;
        self.dirty = false;
        self.conflict = false;
        Ok(())
    }

    fn snapshot(&self) -> EditorSnapshot {
        EditorSnapshot {
            text: self.content.text(),
            cursor: self.content.cursor(),
            top: self.top,
        }
    }

    fn remember(history: &mut VecDeque<EditorSnapshot>, change: EditorSnapshot) {
        history.push_back(change);
        let mut bytes = history.iter().map(|item| item.text.len()).sum::<usize>();
        while history.len() > 1 && (history.len() > 80 || bytes > 4 * FILE_LIMIT as usize) {
            if let Some(old) = history.pop_front() {
                bytes -= old.text.len();
            }
        }
    }

    pub(crate) fn edit(&mut self, action: text_editor::Action, visible: usize) {
        self.visible = visible.max(1);
        let before = action.is_edit().then(|| self.snapshot());
        let wheel = match action {
            text_editor::Action::Scroll { lines } => Some(lines),
            _ => None,
        };
        self.content.perform(action);
        let limit = self.content.line_count().saturating_sub(self.visible);
        if let Some(lines) = wheel {
            self.top = self.top.saturating_add_signed(lines as isize).min(limit);
        } else {
            self.keep_cursor_visible();
        }
        if let Some(before) = before {
            let text = self.content.text();
            if before.text != text {
                Self::remember(&mut self.undo, before);
                self.redo.clear();
                self.max_columns = max_columns(&text);
                self.debug_stop = self
                    .debug_stop
                    .map(|line| line.min(self.content.line_count().saturating_sub(1)));
                self.dirty = text != self.disk;
                self.lint.clear();
                self.check_at = Some(Instant::now() + Duration::from_millis(240));
            }
        }
    }

    fn keep_cursor_visible(&mut self) {
        let line = self.content.cursor().position.line;
        if line < self.top {
            self.top = line;
        }
        if line >= self.top + self.visible {
            self.top = line + 1 - self.visible;
        }
        self.top = self
            .top
            .min(self.content.line_count().saturating_sub(self.visible));
    }

    fn restore(&mut self, redo: bool) {
        let before = self.snapshot();
        let state = if redo {
            self.redo.pop_back()
        } else {
            self.undo.pop_back()
        };
        if let Some(state) = state {
            Self::remember(if redo { &mut self.undo } else { &mut self.redo }, before);
            self.content = text_editor::Content::with_text(&state.text);
            self.content.move_to(state.cursor);
            self.top = state.top;
            self.max_columns = max_columns(&state.text);
            self.debug_stop = self
                .debug_stop
                .map(|line| line.min(self.content.line_count().saturating_sub(1)));
            self.dirty = state.text != self.disk;
            self.lint.clear();
            self.check_at = Some(Instant::now());
        }
    }

    pub(crate) fn jump(&mut self, line: usize, column: usize) {
        let line = line.min(self.content.line_count().saturating_sub(1));
        let mut column = self.content.line(line).map_or(0, |row| {
            let mut end = column.min(row.text.len());
            while !row.text.is_char_boundary(end) {
                end -= 1;
            }
            end
        });
        if self.content.line_count() == 0 {
            column = 0;
        }
        self.content.move_to(text_editor::Cursor {
            position: text_editor::Position { line, column },
            selection: None,
        });
        self.keep_cursor_visible();
    }

    fn find(&mut self, query: &str) -> Option<text_editor::Position> {
        if query.is_empty() {
            return None;
        }
        let start = self.content.cursor().position;
        let count = self.content.line_count();
        for index in 0..=count {
            let line = (start.line + index) % count.max(1);
            let Some(row) = self.content.line(line) else {
                continue;
            };
            let offset = if index == 0 {
                start.column.min(row.text.len())
            } else {
                0
            };
            let Some(column) = row
                .text
                .get(offset..)
                .and_then(|tail| tail.find(query))
                .map(|found| found + offset)
            else {
                continue;
            };
            let hit = text_editor::Position { line, column };
            let end = text_editor::Position {
                line,
                column: column + query.len(),
            };
            // Revisit the match even if the caret was already there and the
            // user scrolled it out of view.
            if end == start {
                self.content.move_to(text_editor::Cursor {
                    position: hit,
                    selection: None,
                });
            }
            self.content.move_to(text_editor::Cursor {
                position: end,
                selection: Some(hit),
            });
            self.keep_cursor_visible();
            return Some(hit);
        }
        None
    }

    fn find_hit(&self, query: &str) -> Option<(usize, Range<usize>)> {
        let cursor = self.content.cursor();
        let start = cursor.selection?;
        let end = cursor.position;
        if query.is_empty() || start.line != end.line || end.column < start.column {
            return None;
        }
        let range = start.column..end.column;
        let row = self.content.line(start.line)?;
        (row.text.get(range.clone()) == Some(query)).then_some((start.line, range))
    }
}

fn max_columns(source: &str) -> usize {
    source
        .lines()
        .map(|line| {
            line.chars()
                .map(|c| {
                    if c == '\t' {
                        8
                    } else if c.is_ascii() {
                        1
                    } else {
                        2
                    }
                })
                .sum()
        })
        .max()
        .unwrap_or(0)
}

fn code_through_line(source: &str, stop: usize) -> &str {
    let prefix = source
        .match_indices('\n')
        .nth(stop)
        .map_or(source, |(end, _)| &source[..end]);
    prefix.strip_suffix('\r').unwrap_or(prefix)
}

impl App {
    pub(crate) fn editor_command(&mut self, command: EditorCommand) -> Task<Message> {
        self.menu = None;
        if self.settings.page.is_some() || self.home || self.active_document.is_none() {
            return Task::none();
        }
        let query = self.find.clone().unwrap_or_default();
        let Some(file) = self.active_file_mut() else {
            return Task::none();
        };
        match command {
            EditorCommand::Undo => file.restore(false),
            EditorCommand::Redo => file.restore(true),
            EditorCommand::SelectAll => file.content.perform(text_editor::Action::SelectAll),
            EditorCommand::Find => {
                self.find = Some(
                    file.content
                        .selection()
                        .filter(|value| !value.contains('\n'))
                        .unwrap_or_default(),
                );
                return iced::widget::operation::focus("code-find");
            }
            EditorCommand::FindNext => {
                if let Some(hit) = file.find(&query) {
                    let x = file
                        .content
                        .line(hit.line)
                        .and_then(|row| {
                            let prefix = row.text.get(..hit.column)?;
                            let columns = prefix.chars().fold(0usize, |column, ch| {
                                if ch == '\t' {
                                    column + 8 - column % 8
                                } else {
                                    column + 1
                                }
                            });
                            Some((columns as f32 * (13.0 * 0.6) - 60.).max(0.))
                        })
                        .unwrap_or_default();
                    self.notice = format!("Match at line {}.", hit.line + 1);
                    return iced::widget::operation::scroll_to(
                        "kestrel-code-scroll",
                        scrollable::AbsoluteOffset { x, y: 0. },
                    );
                } else if !query.is_empty() {
                    self.notice = "No matching text.".into();
                }
            }
            EditorCommand::Compare => self.compare = !self.compare,
            EditorCommand::Copy | EditorCommand::Cut => {
                if let Some(value) = file.content.selection() {
                    if matches!(command, EditorCommand::Cut) {
                        file.edit(
                            text_editor::Action::Edit(text_editor::Edit::Delete),
                            file.visible,
                        );
                    }
                    return iced::clipboard::write(value);
                }
            }
            EditorCommand::Paste => {
                let path = file.path.clone();
                return iced::clipboard::read().map(move |text| Message::Paste(path.clone(), text));
            }
        }
        Task::none()
    }

    fn file_breadcrumbs(&self, path: &Path) -> Element<'_, Message> {
        let mut trail = row![].spacing(3).align_y(iced::Center);
        let root = self
            .project
            .as_deref()
            .unwrap_or_else(|| path.parent().unwrap_or(Path::new("")));
        let project_name = root
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        trail = trail.push(
            iced::widget::button(text(project_name).size(11).color(color(0x999fb0)))
                .padding([2, 3])
                .style(|_, status| crate::control_style(status, false))
                .on_press(Message::RevealFolder(root.to_owned())),
        );
        let relative = path.strip_prefix(root).unwrap_or(path);
        let parts: Vec<_> = relative.components().collect();
        let mut folder = root.to_owned();
        for (index, part) in parts.iter().enumerate() {
            trail = trail.push(crate::icon("chevron", 11));
            let label = part.as_os_str().to_string_lossy().to_string();
            if index + 1 == parts.len() {
                trail = trail
                    .push(crate::icons::jetbrains(
                        crate::entry_icon(&label, false),
                        13,
                    ))
                    .push(text(label).size(11).color(color(0xc6cad5)));
            } else {
                folder.push(part.as_os_str());
                trail = trail.push(
                    iced::widget::button(text(label).size(11).color(color(0x999fb0)))
                        .padding([2, 3])
                        .style(|_, status| crate::control_style(status, false))
                        .on_press(Message::RevealFolder(folder.clone())),
                );
            }
        }
        container(scrollable(trail).style(crate::scrollbar_style).direction(
            scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new().width(7).scroller_width(6),
            ),
        ))
        .height(28)
        .padding([2, 8])
        .width(Fill)
        .style(|_| surface(0x18191d))
        .into()
    }

    pub(crate) fn editor_view(&self) -> Element<'_, Message> {
        let Some(file) = self.active_file() else {
            return container(
                text("Open a file from the sidebar")
                    .size(13)
                    .color(color(0xa0a7b4)),
            )
            .center(Fill)
            .style(|_| surface(0x18191d))
            .into();
        };
        let heading = row![
            crate::icons::toolbar_tinted("code", 16, 0x9daff4),
            text("Code Editor").size(13),
            space::horizontal(),
        ]
        .spacing(8)
        .align_y(iced::Center);
        let has_debug_stop = file.debug_stop.is_some();
        let cursor = file.content.cursor();
        let has_selection = cursor
            .selection
            .is_some_and(|start| start != cursor.position);
        let terminal_ready = self.terminal_paste_target().is_some();
        let can_send = has_selection && terminal_ready;
        let can_debug = has_debug_stop && terminal_ready;
        let divider = || {
            container(space::vertical())
                .width(1)
                .height(17)
                .style(|_| surface(0x383b47))
        };
        let toolbar = row![
            row![
                toolbar_action(
                    if has_debug_stop {
                        "breakpoint-active"
                    } else {
                        "breakpoint"
                    },
                    if has_debug_stop { 0xf28e8d } else { 0xe9b970 },
                    file.debug_stop
                        .map_or("Set debug stop · F9".into(), |line| format!(
                            "Clear debug stop at line {} · F9",
                            line + 1
                        )),
                    Some(Message::DebugStop(usize::MAX)),
                ),
                toolbar_action(
                    "send",
                    if can_debug { 0xc1abff } else { 0x8b7bac },
                    if !has_debug_stop {
                        "Set a debug stop first · F9".to_owned()
                    } else if !terminal_ready {
                        "Open a terminal to send debug code".to_owned()
                    } else {
                        format!(
                            "Paste code through line {} into the active terminal",
                            file.debug_stop.unwrap_or_default() + 1
                        )
                    },
                    can_debug.then_some(Message::SendDebug),
                ),
                toolbar_action(
                    "send-selection",
                    if can_send { 0x76d9cf } else { 0x649f9a },
                    if !has_selection {
                        "Select code to send · Ctrl+Alt+H"
                    } else if !terminal_ready {
                        "Open a terminal to send selection · Ctrl+Alt+H"
                    } else {
                        "Send selection to active terminal · Ctrl+Alt+H"
                    },
                    can_send.then_some(Message::SendSelection),
                ),
            ]
            .spacing(2)
            .align_y(iced::Center),
            divider(),
            row![
                toolbar_action(
                    "search",
                    0xb8c3db,
                    "Find in file · Ctrl+F",
                    Some(Message::Editor(EditorCommand::Find)),
                ),
                toolbar_action("save", 0x8db8f9, "Save · Ctrl+S", Some(Message::Save)),
                toolbar_action(
                    "autorenew",
                    0x8bd7a3,
                    "Hot reload · Ctrl+F5",
                    Some(Message::HotReload)
                ),
            ]
            .spacing(2)
            .align_y(iced::Center),
        ]
        .spacing(7)
        .align_y(iced::Center);
        let mut pane = column![
            container(heading)
                .height(30)
                .align_y(iced::Center)
                .padding([2, 10])
                .width(Fill)
                .style(|_| surface(0x1c1d21)),
            self.document_tabs(),
            self.file_breadcrumbs(&file.path),
            container(
                scrollable(toolbar)
                    .style(crate::scrollbar_style)
                    .direction(scrollable::Direction::Horizontal(
                        scrollable::Scrollbar::new().width(7).scroller_width(6)
                    ))
                    .width(Fill)
            )
            .height(38)
            .align_y(iced::Center)
            .padding([1, 10])
            .width(Fill)
            .style(|_| surface(0x202128)),
        ]
        .width(Fill)
        .height(Fill);
        if file.conflict {
            let alert = row![
                text("File changed on disk").size(12),
                space::horizontal(),
                quiet("Compare", Message::Editor(EditorCommand::Compare)),
                quiet("Reload…", Message::ConfirmReload)
            ]
            .align_y(iced::Center);
            pane = pane.push(
                container(alert)
                    .padding([5, 8])
                    .width(Fill)
                    .style(|_| surface(0x39313c)),
            );
        }
        if let Some(query) = &self.find {
            pane = pane.push(
                row![
                    text_input("Find in file", query)
                        .id("code-find")
                        .padding(6)
                        .on_input(Message::FindText)
                        .on_submit(Message::Editor(EditorCommand::FindNext)),
                    quiet("Next", Message::Editor(EditorCommand::FindNext)),
                    quiet("×", Message::Escape)
                ]
                .align_y(iced::Center)
                .padding([4, 8]),
            );
        }
        let find_hit = self.find.as_deref().and_then(|query| file.find_hit(query));
        let editor = iced::widget::responsive(move |size| {
            let visible = (((size.height - 26.0) / EDITOR_LINE).floor() as usize).max(1);
            let top = file
                .top
                .min(file.content.line_count().saturating_sub(visible));
            let current = file.content.cursor().position;
            let mut gutter = column![];
            for line in top..(top + visible + 1).min(file.content.line_count()) {
                let issue = file
                    .checks
                    .iter()
                    .chain(&file.lint)
                    .find(|problem| problem.line == line);
                let ink = if find_hit.as_ref().is_some_and(|(index, _)| *index == line) {
                    0xffd37f
                } else if let Some(issue) = issue {
                    if issue.warning { 0xe0b970 } else { 0xff8a8a }
                } else if current.line == line {
                    0xd8dfed
                } else {
                    0x798493
                };
                let stopped = file.debug_stop == Some(line);
                gutter = gutter.push(
                    iced::widget::button(
                        row![
                            text(if stopped { "●" } else { " " })
                                .size(9)
                                .color(color(0xe28585)),
                            text((line + 1).to_string())
                                .font(MONO)
                                .size(12)
                                .color(color(ink))
                                .width(Fill)
                                .align_x(iced::Right)
                        ]
                        .spacing(4)
                        .align_y(iced::Center),
                    )
                    .padding([0, 4])
                    .height(EDITOR_LINE)
                    .width(Fill)
                    .on_press(Message::DebugStop(line))
                    .style(move |_, status| {
                        let mut style = crate::control_style(status, false);
                        if stopped {
                            style.background = Some(color(0x34262c).into());
                        }
                        style
                    }),
                );
            }
            let gutter_width =
                (file.content.line_count().to_string().len() as f32 * 7.5 + 24.).max(44.);
            let extension = file
                .path
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or("txt");
            let bottom = file.content.line_count().saturating_sub(visible);
            let viewport = (size.width - gutter_width - if bottom > 0 { 10. } else { 0. }).max(40.);
            // ponytail: a monospace upper bound avoids measuring every shaped glyph;
            // use renderer text metrics if proportional code fonts are added.
            let content_width = (file.max_columns as f32 * 8. + 24.).max(viewport);
            let code = text_editor(&file.content)
                .id("kestrel-code-editor")
                .font(MONO)
                .size(13)
                .width(content_width)
                .height(Fill)
                .padding([8, 9])
                .line_height(iced::widget::text::LineHeight::Absolute(iced::Pixels(
                    EDITOR_LINE,
                )))
                .wrapping(iced::widget::text::Wrapping::None)
                .on_action(move |action| Message::Edit(action, visible))
                .style(|_, _| text_editor::Style {
                    background: color(0x151619).into(),
                    border: iced::Border::default(),
                    placeholder: color(0x798493),
                    value: color(0xd8dfed),
                    selection: color(0x3b4266),
                })
                .highlight_with::<EditorHighlighter>(
                    HighlightSettings {
                        syntax: iced::highlighter::Settings {
                            token: extension.to_owned(),
                            theme: iced::highlighter::Theme::Base16Mocha,
                        },
                        hit: find_hit.clone(),
                    },
                    |highlight, _| *highlight,
                );
            let editor = row![
                container(gutter)
                    .padding([8, 0])
                    .width(gutter_width)
                    .height(Fill)
                    .clip(true)
                    .style(|_| surface(0x181a20)),
                container(
                    scrollable(code)
                        .id("kestrel-code-scroll")
                        .style(crate::scrollbar_style)
                        .direction(scrollable::Direction::Horizontal(
                            scrollable::Scrollbar::new()
                                .width(8)
                                .scroller_width(6)
                                .spacing(2)
                        ))
                        .width(Fill)
                        .height(Fill)
                )
                .width(Fill)
                .height(Fill)
                .clip(true),
            ]
            .width(Fill)
            .height(Fill);
            if bottom == 0 {
                editor.into()
            } else {
                editor
                    .push(
                        iced::widget::vertical_slider(
                            0..=bottom as i32,
                            (bottom - top) as i32,
                            move |value| {
                                Message::Edit(
                                    text_editor::Action::Scroll {
                                        lines: (bottom - top) as i32 - value,
                                    },
                                    visible,
                                )
                            },
                        )
                        .width(10)
                        .style(crate::side_slider_style)
                        .height(Fill),
                    )
                    .into()
            }
        });
        let editor = iced::widget::mouse_area(editor)
            .on_enter(Message::EditorHovered(true))
            .on_exit(Message::EditorHovered(false));
        if self.compare {
            let disk = file.external.as_deref().unwrap_or(&file.disk);
            let available = (self.window_size.width
                - if self.maximized { 0. } else { 10. }
                - 49.
                - if self.sidebar {
                    self.sidebar_width + 8.
                } else {
                    0.
                })
            .max(120.);
            let compare_span = if self.layout == crate::Layout::Split && available >= 760. {
                (available - 8.) * (1. - self.split_fraction)
            } else {
                available
            };
            let reference = column![
                text("On disk").size(12),
                scrollable(text(disk).font(MONO).size(12)).height(Fill)
            ]
            .spacing(7)
            .padding(8)
            .width(crate::share(self.compare_fraction))
            .height(Fill);
            pane = pane.push(
                row![
                    reference,
                    self.resize_handle(ResizeTarget::Compare {
                        span: compare_span.max(120.)
                    }),
                    container(editor)
                        .width(crate::share(1. - self.compare_fraction))
                        .height(Fill)
                ]
                .height(Fill),
            );
        } else {
            pane = pane.push(container(editor).width(Fill).height(Fill).clip(true));
        }
        if self.show_problems {
            let problems = file.checks.iter().chain(&file.lint).fold(
                column![].spacing(2),
                |items, problem| {
                    items.push(quiet(
                        format!(
                            "{} · {}:{} · {}",
                            if problem.warning { "Warning" } else { "Error" },
                            problem.line + 1,
                            problem.column + 1,
                            problem.message
                        ),
                        Message::GoTo(problem.line, problem.column),
                    ))
                },
            );
            pane = pane.push(
                container(scrollable(problems).style(crate::scrollbar_style))
                    .max_height(120)
                    .width(Fill)
                    .padding([3, 7]),
            );
        }
        let position = file.content.cursor().position;
        container(
            pane.push(
                container(
                    row![
                        quiet(
                            format!("Problems {}", file.checks.len() + file.lint.len()),
                            Message::Problems
                        ),
                        space::horizontal(),
                        text(format!(
                            "Ln {}, Col {}    UTF-8",
                            position.line + 1,
                            position.column + 1
                        ))
                        .size(11)
                        .color(color(0xa0a7b4))
                    ]
                    .align_y(iced::Center),
                )
                .padding([1, 8])
                .width(Fill)
                .style(|_| surface(0x1b1c20)),
            ),
        )
        .width(Fill)
        .height(Fill)
        .clip(true)
        .style(|_| {
            surface(0x151619).border(iced::Border {
                width: 1.,
                color: color(0x2c2f38),
                ..Default::default()
            })
        })
        .into()
    }
}

#[cfg(test)]
mod debug_tests {
    use super::*;
    #[test]
    fn debug_snapshot_stops_at_the_requested_line_and_handles_short_files() {
        assert_eq!(
            code_through_line("first\n  second\nDO_NOT_SEND\n", 1),
            "first\n  second"
        );
        assert_eq!(
            code_through_line("first\r\nsecond\r\nthird", 1),
            "first\r\nsecond"
        );
        assert_eq!(code_through_line("first\n\nthird", 1), "first\n");
        assert_eq!(code_through_line("one", 10), "one");
        assert_eq!(max_columns("a\n\twide"), 12);
    }
}

#[cfg(test)]
mod find_tests {
    use super::*;

    #[test]
    fn find_selects_matches_advances_wraps_and_keeps_unicode_offsets() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("find.txt");
        fs::write(&path, "λ keyword keyword\nother\nlast keyword").unwrap();
        let mut file = Document::open(path).unwrap();
        for (line, column) in [(0, 3), (0, 11), (2, 5), (0, 3)] {
            assert_eq!(
                file.find("keyword"),
                Some(text_editor::Position { line, column })
            );
            assert_eq!(file.find_hit("keyword"), Some((line, column..column + 7)));
            assert_eq!(file.content.selection().as_deref(), Some("keyword"));
        }
        assert!(file.find("missing").is_none());
    }

    #[test]
    fn find_highlight_has_its_own_format_without_keyboard_focus() {
        let mut highlighter = EditorHighlighter::new(&HighlightSettings {
            syntax: iced::highlighter::Settings {
                token: "rs".into(),
                theme: iced::highlighter::Theme::Base16Mocha,
            },
            hit: Some((0, 4..8)),
        });
        let (range, format) = highlighter.highlight_line("let test = 1;").last().unwrap();
        assert_eq!(range, 4..8);
        assert_eq!(format.color, Some(color(0xffd37f)));
    }
}
