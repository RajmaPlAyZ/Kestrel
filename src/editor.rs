use crate::palette;
use crate::preview::{EDIT_LIMIT, Preview};
use crate::{
    App, Element, Fill, MONO, Menu, Message, ResizeTarget, Task, color, diagnostics, quiet, surface,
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
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

const EDITOR_LINE: f32 = 19.0;
const TAB_HEIGHT: f32 = 37.0;
const HEADER_HEIGHT: f32 = 34.0;
const ACTION_WIDTH: f32 = 28.0;
const FOCUS_BUTTON_MIN_WIDTH: f32 = 195.0;

pub(super) fn compact_label(label: &str, width: f32, font: f32) -> String {
    // Cascadia Mono uses a 0.6 em advance. Leave a little space at the edge.
    let columns = (width.max(0.) / (font * 0.62)).floor() as usize;
    if label.width() <= columns {
        return label.to_owned();
    }
    if columns < 2 {
        return if columns == 1 {
            "…".into()
        } else {
            String::new()
        };
    }
    let suffix_budget = ((columns - 1) / 2).min(12);
    let mut suffix_width = 0;
    let mut suffix_start = label.len();
    for (index, grapheme) in label.grapheme_indices(true).rev() {
        suffix_width += grapheme.width();
        if suffix_width > suffix_budget {
            suffix_width -= grapheme.width();
            break;
        }
        suffix_start = index;
    }
    let mut prefix_width = 0;
    let mut prefix_end = 0;
    for (index, grapheme) in label[..suffix_start].grapheme_indices(true) {
        prefix_width += grapheme.width();
        if prefix_width + suffix_width + 1 > columns {
            break;
        }
        prefix_end = index + grapheme.len();
    }
    format!("{}…{}", &label[..prefix_end], &label[suffix_start..])
}

fn tab_layout(count: usize, active: usize, width: f32) -> (Range<usize>, f32) {
    const MIN_TAB: f32 = 130.;
    const MAX_TAB: f32 = 192.;
    const GAP: f32 = 3.;
    if count == 0 {
        return (0..0, 0.);
    }
    let room = (width - 16. - (ACTION_WIDTH + 2. * GAP)).max(0.);
    let slots = |room: f32| (((room + GAP) / (MIN_TAB + GAP)) as usize).max(1);
    let room = if count > slots(room) && width >= FOCUS_BUTTON_MIN_WIDTH {
        (room - ACTION_WIDTH - GAP).max(0.)
    } else {
        room
    };
    let visible = count.min(slots(room));
    let first = active
        .min(count - 1)
        .saturating_sub(visible / 2)
        .min(count - visible);
    let tab_width = ((room - (visible - 1) as f32 * GAP) / visible as f32).clamp(1., MAX_TAB);
    (first..first + visible, tab_width)
}

fn path_label(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

pub(super) fn editor_hint<'a>(
    content: impl Into<Element<'a, Message>>,
    hint: String,
) -> Element<'a, Message> {
    iced::widget::tooltip(
        content,
        container(
            text(hint)
                .size(11)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
        )
        .max_width(430),
        iced::widget::tooltip::Position::Bottom,
    )
    .gap(5)
    .padding(7)
    .delay(Duration::from_millis(400))
    .snap_within_viewport(true)
    .style(crate::tooltip_style)
    .into()
}

fn editor_scrollbar_style(theme: &iced::Theme, status: scrollable::Status) -> scrollable::Style {
    let mut style = crate::scrollbar_style(theme, status);
    style.gap = None;
    for rail in [&mut style.vertical_rail, &mut style.horizontal_rail] {
        rail.background = None;
    }
    style
}

struct EditorTool {
    icon: &'static str,
    tint: u32,
    hint: String,
    action: Option<Message>,
}

impl EditorTool {
    fn new(icon: &'static str, tint: u32, hint: &'static str, action: Message) -> Self {
        Self {
            icon,
            tint,
            hint: hint.into(),
            action: Some(action),
        }
    }

    fn view(&self) -> Element<'static, Message> {
        toolbar_action(self.icon, self.tint, self.hint.clone(), self.action.clone())
    }
}

