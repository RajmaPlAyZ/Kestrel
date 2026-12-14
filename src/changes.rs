//! Project-wide session snapshots, independent of which agent or editor writes a file.
use crate::palette;
use crate::process::{CommandOutput, HELPER_TIMEOUT};
use std::os::windows::{fs::MetadataExt, process::CommandExt};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

const LIMIT: u64 = crate::preview::EDIT_LIMIT;
const TOTAL_LIMIT: u64 = 64 * 1024 * 1024;
const FILE_COUNT_LIMIT: usize = 20_000;
#[derive(Debug, Clone)]
pub struct File {
    pub bytes: Option<Arc<Vec<u8>>>,
    len: u64,
    modified: Option<std::time::SystemTime>,
}
#[derive(Debug, Clone, Default)]
pub struct Snapshot(pub BTreeMap<PathBuf, File>, pub bool);
#[derive(Debug, Clone)]
pub struct Change {
    pub path: PathBuf,
    pub before: Option<File>,
    pub after: Option<File>,
    pub added: usize,
    pub removed: usize,
    pub binary: bool,
    pub unsaved: bool,
}
#[derive(Debug, Clone)]
pub struct Report {
    pub snapshot: Snapshot,
    pub changes: Vec<Change>,
}

fn ignored(path: &Path) -> bool {
    path.components().any(|p| {
        matches!(
            p.as_os_str().to_str(),
            Some(
                ".git"
                    | "node_modules"
                    | "target"
                    | ".venv"
                    | "venv"
                    | "__pycache__"
                    | ".next"
                    | "dist"
                    | "build"
                    | ".cache"
            )
        )
    })
}

fn collect(
    root: &Path,
    dir: &Path,
    paths: &mut BTreeSet<PathBuf>,
    depth: usize,
) -> Result<(), String> {
    if depth > 64 {
        return Err("Project exceeds the directory depth limit (64).".into());
    }
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        if paths.len() >= FILE_COUNT_LIMIT {
            return Err("Project exceeds the snapshot file limit (20,000).".into());
        }
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if ignored(path.strip_prefix(root).map_err(|e| e.to_string())?) {
            continue;
        }
        let metadata = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if metadata.file_attributes() & 0x400 != 0 {
            continue;
        }
        if metadata.is_dir() {
            collect(root, &path, paths, depth + 1)?;
        } else if metadata.is_file() {
            paths.insert(path.strip_prefix(root).unwrap().to_owned());
        }
    }
    Ok(())
}

pub fn scan(
    root: &Path,
    previous: Option<&Snapshot>,
    invalidated: &BTreeSet<PathBuf>,
) -> Result<Snapshot, String> {
    scan_with_budget(root, previous, invalidated, TOTAL_LIMIT)
}

