//! Google Material Icons, bundled with the app for offline use.
use iced::{
    Font,
    widget::{Text, text},
};
use std::{collections::HashMap, sync::LazyLock};

pub const FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/MaterialIcons-Regular.ttf");
const FONT: Font = Font::with_name("Material Icons");
static CODEPOINTS: LazyLock<HashMap<&'static str, char>> = LazyLock::new(|| {
    include_str!("../assets/fonts/MaterialIcons-Regular.codepoints")
        .lines()
        .filter_map(|line| {
            let (name, hex) = line.split_once(' ')?;
            Some((
                name,
                char::from_u32(u32::from_str_radix(hex.trim(), 16).ok()?)?,
            ))
        })
        .collect()
});

/// Accepts any name in Google's complete bundled icon catalog, plus UI aliases.
pub fn icon(name: &str, size: u32) -> Text<'static> {
    let (material, tint) = match name {
        "sidebar" => ("vertical_split", 0xb5b8cd),
        "split" => ("view_quilt", 0xb5b8cd),
        "branch" => ("account_tree", 0xb5b8cd),
        "trash" => ("delete_outline", 0xb5b8cd),
        "plus" => ("add", 0xb5b8cd),
        "new-file" => ("note_add", 0xb5b8cd),
        "new-folder" => ("create_new_folder", 0xb5b8cd),
        "chevron" => ("chevron_right", 0x9399a5),
        "down" => ("expand_more", 0x9399a5),
        "open" => ("folder_open", 0xc6c9ed),
        "folder" => ("folder", 0x90a4ae),
        "folder-src" => ("snippet_folder", 0x76c96b),
        "folder-build" => ("folder_special", 0xeaaa69),
        "folder-git" => ("folder_special", 0xe2818b),
        "folder-vendor" => ("folder_copy", 0xb9ce42),
        "folder-test" => ("folder_special", 0x58bcb8),
        "rust" => ("settings", 0xed713e),
        "typescript" => ("code", 0x80b4ef),
        "javascript" => ("javascript", 0xe5c74b),
        "python" => ("code", 0x73b5df),
        "json" => ("data_object", 0xe2c24f),
        "toml" => ("tune", 0xd78e67),
        "lock" => ("lock", 0xe9c650),
        "markdown" => ("info", 0x60aeee),
        "binary" => ("terminal", 0xe97853),
        "database" => ("storage", 0xe6c34a),
        "file" => ("insert_drive_file", 0x90a4ae),
        other => (other, 0xb5b8cd),
    };
    let glyph = CODEPOINTS.get(material).copied().unwrap_or('\u{e24d}');
    text(glyph.to_string())
        .font(FONT)
        .size(size)
        .width(size)
        .height(size)
        .line_height(1.0)
        .center()
        .color(crate::color(tint))
}

pub fn entry_icon(name: &str, directory: bool) -> &'static str {
    let name = name.to_ascii_lowercase();
    if directory {
        return match name.as_str() {
            "src" | "app" | "components" => "folder-src",
            "target" | "build" | "debug" | "release" | "dist" => "folder-build",
            ".git" | ".github" => "folder-git",
            "vendor" | "node_modules" => "folder-vendor",
            "tests" | "test" | "examples" => "folder-test",
            _ => "folder",
        };
    }
    match name.rsplit('.').next().unwrap_or("") {
        "rs" => "rust",
        "ts" | "tsx" => "typescript",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "py" | "pyi" => "python",
        "json" | "jsonc" => "json",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "lock" => "lock",
        "md" | "mdx" => "markdown",
        "exe" | "dll" | "bin" => "binary",
        "pdb" | "db" | "sqlite" => "database",
        "css" | "scss" | "sass" => "css",
        "html" | "htm" => "html",
        "xml" | "svg" => "xml",
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "ico" => "image",
        "sh" | "ps1" | "bat" | "cmd" => "shell",
        "gitignore" => "gitignore",
        _ => "file",
    }
}

static JETBRAINS: LazyLock<HashMap<&'static str, iced::widget::svg::Handle>> =
    LazyLock::new(|| {
        macro_rules! bundled {
        ($($name:literal),* $(,)?) => {
            HashMap::from([$(($name, iced::widget::svg::Handle::from_memory(
                include_bytes!(concat!("../assets/jetbrains/", $name, ".svg")).as_slice()
            ))),*])
        };
    }
        bundled![
            "folder",
            "folder-src",
            "folder-build",
            "folder-git",
            "folder-vendor",
            "folder-test",
            "file",
            "rust",
            "python",
            "typescript",
            "javascript",
            "json",
            "toml",
            "yaml",
            "lock",
            "markdown",
            "binary",
            "database",
            "home",
            "sidebar",
            "new-file",
            "new-folder",
            "refresh",
            "chevron",
            "down",
            "layers",
            "send",
            "settings",
            "css",
            "html",
            "xml",
            "image",
            "shell",
            "gitignore"
        ]
    });

/// Original JetBrains dark-theme SVG artwork; embedded and scaled without rasterization.
pub fn jetbrains(name: &str, size: u32) -> iced::widget::Svg<'static> {
    iced::widget::svg(JETBRAINS.get(name).unwrap_or(&JETBRAINS["file"]).clone())
        .width(size)
        .height(size)
}

// Single-color navigation artwork for the compact activity rail. File-type
// illustrations in the explorer continue to use the bundled JetBrains pack.
static RAIL: LazyLock<HashMap<&'static str, iced::widget::svg::Handle>> = LazyLock::new(|| {
    let paths = [
        (
            "home",
            r#"<path d="m3 10 9-7 9 7v10a1 1 0 0 1-1 1h-5v-7H9v7H4a1 1 0 0 1-1-1Z"/>"#,
        ),
        (
            "files",
            r#"<rect x="5" y="5" width="12" height="16" rx="2"/><path d="m9 5 1-3h9l3 4-3 13h-2M10 2l-1 3"/>"#,
        ),
        (
            "git",
            r#"<circle cx="6" cy="4" r="2"/><circle cx="6" cy="20" r="2"/><circle cx="18" cy="4" r="2"/><path d="M6 6v12m12-12v3a5 5 0 0 1-5 5H6"/>"#,
        ),
        (
            "runtime",
            r#"<rect x="3" y="3" width="7" height="7" rx="1.5"/><rect x="14" y="3" width="7" height="11" rx="1.5"/><rect x="3" y="14" width="7" height="7" rx="1.5"/><rect x="14" y="18" width="7" height="3" rx="1.5"/>"#,
        ),
        (
            "changes",
            r#"<rect x="4" y="5" width="16" height="16" rx="3"/><path d="m8 3 1 3m6-3 1 3m-8 8 3 3 5-6"/>"#,
        ),
        (
            "settings",
            r#"<path d="m9 3 1-1h4l1 3 3 1 3 1v4l-2 1-1 3 1 3-3 3-3-1-3 1-2-2-3-1v-4l2-2V8L5 6l3-3Z"/><circle cx="12" cy="12" r="3"/>"#,
        ),
    ];
    paths.into_iter().map(|(name, paths)| (name, iced::widget::svg::Handle::from_memory(
        format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#9b9e9b" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">{paths}</svg>"##).into_bytes()
    ))).collect()
});

pub fn rail(name: &str, selected: bool) -> iced::widget::Svg<'static> {
    iced::widget::svg(RAIL.get(name).unwrap_or(&RAIL["files"]).clone())
        .width(20)
        .height(20)
        .style(move |_, _| iced::widget::svg::Style {
            color: Some(crate::color(if selected { 0xe5e6f0 } else { 0x999fb0 })),
        })
}