fn editor_sized(text: &str) -> bool {
    text.lines()
        .enumerate()
        .all(|(index, line)| index < 160_000 && line.len() <= 16_384)
}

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
    pub(crate) preview: Option<Preview>,
    pub(crate) svg_source_loaded: bool,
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
    pub(crate) fn unsaved_change(&self, root: &Path) -> Option<(PathBuf, String, String)> {
        if !self.dirty {
            return None;
        }
        let relative = self.path.strip_prefix(root).ok()?;
        Some((relative.to_owned(), self.disk.clone(), self.content.text()))
    }

    pub(crate) fn read(path: &Path) -> std::io::Result<String> {
        use std::io::Read;
        let mut bytes = Vec::new();
        fs::File::open(path)?
            .take(EDIT_LIMIT + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > EDIT_LIMIT || bytes.contains(&0) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "The file exceeds the text editor limit or contains binary data.",
            ));
        }
        String::from_utf8(bytes)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
    }

    pub(crate) fn open(path: PathBuf) -> std::io::Result<Self> {
        Self::open_mode(path, false)
    }

    pub(crate) fn open_mode(path: PathBuf, source: bool) -> std::io::Result<Self> {
        let initial = if source { None } else { Preview::open(&path)? };
        let (disk, preview) = match initial {
            Some(preview) => (String::new(), Some(preview)),
            None => match Self::read(&path) {
                Ok(text) if editor_sized(&text) => (text, None),
                Ok(_) => (String::new(), Some(Preview::page(&path, 0, true)?)),
                Err(error) if matches!(error.kind(), std::io::ErrorKind::InvalidData) => {
                    let text =
                        fs::metadata(&path)?.len() > EDIT_LIMIT && Preview::text_on_disk(&path)?;
                    (String::new(), Some(Preview::page(&path, 0, text)?))
                }
                Err(error) => return Err(error),
            },
        };
        let watch_changed = Arc::new(AtomicBool::new(false));
        let watcher = preview
            .is_none()
            .then(|| Self::watch(&path, watch_changed.clone()))
            .flatten();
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
            svg_source_loaded: preview.is_none() && Preview::is_svg(&path),
            path,
            check_at: preview.is_none().then(Instant::now),
            preview,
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
            watcher,
        })
    }

    fn watch(path: &Path, changed: Arc<AtomicBool>) -> Option<RecommendedWatcher> {
        let watched_path = path.to_owned();
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                if event.as_ref().map_or(true, |event| {
                    event.need_rescan() || event.paths.iter().any(|path| path == &watched_path)
                }) {
                    changed.store(true, Ordering::Release);
                }
            })
            .ok()?;
        watcher
            .watch(path.parent()?, RecursiveMode::NonRecursive)
            .ok()?;
        Some(watcher)
    }

    pub(crate) fn relocate(&mut self, path: PathBuf) {
        if self.svg_source_loaded && !Preview::is_svg(&path) {
            self.preview = None;
        }
        self.svg_source_loaded =
            Preview::is_svg(&path) && (self.preview.is_none() || self.svg_source_loaded);
        self.path = path;
        self.refreshing = false;
        self.read_version = self.read_version.wrapping_add(1);
        self.watch_changed.store(true, Ordering::Release);
        self.watcher = if self.preview.is_none() || self.svg_source_loaded {
            Self::watch(&self.path, self.watch_changed.clone())
        } else {
            None
        };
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
        if !editor_sized(&current) {
            return Err(std::io::Error::other(
                "The file now exceeds the editor's line limits. Reopen it in the large-file viewer.",
            ));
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
        if content.len() as u64 > EDIT_LIMIT {
            return Err("Text edits must stay within 8 MiB.".into());
        }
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
        while history.len() > 1 && (history.len() > 80 || bytes > 2 * EDIT_LIMIT as usize) {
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

    fn file_breadcrumbs(&self, path: &Path, width: f32) -> Element<'_, Message> {
        let root = self.project.as_deref().or_else(|| path.parent());
        let parent = path.parent().filter(|parent| Some(*parent) != root);
        let name = path_label(path);
        let preferred_file_width = (name.width() as f32 * 7.44 + 29.).clamp(96., 210.);
        let segment_limit = (width * 0.19).clamp(76., 220.);
        let segment_width = |folder: &Path| {
            (path_label(folder).width() as f32 * 7.44 + 12.).clamp(28., segment_limit)
        };
        let parent =
            parent.filter(|folder| width >= preferred_file_width + segment_width(folder) + 17.);
        let parent_space = parent.map_or(0., |folder| segment_width(folder) + 17.);
        let root = root.filter(|folder| {
            width >= preferred_file_width + parent_space + segment_width(folder) + 17.
        });
        let mut trail = row![].spacing(3).align_y(iced::Center);
        let mut remaining = width;
        for folder in [root, parent].into_iter().flatten() {
            let label = path_label(folder);
            let segment_width = segment_width(folder);
            trail = trail
                .push(editor_hint(
                    button(
                        text(compact_label(&label, segment_width - 12., 12.))
                            .font(MONO)
                            .size(12),
                    )
                    .padding([3, 5])
                    .width(segment_width)
                    .style(|_, status| crate::control_style(status, false))
                    .on_press(Message::RevealFolder(folder.to_owned())),
                    crate::runtime::display_path(folder),
                ))
                .push(crate::icon("chevron", 11));
            remaining -= segment_width + 17.;
        }
        let mut file = row![].spacing(5).align_y(iced::Center);
        let show_icon = remaining >= 29.;
        if show_icon {
            file = file.push(crate::icons::jetbrains(crate::entry_icon(&name, false), 14));
        }
        file = file.push(
            text(compact_label(
                &name,
                remaining - if show_icon { 29. } else { 10. },
                12.,
            ))
            .font(MONO)
            .size(12)
            .wrapping(iced::widget::text::Wrapping::None)
            .color(color(palette::TEXT)),
        );
        trail = trail.push(editor_hint(
            button(container(file).clip(true))
                .padding([3, 5])
                .width(Fill)
                .style(|_, status| crate::control_style(status, false))
                .on_press(Message::Menu(Menu::EditorPath)),
            crate::runtime::display_path(path),
        ));
        container(trail.width(Fill).clip(true))
            .width(iced::Length::Fill)
            .height(HEADER_HEIGHT)
            .align_y(iced::Center)
            .clip(true)
            .into()
    }

    fn document_tabs(&self) -> Element<'_, Message> {
        iced::widget::responsive(move |size| {
            let active = self
                .documents
                .iter()
                .position(|file| Some(&file.path) == self.active_document.as_ref())
                .unwrap_or_default();
            let (visible, width) = tab_layout(self.documents.len(), active, size.width);
            let overflow = visible.len() < self.documents.len();
            let mut tabs = row![].spacing(3).align_y(iced::Center);
            for index in visible {
                let file = &self.documents[index];
                let selected = index == active;
                let name = path_label(&file.path);
                let mut label = row![].spacing(6).align_y(iced::Center);
                let show_icon = width >= 54.;
                if show_icon {
                    label =
                        label.push(crate::icons::jetbrains(crate::entry_icon(&name, false), 14));
                }
                label = label.push(
                    text(compact_label(
                        &name,
                        width - if show_icon { 57. } else { 36. },
                        12.,
                    ))
                    .font(MONO)
                    .size(12)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .color(color(if selected {
                        palette::TEXT
                    } else {
                        palette::SECONDARY
                    })),
                );
                let open = editor_hint(
                    button(container(label).width(Fill).clip(true))
                        .padding([4, 5])
                        .width(Fill)
                        .style(|_, status| crate::control_style(status, false))
                        .on_press(Message::OpenFile(file.path.clone())),
                    crate::runtime::display_path(&file.path),
                );
                let close = if file.dirty {
                    text("●").size(9).color(color(0xedbf79)).into()
                } else {
                    crate::icons::toolbar_tinted("close", 11, palette::SECONDARY)
                };
                let close = editor_hint(
                    button(container(close).center(22))
                        .padding(0)
                        .style(|_, status| crate::control_style(status, false))
                        .on_press(Message::CloseFile(file.path.clone())),
                    if file.dirty {
                        "Close file with unsaved changes"
                    } else {
                        "Close file"
                    }
                    .into(),
                );
                tabs = tabs.push(
                    container(row![open, close].align_y(iced::Center).clip(true))
                        .width(width)
                        .height(29)
                        .align_y(iced::Center)
                        .padding([0, 2])
                        .clip(true)
                        .style(move |_| {
                            surface(if selected {
                                palette::ACTIVE
                            } else {
                                palette::FIELD
                            })
                            .border(
                                iced::border::rounded(5)
                                    .width(if selected { 1 } else { 0 })
                                    .color(color(palette::BORDER)),
                            )
                        }),
                );
            }
            tabs = tabs.push(space::horizontal());
            if overflow {
                tabs = tabs.push(editor_hint(
                    button(container(crate::icon("expand_more", 17)).center(ACTION_WIDTH))
                        .padding(0)
                        .style(|_, status| crate::control_style(status, false))
                        .on_press(Message::Menu(Menu::EditorFiles)),
                    format!("Open files ({})", self.documents.len()),
                ));
            }
            if !overflow || size.width >= FOCUS_BUTTON_MIN_WIDTH {
                tabs = tabs.push(editor_hint(
                    button(
                        container(crate::icon(
                            if self.editor_focus {
                                "fullscreen_exit"
                            } else {
                                "fullscreen"
                            },
                            17,
                        ))
                        .center(ACTION_WIDTH),
                    )
                    .padding(0)
                    .style(|_, status| crate::control_style(status, false))
                    .on_press(Message::EditorFocus),
                    if self.editor_focus {
                        "Restore workspace · Esc"
                    } else {
                        "Focus editor"
                    }
                    .into(),
                ));
            }
            container(tabs.width(Fill).clip(true))
                .padding([3, 8])
                .height(TAB_HEIGHT)
                .width(Fill)
                .align_y(iced::Center)
                .style(|_| crate::chrome(palette::FIELD))
                .into()
        })
        .height(TAB_HEIGHT)
        .into()
    }

    fn editor_tools(&self, file: &Document) -> Vec<EditorTool> {
        if file.preview.is_some() {
            return vec![EditorTool::new(
                "autorenew",
                palette::MUTED,
                "Refresh preview",
                Message::RefreshPreview,
            )];
        }
        let cursor = file.content.cursor();
        let has_selection = cursor
            .selection
            .is_some_and(|start| start != cursor.position);
        let terminal_ready = self.terminal_paste_target().is_some();
        let stop = file.debug_stop;
        let can_send = terminal_ready && has_selection;
        let can_debug = terminal_ready && stop.is_some();
        vec![
            EditorTool {
                icon: if stop.is_some() {
                    "breakpoint-active"
                } else {
                    "breakpoint"
                },
                tint: if stop.is_some() { 0xf28e8d } else { 0xe9b970 },
                hint: stop.map_or_else(
                    || "Set debug stop · F9".into(),
                    |line| format!("Clear debug stop at line {} · F9", line + 1),
                ),
                action: Some(Message::DebugStop(usize::MAX)),
            },
            EditorTool {
                icon: "send",
                tint: if can_debug { 0xc1abff } else { 0x8b7bac },
                hint: match (stop, terminal_ready) {
                    (Some(line), true) => {
                        format!("Send code through line {} to the active terminal", line + 1)
                    }
                    (Some(_), false) => "Open a terminal to send debug code".into(),
                    (None, _) => "Set a debug stop first · F9".into(),
                },
                action: can_debug.then_some(Message::SendDebug),
            },
            EditorTool {
                icon: "send-selection",
                tint: if can_send { 0x76d9cf } else { 0x649f9a },
                hint: if !has_selection {
                    "Select code to send · Ctrl+Alt+H"
                } else if !terminal_ready {
                    "Open a terminal to send selection · Ctrl+Alt+H"
                } else {
                    "Send selection to the active terminal · Ctrl+Alt+H"
                }
                .into(),
                action: can_send.then_some(Message::SendSelection),
            },
            EditorTool::new(
                "search",
                palette::SECONDARY,
                "Find in file · Ctrl+F",
                Message::Editor(EditorCommand::Find),
            ),
            EditorTool::new("save", palette::ACCENT, "Save · Ctrl+S", Message::Save),
            EditorTool::new(
                "autorenew",
                0x8bd7a3,
                "Hot reload · Ctrl+F5",
                Message::HotReload,
            ),
        ]
    }

    fn editor_header<'a>(&'a self, file: &'a Document) -> Element<'a, Message> {
        let path_bar = iced::widget::responsive(move |size| {
            container(self.file_breadcrumbs(&file.path, size.width - 14.))
                .width(Fill)
                .height(HEADER_HEIGHT)
                .padding([0, 7])
                .style(|_| crate::chrome(palette::PANEL))
                .into()
        })
        .height(HEADER_HEIGHT);
        let tools = self.editor_tools(file);
        let mut actions = row(tools.iter().map(EditorTool::view));
        if Preview::is_svg(&file.path) {
            let image = matches!(file.preview, Some(Preview::Svg(_)));
            for (label, selected, message) in [
                ("Image", image, Message::SvgImage),
                ("Source", !image, Message::SvgSource),
            ] {
                actions = actions.push(
                    button(text(label).size(12))
                        .padding([4, 8])
                        .on_press_maybe((!selected).then_some(message))
                        .style(move |_, status| crate::control_style(status, selected)),
                );
            }
        }
        if let Some((_, text_mode)) = file.preview.as_ref().and_then(Preview::page_mode) {
            actions = actions.push(editor_hint(
                button(text(if text_mode { "View hex" } else { "View text" }).size(12))
                    .padding([4, 8])
                    .on_press(Message::TogglePreviewEncoding)
                    .style(|_, status| crate::control_style(status, false)),
                if text_mode {
                    "Show raw bytes"
                } else {
                    "Decode as UTF-8 with replacement characters"
                }
                .into(),
            ));
        }
        let actions = actions
            .spacing(4)
            .align_y(iced::Center)
            .width(Fill)
            .wrap()
            .vertical_spacing(3);
        column![
            path_bar,
            container(actions)
                .width(Fill)
                .padding([3, 8])
                .style(|_| crate::chrome(palette::FIELD)),
        ]
        .width(Fill)
        .into()
    }

    pub(crate) fn editor_menu(&self, menu: Menu) -> Element<'_, Message> {
        let mut items = column![].spacing(2).width(Fill);
        let title = match menu {
            Menu::EditorFiles => {
                items = items.push(
                    quiet(
                        if self.editor_focus {
                            "Restore workspace"
                        } else {
                            "Focus editor"
                        },
                        Message::EditorFocus,
                    )
                    .width(Fill),
                );
                for file in &self.documents {
                    let active = self.active_document.as_ref() == Some(&file.path);
                    let parent = file.path.parent().map_or_else(String::new, path_label);
                    let name = path_label(&file.path);
                    let label = compact_label(&name, 236., 12.);
                    let item = column![
                        row![
                            crate::icons::jetbrains(crate::entry_icon(&name, false), 14),
                            text(label).font(MONO).size(12),
                            if file.dirty {
                                text("●").size(9).color(color(0xedbf79))
                            } else {
                                text("")
                            },
                        ]
                        .spacing(6)
                        .align_y(iced::Center),
                        text(compact_label(&parent, 258., 11.))
                            .font(MONO)
                            .size(11)
                            .color(color(palette::SECONDARY)),
                    ]
                    .spacing(2);
                    items = items.push(editor_hint(
                        button(item)
                            .padding([5, 8])
                            .width(Fill)
                            .style(move |_, status| crate::control_style(status, active))
                            .on_press(Message::OpenFile(file.path.clone())),
                        crate::runtime::display_path(&file.path),
                    ));
                }
                "Open files"
            }
            Menu::EditorPath => {
                if let Some(file) = self.active_file() {
                    if let Some(root) = &self.project {
                        let folders: Vec<_> = file
                            .path
                            .ancestors()
                            .skip(1)
                            .take_while(|parent| parent.starts_with(root))
                            .collect();
                        for folder in folders.into_iter().rev() {
                            items = items.push(editor_hint(
                                quiet(
                                    compact_label(&path_label(folder), 250., 12.),
                                    Message::RevealFolder(folder.to_owned()),
                                )
                                .width(Fill),
                                crate::runtime::display_path(folder),
                            ));
                        }
                    }
                    items = items.push(
                        quiet("Copy full path", Message::CopyFilePath(file.path.clone()))
                            .width(Fill),
                    );
                }
                "File path"
            }
            _ => unreachable!("editor menu was called with a non-editor menu"),
        };
        container(
            column![
                container(text(title).size(12).color(color(palette::SECONDARY))).padding([4, 8]),
                scrollable(items)
                    .style(editor_scrollbar_style)
                    .height(iced::Length::Shrink)
                    .width(Fill),
            ]
            .spacing(3),
        )
        .padding(6)
        .width(322)
        .max_height(312)
        .style(|_| {
            surface(palette::PANEL).border(
                iced::border::rounded(8)
                    .width(1)
                    .color(color(palette::BORDER)),
            )
        })
        .into()
    }

    fn preview_view<'a>(
        &'a self,
        file: &'a Document,
        preview: &'a Preview,
    ) -> Element<'a, Message> {
        let (body, status): (Element<'_, Message>, String) = match preview {
            Preview::Image(handle, width, height) => (
                iced::widget::image::viewer(handle.clone())
                    .width(Fill)
                    .height(Fill)
                    .content_fit(iced::ContentFit::ScaleDown)
                    .into(),
                format!("{width} × {height} px · Scroll to zoom"),
            ),
            Preview::Svg(handle) => (
                iced::widget::svg(handle.clone())
                    .width(Fill)
                    .height(Fill)
                    .content_fit(iced::ContentFit::ScaleDown)
                    .into(),
                "SVG image".into(),
            ),
            Preview::Page {
                offset,
                size,
                text: is_text,
                content,
            } => (
                scrollable(
                    text(content)
                        .font(MONO)
                        .size(13)
                        .wrapping(iced::widget::text::Wrapping::None),
                )
                .id("kestrel-preview")
                .direction(scrollable::Direction::Both {
                    vertical: scrollable::Scrollbar::new().width(7).scroller_width(5),
                    horizontal: scrollable::Scrollbar::new().width(7).scroller_width(5),
                })
                .style(editor_scrollbar_style)
                .width(Fill)
                .height(Fill)
                .into(),
                format!(
                    "{} · {}",
                    if *is_text {
                        "Text view (UTF-8)"
                    } else {
                        "Hex view"
                    },
                    Preview::range(*offset, *size)
                ),
            ),
        };
        let footer = iced::widget::responsive(move |size| {
            let mut navigation = row![].spacing(3).align_y(iced::Center);
            let paged = matches!(preview, Preview::Page { .. });
            if paged {
                for (next, icon, hint) in [
                    (false, "chevron_left", "Previous page"),
                    (true, "chevron_right", "Next page"),
                ] {
                    navigation = navigation.push(editor_hint(
                        button(container(crate::icon(icon, 16)).center(23))
                            .padding(0)
                            .on_press_maybe(preview.step(next).map(|_| Message::PreviewPage(next)))
                            .style(|_, status| crate::control_style(status, false)),
                        hint.into(),
                    ));
                }
            }
            let reserved = if paged { 77. } else { 25. };
            container(
                row![
                    editor_hint(
                        container(crate::icon("lock_outline", 13)).center(18),
                        "Read-only preview".into(),
                    ),
                    editor_hint(
                        text(compact_label(&status, size.width - reserved - 16., 11.))
                            .font(MONO)
                            .size(11)
                            .color(color(palette::SECONDARY))
                            .width(Fill)
                            .wrapping(iced::widget::text::Wrapping::None),
                        status.clone(),
                    ),
                    navigation,
                ]
                .height(26)
                .spacing(3)
                .align_y(iced::Center)
                .clip(true),
            )
            .padding([0, 7])
            .width(Fill)
            .style(|_| crate::chrome(palette::SIDEBAR))
            .into()
        })
        .height(26);
        column![
            self.document_tabs(),
            self.editor_header(file),
            container(body).padding(10).width(Fill).height(Fill),
            footer,
        ]
        .width(Fill)
        .height(Fill)
        .clip(true)
        .into()
    }

    pub(crate) fn editor_view(&self) -> Element<'_, Message> {
        let Some(file) = self.active_file() else {
            return column![
                self.document_tabs(),
                container(
                    column![
                        crate::icon("code", 24),
                        text("Open a file from the sidebar")
                            .size(13)
                            .color(color(palette::SECONDARY)),
                    ]
                    .spacing(9)
                    .align_x(iced::Center)
                )
                .center(Fill)
                .style(|_| surface(palette::BACKGROUND)),
            ]
            .width(Fill)
            .height(Fill)
            .into();
        };
        if let Some(preview) = &file.preview {
            return self.preview_view(file, preview);
        }
        let mut pane = column![self.document_tabs(), self.editor_header(file)]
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
                    .style(|_| surface(palette::HOVER)),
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
                    palette::TEXT
                } else {
                    palette::MUTED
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
                    background: color(palette::BACKGROUND).into(),
                    border: iced::Border::default(),
                    placeholder: color(palette::MUTED),
                    value: color(palette::TEXT),
                    selection: color(palette::ACTIVE),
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
                    .style(|_| crate::chrome(palette::FIELD)),
                container(
                    scrollable(code)
                        .id("kestrel-code-scroll")
                        .style(editor_scrollbar_style)
                        .direction(scrollable::Direction::Horizontal(
                            scrollable::Scrollbar::new()
                                .width(6)
                                .scroller_width(4)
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
                - if self.sidebar && !self.editor_focus {
                    self.sidebar_width + 8.
                } else {
                    0.
                })
            .max(120.);
            let compare_span =
                if !self.editor_focus && self.layout == crate::Layout::Split && available >= 760. {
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
                container(scrollable(problems).style(editor_scrollbar_style))
                    .max_height(120)
                    .width(Fill)
                    .padding([3, 7]),
            );
        }
        let position = file.content.cursor().position;
        let problems = file.checks.len() + file.lint.len();
        let footer = iced::widget::responsive(move |size| {
            let narrow = size.width < 240.;
            container(
                row![
                    editor_hint(
                        quiet(
                            if narrow {
                                format!("{problems}")
                            } else {
                                format!("Problems {problems}")
                            },
                            Message::Problems,
                        ),
                        format!("{problems} problems"),
                    ),
                    space::horizontal(),
                    text(if narrow {
                        format!("{}:{}", position.line + 1, position.column + 1)
                    } else {
                        format!(
                            "Ln {}, Col {}    UTF-8",
                            position.line + 1,
                            position.column + 1
                        )
                    })
                    .font(MONO)
                    .size(11)
                    .color(color(palette::SECONDARY))
                    .wrapping(iced::widget::text::Wrapping::None),
                ]
                .spacing(4)
                .align_y(iced::Center)
                .clip(true),
            )
            .height(26)
            .align_y(iced::Center)
            .padding([0, 7])
            .width(Fill)
            .style(|_| crate::chrome(palette::SIDEBAR))
            .into()
        })
        .height(26);
        container(pane.push(footer))
            .width(Fill)
            .height(Fill)
            .clip(true)
            .style(|_| {
                surface(palette::BACKGROUND).border(iced::Border {
                    width: 1.,
                    color: color(palette::DIVIDER),
                    ..Default::default()
                })
            })
            .into()
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    #[test]
    fn long_paths_fit_without_losing_the_extension_or_splitting_a_grapheme() {
        let name = "page-2026-10-17T12-25-30-2026-10-17T12-25-30.yml";
        let label = compact_label(name, 133., 12.);
        assert!(label.ends_with(".yml"));
        assert!(label.contains('…'));
        assert!(label.width() <= 17);
        assert_eq!(compact_label("file.rs", 133., 12.), "file.rs");
        let combined = "e\u{301}e\u{301}e\u{301}e\u{301}.rs";
        let clipped = compact_label(combined, 30., 12.);
        assert!(!clipped.contains("e…") && !clipped.ends_with('e'));
        assert!(clipped.width() <= 4);
    }

    #[test]
    fn tab_strip_keeps_active_tab_inside_a_narrow_split() {
        for pane_width in [120., 210., 360., 590., 840., 1600.] {
            for active in 0..24 {
                let (range, width) = tab_layout(24, active, pane_width);
                assert!(range.contains(&active));
                assert!(range.end <= 24);
                let controls = if range.len() < 24 && pane_width >= FOCUS_BUTTON_MIN_WIDTH {
                    2
                } else {
                    1
                };
                let used = 16.
                    + width * range.len() as f32
                    + ACTION_WIDTH * controls as f32
                    + 3. * (range.len() + controls) as f32;
                assert!(used <= pane_width + 0.001);
            }
        }
    }
}

#[cfg(test)]
mod debug_tests {
    use super::*;

    #[test]
    fn edits_and_saves_text_above_the_old_limit() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().canonicalize().unwrap().join("large.txt");
        let original = format!("{}\n", "a".repeat(1024)).repeat(2050);
        fs::write(&path, &original).unwrap();
        let mut document = Document::open(path.clone()).unwrap();
        assert!(document.preview.is_none());
        document
            .content
            .perform(text_editor::Action::Edit(text_editor::Edit::Insert('x')));
        document.dirty = true;
        document.save().unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), format!("x{original}"));
    }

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