fn scan_with_budget(
    root: &Path,
    previous: Option<&Snapshot>,
    invalidated: &BTreeSet<PathBuf>,
    mut budget: u64,
) -> Result<Snapshot, String> {
    let mut paths = BTreeSet::new();
    // Git honors the project's ignore rules; non-Git projects use a recursive walk.
    let git_executable = crate::project_files::git_path();
    let git = git_executable
        .as_ref()
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "Git for Windows was not found",
            )
        })
        .and_then(|executable| {
            Command::new(executable)
                .current_dir(root)
                .args([
                    "ls-files",
                    "--cached",
                    "--others",
                    "--exclude-standard",
                    "-z",
                ])
                .creation_flags(crate::runtime::NO_WINDOW)
                .bounded_output(HELPER_TIMEOUT)
        });
    if let Some(output) = git.as_ref().ok().filter(|o| {
        // An explicitly opened folder may sit inside another repository's
        // ignored tree. Treat it as its own workspace when Git sees no files.
        o.status.success()
            && (!o.stdout.is_empty()
                || !git_executable.as_ref().is_some_and(|git| {
                    Command::new(git)
                        .current_dir(root)
                        .args(["check-ignore", "--quiet", "--", "."])
                        .creation_flags(crate::runtime::NO_WINDOW)
                        .bounded_output(HELPER_TIMEOUT)
                        .is_ok_and(|result| result.status.success())
                }))
    }) {
        let names = std::str::from_utf8(&output.stdout).map_err(|e| e.to_string())?;
        paths.extend(
            names
                .split('\0')
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .filter(|p| {
                    !p.is_absolute()
                        && !p
                            .components()
                            .any(|c| matches!(c, std::path::Component::ParentDir))
                }),
        );
    } else {
        collect(root, root, &mut paths, 0)?;
    }
    if paths.len() > FILE_COUNT_LIMIT {
        return Err("Project exceeds the snapshot file limit (20,000).".into());
    }
    let canonical_root = fs::canonicalize(root).map_err(|e| e.to_string())?;
    let mut limited = false;
    let mut files = BTreeMap::new();
    for relative in paths {
        let path = root.join(&relative);
        let metadata = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.to_string()),
        };
        if !metadata.is_file() || metadata.file_attributes() & 0x400 != 0 {
            continue;
        }
        // Reject paths traversing junctions out of the workspace.
        let canonical = match fs::canonicalize(&path) {
            Ok(path) => path,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.to_string()),
        };
        if !canonical.starts_with(&canonical_root) {
            continue;
        }
        let modified = metadata.modified().ok();
        let bytes = if metadata.len() <= LIMIT && metadata.len() <= budget {
            if let Some(old) = previous
                .filter(|_| !relative.ancestors().any(|path| invalidated.contains(path)))
                .and_then(|s| s.0.get(&relative))
                .filter(|old| {
                    old.len == metadata.len() && old.modified == modified && old.bytes.is_some()
                })
            {
                old.bytes.clone()
            } else {
                let file = match fs::File::open(&path) {
                    Ok(file) => file,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(error) => return Err(error.to_string()),
                };
                let mut bytes = Vec::new();
                file.take(LIMIT.min(budget) + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|e| e.to_string())?;
                (bytes.len() as u64 <= LIMIT.min(budget)).then(|| Arc::new(bytes))
            }
        } else {
            None
        };
        if let Some(bytes) = &bytes {
            budget -= bytes.len() as u64;
        } else {
            limited = true;
        }
        files.insert(
            relative,
            File {
                bytes,
                len: metadata.len(),
                modified,
            },
        );
    }
    Ok(Snapshot(files, limited))
}

fn equal(a: &File, b: &File) -> bool {
    match (&a.bytes, &b.bytes) {
        (Some(a), Some(b)) => a == b,
        _ => a.len == b.len && a.modified == b.modified,
    }
}

fn source(file: Option<&File>) -> Option<&str> {
    match file {
        None => Some(""),
        Some(f) => {
            let text = std::str::from_utf8(f.bytes.as_ref()?).ok()?;
            (!text.contains('\0')).then_some(text)
        }
    }
}

/// Line-oriented LCS with a bounded matrix; very large replacements use a single hunk.
pub fn diff<'a>(before: &'a str, after: &'a str) -> Vec<(char, &'a str)> {
    let a: Vec<_> = before.split_inclusive('\n').collect();
    let b: Vec<_> = after.split_inclusive('\n').collect();
    let prefix = a.iter().zip(&b).take_while(|(a, b)| a == b).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let (aa, bb) = (&a[prefix..a.len() - suffix], &b[prefix..b.len() - suffix]);
    let mut out: Vec<_> = a[..prefix].iter().map(|s| (' ', *s)).collect();
    if aa.len().saturating_mul(bb.len()) <= 4_000_000 {
        let width = bb.len() + 1;
        let mut table = vec![0u32; (aa.len() + 1) * width];
        for i in (0..aa.len()).rev() {
            for j in (0..bb.len()).rev() {
                table[i * width + j] = if aa[i] == bb[j] {
                    1 + table[(i + 1) * width + j + 1]
                } else {
                    table[(i + 1) * width + j].max(table[i * width + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < aa.len() || j < bb.len() {
            if i < aa.len() && j < bb.len() && aa[i] == bb[j] {
                out.push((' ', aa[i]));
                i += 1;
                j += 1;
            } else if i < aa.len()
                && (j == bb.len() || table[(i + 1) * width + j] >= table[i * width + j + 1])
            {
                out.push(('-', aa[i]));
                i += 1;
            } else {
                out.push(('+', bb[j]));
                j += 1;
            }
        }
    } else {
        out.extend(aa.iter().map(|s| ('-', *s)));
        out.extend(bb.iter().map(|s| ('+', *s)));
    }
    out.extend(a[a.len() - suffix..].iter().map(|s| (' ', *s)));
    out
}

pub fn report(baseline: &Snapshot, snapshot: Snapshot) -> Report {
    let mut changes = Vec::new();
    for path in baseline
        .0
        .keys()
        .chain(snapshot.0.keys())
        .collect::<BTreeSet<_>>()
    {
        let (before, after) = (baseline.0.get(path), snapshot.0.get(path));
        if before.zip(after).is_some_and(|(a, b)| equal(a, b)) {
            continue;
        }
        changes.push(change(path.clone(), before.cloned(), after.cloned(), false));
    }
    Report { snapshot, changes }
}

fn change(path: PathBuf, before: Option<File>, after: Option<File>, unsaved: bool) -> Change {
    let (added, removed, binary) =
        if let Some((before, after)) = source(before.as_ref()).zip(source(after.as_ref())) {
            let lines = diff(before, after);
            (
                lines.iter().filter(|line| line.0 == '+').count(),
                lines.iter().filter(|line| line.0 == '-').count(),
                false,
            )
        } else {
            (0, 0, true)
        };
    Change {
        path,
        before,
        after,
        added,
        removed,
        binary,
        unsaved,
    }
}

fn buffer_file(text: String) -> File {
    let len = text.len() as u64;
    File {
        bytes: (len <= LIMIT).then(|| Arc::new(text.into_bytes())),
        len,
        modified: None,
    }
}

impl Report {
    pub fn include_buffers(&mut self, buffers: Vec<(PathBuf, String, String)>) {
        let mut changes: BTreeMap<_, _> = std::mem::take(&mut self.changes)
            .into_iter()
            .map(|change| (change.path.clone(), change))
            .collect();
        for (path, disk, buffer) in buffers {
            if disk == buffer {
                continue;
            }
            let edit = change(
                path.clone(),
                Some(buffer_file(disk)),
                Some(buffer_file(buffer)),
                true,
            );
            changes.insert(path, edit);
        }
        self.changes = changes.into_values().collect();
    }
}

pub fn display_diff(change: &Change) -> Vec<(char, String)> {
    source(change.before.as_ref())
        .zip(source(change.after.as_ref()))
        .map(|(a, b)| {
            diff(a, b)
                .into_iter()
                .map(|(kind, s)| {
                    (
                        kind,
                        s.trim_end_matches('\n').trim_end_matches('\r').to_owned(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn undo(root: &Path, change: &Change) -> Result<(), String> {
    if change.unsaved {
        return Err("Use the editor to undo unsaved edits.".into());
    }
    let path = crate::project::safe_target(root, &root.join(&change.path))?;
    if fs::symlink_metadata(&path).is_ok_and(|m| m.file_attributes() & 0x400 != 0) {
        return Err("Cannot undo a linked file.".into());
    }
    let expected = match &change.after {
        Some(f) => Some(
            f.bytes
                .as_ref()
                .ok_or("This file is too large to undo.")?
                .as_slice(),
        ),
        None => None,
    };
    let replacement = match &change.before {
        Some(file) => Some(
            file.bytes
                .as_ref()
                .ok_or("This file is too large or outside the memory budget to undo.")?
                .as_slice(),
        ),
        None => None,
    };
    crate::file_safety::change(&path, expected, replacement).map_err(|error| error.to_string())
}

impl Change {
    fn status(&self) -> &'static str {
        if self.unsaved {
            "Unsaved"
        } else if self.before.is_none() {
            "Added"
        } else if self.after.is_none() {
            "Deleted"
        } else {
            "Modified"
        }
    }

    pub(crate) fn can_undo(&self) -> bool {
        !self.unsaved
            && self.before.as_ref().is_none_or(|file| file.bytes.is_some())
            && self.after.as_ref().is_none_or(|file| file.bytes.is_some())
    }
}

impl crate::App {
    pub(crate) fn change_row<'a>(
        &'a self,
        change: &'a Change,
        compact: bool,
    ) -> iced::Element<'a, crate::Message> {
        use crate::{MONO, Message, color, control_style};
        use iced::{
            Fill,
            widget::{button, container, row, text},
        };
        let selected = self.change_selection.as_ref() == Some(&change.path);
        iced::widget::responsive(move |size| {
            let path = change.path.to_string_lossy();
            let status = change.status();
            let mut entries = row![].spacing(6).align_y(iced::Center);
            let show_counts = !change.binary && (change.added > 0 || change.removed > 0);
            let mut reserved = 43.;
            let name_width = 12.;
            if show_counts {
                reserved +=
                    (format!("+{} −{}", change.added, change.removed).len() as f32 * 7.) + 9.;
            }
            let show_status = !compact || change.unsaved || !show_counts;
            if show_status {
                reserved += status.len() as f32 * 7. + 6.;
            }
            entries = entries
                .push(crate::icons::jetbrains(crate::entry_icon(&path, false), 16))
                .push(
                    container(
                        text(crate::editor::compact_label(
                            &path,
                            size.width - reserved,
                            name_width,
                        ))
                        .font(MONO)
                        .size(name_width)
                        .wrapping(iced::widget::text::Wrapping::None),
                    )
                    .width(Fill)
                    .clip(true),
                );
            if show_status {
                entries = entries.push(text(status).size(11).color(color(if change.unsaved {
                    0xe7bf7d
                } else {
                    palette::SECONDARY
                })));
            }
            if show_counts {
                entries = entries
                    .push(
                        text(format!("+{}", change.added))
                            .font(MONO)
                            .size(11)
                            .color(color(0x65ce99)),
                    )
                    .push(
                        text(format!("−{}", change.removed))
                            .font(MONO)
                            .size(11)
                            .color(color(0xed7777)),
                    );
            }
            crate::editor::editor_hint(
                button(entries.width(Fill).clip(true))
                    .padding([5, 8])
                    .width(Fill)
                    .style(move |_, status| control_style(status, selected))
                    .on_press(Message::ReviewChange(change.path.clone())),
                format!("{path}\n{status}"),
            )
        })
        .height(32)
        .into()
    }

    pub(crate) fn changes_view(&self) -> iced::Element<'_, crate::Message> {
        use crate::{Layout, MONO, Message, color, icon_label, quiet, surface};
        use iced::{
            Fill,
            widget::{button, column, container, row, scrollable, space, text},
        };
        let header = container(
            row![
                crate::icon("difference", 24),
                column![
                    text(format!("Changes · {}", self.changes.len())).size(16),
                    text("Saved since opening and unsaved editor changes")
                        .size(12)
                        .color(color(palette::SECONDARY))
                ]
                .spacing(4),
                space::horizontal(),
                button(text("Undo").size(13))
                    .padding([8, 12])
                    .on_press_maybe(
                        self.changes
                            .iter()
                            .any(Change::can_undo)
                            .then_some(Message::UndoChanges(None))
                    )
                    .style(|_, status| crate::control_style(status, false)),
                button(text("Refresh").size(13))
                    .padding([8, 12])
                    .on_press(Message::RefreshChanges)
                    .style(|_, status| crate::control_style(status, true)),
            ]
            .spacing(14)
            .align_y(iced::Center),
        )
        .padding([12, 14])
        .width(Fill)
        .style(|_| surface(palette::PANEL));
        let files = column(
            self.changes
                .iter()
                .map(|change| self.change_row(change, false)),
        )
        .spacing(1)
        .width(Fill);
        let list: iced::Element<'_, Message> = if self.changes.is_empty() {
            container(
                text(if let Some(error) = &self.change_error {
                    error.as_str()
                } else if self.change_baseline.is_none() {
                    "Taking the opening snapshot…"
                } else {
                    "No saved changes since opening this project."
                })
                .size(14)
                .color(color(palette::SECONDARY)),
            )
            .padding(24)
            .width(Fill)
            .into()
        } else {
            container(scrollable(files).style(crate::scrollbar_style).width(Fill))
                .max_height(if self.change_selection.is_some() {
                    220
                } else {
                    600
                })
                .into()
        };
        let card = container(column![header, list]).width(Fill).style(|_| {
            surface(palette::SIDEBAR).border(
                iced::border::rounded(14)
                    .color(color(palette::BORDER))
                    .width(1),
            )
        });
        let mut content = column![card].spacing(12).padding(14).height(Fill);
        if let Some(message) = self
            .change_error
            .as_ref()
            .filter(|_| !self.changes.is_empty())
        {
            content = content.push(text(message).size(12).color(color(0xe4bc79)));
        }
        if let Some(change) = self
            .change_selection
            .as_ref()
            .and_then(|p| self.changes.iter().find(|c| &c.path == p))
        {
            let path = change.path.to_string_lossy();
            let heading = iced::widget::responsive(move |size| {
                row![
                    crate::editor::editor_hint(
                        container(
                            text(crate::editor::compact_label(&path, size.width - 195., 12.))
                                .font(MONO)
                                .size(12)
                                .wrapping(iced::widget::text::Wrapping::None)
                        )
                        .clip(true)
                        .width(Fill),
                        path.to_string(),
                    ),
                    button("Open file")
                        .on_press_maybe(change.after.as_ref().map(|_| Message::OpenFile(
                            self.project.as_ref().unwrap().join(&change.path)
                        )))
                        .style(|_, status| crate::control_style(status, false)),
                    button("Undo file")
                        .on_press_maybe(
                            change
                                .can_undo()
                                .then_some(Message::UndoChanges(Some(change.path.clone())))
                        )
                        .style(|_, status| crate::control_style(status, false))
                ]
                .spacing(8)
                .align_y(iced::Center)
                .clip(true)
                .into()
            })
            .height(32);
            let lines = display_diff(change);
            let mut visible = vec![false; lines.len()];
            for (i, (kind, _)) in lines.iter().enumerate().filter(|(_, line)| line.0 != ' ') {
                let _ = kind;
                for keep in &mut visible[i.saturating_sub(3)..(i + 4).min(lines.len())] {
                    *keep = true;
                }
            }
            let mut rows = column![].spacing(0);
            let mut count = 0;
            let mut gap = false;
            let (mut old_line, mut new_line) = (0, 0);
            for (i, (kind, line)) in lines.into_iter().enumerate() {
                old_line += usize::from(kind != '+');
                new_line += usize::from(kind != '-');
                if !visible[i] {
                    gap = true;
                    continue;
                }
                if count >= 2000 {
                    rows=rows.push(text("Further lines omitted from this preview. Open the file to review the full contents.").size(12));
                    break;
                }
                if gap {
                    rows = rows.push(
                        container(text("⋯").font(MONO).size(12).color(color(palette::MUTED)))
                            .padding([4, 12]),
                    );
                    gap = false;
                }
                let (ink, bg) = match kind {
                    '+' => (0x82d6a6, 0x183025),
                    '-' => (0xf0a0a0, 0x382124),
                    _ => (palette::TEXT, palette::BACKGROUND),
                };
                rows = rows.push(
                    container(
                        row![
                            text(if kind == '+' {
                                String::new()
                            } else {
                                old_line.to_string()
                            })
                            .width(48)
                            .align_x(iced::Right)
                            .font(MONO)
                            .size(11)
                            .color(color(palette::SECONDARY)),
                            text(if kind == '-' {
                                String::new()
                            } else {
                                new_line.to_string()
                            })
                            .width(48)
                            .align_x(iced::Right)
                            .font(MONO)
                            .size(11)
                            .color(color(palette::SECONDARY)),
                            text(kind.to_string()).width(14).font(MONO).size(12),
                            text(line)
                                .font(MONO)
                                .size(12)
                                .width(Fill)
                                .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                        ]
                        .spacing(8)
                        .width(Fill)
                        .clip(true),
                    )
                    .padding([3, 12])
                    .width(Fill)
                    .style(move |_| surface(bg).color(color(ink))),
                );
                count += 1;
            }
            if change.binary {
                rows = rows.push(
                    text("Binary or large file changed. Line-level preview is unavailable.")
                        .size(13),
                );
            }
            if !change.binary && change.added == 0 && change.removed == 0 {
                rows = rows.push(container(text("No line changes.").size(13)).padding([8, 12]));
            }
            if change.unsaved {
                rows = column![
                    container(
                        text("Unsaved buffer compared with the last loaded or saved version.")
                            .size(12)
                    )
                    .padding([8, 12]),
                    rows,
                ];
            }
            content = content.push(
                container(
                    column![
                        container(heading)
                            .padding(12)
                            .width(Fill)
                            .style(|_| surface(palette::PANEL)),
                        scrollable(rows)
                            .height(Fill)
                            .width(Fill)
                            .style(crate::scrollbar_style)
                    ]
                    .height(Fill),
                )
                .height(Fill),
            );
        } else {
            content = content.push(space::vertical()).push(row![
                icon_label("code", "Return to editor", Message::Layout(Layout::Editor)),
                space::horizontal(),
                quiet("Refresh", Message::RefreshChanges)
            ]);
        }
        container(content)
            .height(Fill)
            .width(Fill)
            .style(|_| surface(palette::BACKGROUND))
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan(root: &Path, previous: Option<&Snapshot>) -> Result<Snapshot, String> {
        super::scan(root, previous, &BTreeSet::new())
    }

    #[test]
    fn snapshots_bound_retained_content_and_report_partial_coverage() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.txt"), "12345678").unwrap();
        fs::write(dir.path().join("b.txt"), "abcdefgh").unwrap();
        let snapshot = scan_with_budget(dir.path(), None, &BTreeSet::new(), 8).unwrap();
        assert!(snapshot.1);
        assert_eq!(
            snapshot
                .0
                .values()
                .filter_map(|file| file.bytes.as_ref())
                .map(|bytes| bytes.len())
                .sum::<usize>(),
            8
        );
        let cached = scan_with_budget(dir.path(), Some(&snapshot), &BTreeSet::new(), 8).unwrap();
        assert!(cached.1);
        assert_eq!(cached.0.len(), 2);
    }
    #[test]
    fn tracks_multiple_writers_creations_deletions_and_reverts() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("a.rs"), "one\ntwo\n").unwrap();
        fs::write(root.join("b.rs"), "old\n").unwrap();
        let baseline = scan(root, None).unwrap();
        fs::write(root.join("a.rs"), "one\nagent one\ntwo\n").unwrap();
        fs::remove_file(root.join("b.rs")).unwrap();
        fs::write(root.join("c.rs"), "agent two\n").unwrap();
        let r = report(&baseline, scan(root, None).unwrap());
        assert_eq!(r.changes.len(), 3);
        assert_eq!((r.changes[0].added, r.changes[0].removed), (1, 0));
        assert_eq!((r.changes[1].added, r.changes[1].removed), (0, 1));
        for c in &r.changes {
            undo(root, c).unwrap();
        }
        assert!(
            report(&baseline, scan(root, None).unwrap())
                .changes
                .is_empty()
        );
    }
    #[test]
    fn undo_refuses_newer_agent_edits() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.rs");
        fs::write(&p, "start").unwrap();
        let base = scan(d.path(), None).unwrap();
        fs::write(&p, "first").unwrap();
        let r = report(&base, scan(d.path(), None).unwrap());
        fs::write(&p, "second agent").unwrap();
        assert!(undo(d.path(), &r.changes[0]).is_err());
        assert_eq!(fs::read_to_string(p).unwrap(), "second agent");
    }
    #[test]
    fn line_diff_preserves_separated_edits_and_binary_changes() {
        let changes = diff("a\nb\nc\nd\n", "A\nb\nc\nD\n");
        assert_eq!(changes.iter().filter(|l| l.0 == '+').count(), 2);
        assert_eq!(changes.iter().filter(|l| l.0 == '-').count(), 2);
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("image.bin");
        fs::write(&p, [0, 1]).unwrap();
        let base = scan(d.path(), None).unwrap();
        fs::write(&p, [0, 2]).unwrap();
        assert!(report(&base, scan(d.path(), None).unwrap()).changes[0].binary);
    }

    #[test]
    fn watched_replacement_is_detected_even_when_size_and_timestamp_match() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let path = root.join("agent.rs");
        fs::write(&path, "first\n").unwrap();
        let baseline = scan(root, None).unwrap();
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        fs::write(&path, "other\n").unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(modified))
            .unwrap();
        let invalidated = BTreeSet::from([PathBuf::from("agent.rs")]);
        let snapshot = super::scan(root, Some(&baseline), &invalidated).unwrap();
        let report = report(&baseline, snapshot);
        assert_eq!(report.changes.len(), 1);
        assert_eq!(
            display_diff(&report.changes[0]),
            vec![('-', "first".into()), ('+', "other".into())]
        );
    }

    #[test]
    fn an_opened_folder_ignored_by_a_parent_repository_is_still_tracked() {
        let Some(git) = crate::project_files::git_path() else {
            return;
        };
        let directory = tempfile::tempdir().unwrap();
        let parent = directory.path();
        assert!(
            Command::new(git)
                .current_dir(parent)
                .args(["init", "-q"])
                .output()
                .unwrap()
                .status
                .success()
        );
        fs::write(parent.join(".gitignore"), "/ignored/\n").unwrap();
        let workspace = parent.join("ignored");
        fs::create_dir(&workspace).unwrap();
        let baseline = scan(&workspace, None).unwrap();
        fs::write(workspace.join("agent.rs"), "fn main() {}\n").unwrap();
        let result = report(&baseline, scan(&workspace, None).unwrap());
        assert_eq!(result.changes.len(), 1);
        assert_eq!(result.changes[0].added, 1);
    }

    #[test]
    fn unsaved_buffers_show_real_line_diffs_without_touching_disk() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let path = PathBuf::from("a.rs");
        fs::write(root.join(&path), "original\n").unwrap();
        let baseline = scan(root, None).unwrap();
        let mut report = report(&baseline, baseline.clone());
        report.include_buffers(vec![(path.clone(), "original\n".into(), "edited\n".into())]);
        let change = &report.changes[0];
        assert!(change.unsaved);
        assert_eq!((change.added, change.removed), (1, 1));
        assert_eq!(
            display_diff(change),
            vec![('-', "original".into()), ('+', "edited".into())]
        );
        assert!(!change.can_undo());
        assert_eq!(fs::read_to_string(root.join(path)).unwrap(), "original\n");
    }
}
