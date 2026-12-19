//! Bundled icon artwork for the workbench.
use crate::palette;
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
        "sidebar" => ("vertical_split", palette::SECONDARY),
        "split" => ("view_quilt", palette::SECONDARY),
        "branch" => ("account_tree", palette::SECONDARY),
        "trash" => ("delete_outline", palette::SECONDARY),
        "plus" => ("add", palette::SECONDARY),
        "new-file" => ("note_add", palette::SECONDARY),
        "new-folder" => ("create_new_folder", palette::SECONDARY),
        "chevron" => ("chevron_right", palette::MUTED),
        "down" => ("expand_more", palette::MUTED),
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
        other => (other, palette::SECONDARY),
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
    // Some project files carry their type in the name instead of a suffix.
    match name.rsplit(['/', '\\']).next().unwrap_or(&name) {
        "dockerfile"
        | "containerfile"
        | ".dockerignore"
        | "compose.yaml"
        | "compose.yml"
        | "docker-compose.yaml"
        | "docker-compose.yml" => return "docker",
        "makefile" | "gnumakefile" | "cmakelists.txt" | ".editorconfig" | ".env" => return "config",
        ".gitignore" | ".gitattributes" | ".gitmodules" => return "gitignore",
        "license" | "licence" | "readme" | "changelog" => return "text",
        name if name.starts_with("dockerfile.") || name.starts_with("containerfile.") => {
            return "docker";
        }
        name if name.starts_with(".env.") => return "config",
        _ => {}
    }
    match name.rsplit_once('.').map_or("", |(_, extension)| extension) {
        "c" => "c",
        "cc" | "cpp" | "cxx" | "c++" | "h" | "hh" | "hpp" | "hxx" | "inl" => "cpp",
        "java" => "java",
        "rs" => "rust",
        "ts" | "tsx" => "typescript",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "py" | "pyi" => "python",
        "json" | "jsonc" => "json",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "lock" => "lock",
        "md" | "mdx" => "markdown",
        "exe" | "dll" | "bin" | "obj" | "o" | "lib" | "class" | "wasm" => "binary",
        "db" | "sqlite" | "sqlite3" | "sql" => "database",
        "zip" | "7z" | "rar" | "tar" | "gz" | "bz2" | "xz" | "zst" | "jar" => "archive",
        "txt" | "log" | "csv" | "tsv" => "text",
        "ini" | "cfg" | "conf" | "properties" | "cmake" | "mk" => "config",
        "css" | "scss" | "sass" => "css",
        "html" | "htm" => "html",
        "xml" | "svg" => "xml",
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "ico" | "bmp" | "avif" | "tiff" | "tif" => {
            "image"
        }
        "sh" | "bash" | "zsh" | "fish" | "ps1" | "psm1" | "bat" | "cmd" => "shell",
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
            "c",
            "cpp",
            "java",
            "archive",
            "config",
            "docker",
            "text",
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

/// Bundled dark-theme SVG artwork, scaled without rasterization.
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
            "chat",
            r#"<path d="M6 3h12a3 3 0 0 1 3 3v10a3 3 0 0 1-3 3H9l-6 3V6a3 3 0 0 1 3-3ZM8 9h8m-8 5h5"/>"#,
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
            color: Some(crate::color(if selected {
                palette::TEXT
            } else {
                0x999fb0
            })),
        })
}

/// Brand marks from thesvg.org, bundled so agent menus also work offline.
pub fn agent(id: &str, name: &str, size: u32) -> iced::Element<'static, crate::Message> {
    let identity = format!("{id} {name}").to_ascii_lowercase();
    let (bytes, monochrome): (&[u8], bool) = if identity.contains("claude") {
        (include_bytes!("../assets/agents/claude.svg"), false)
    } else if identity.contains("codex") {
        (include_bytes!("../assets/agents/codex.svg"), true)
    } else if identity.contains("gemini") {
        (include_bytes!("../assets/agents/gemini.svg"), false)
    } else if identity.contains("opencode") {
        (include_bytes!("../assets/agents/opencode.svg"), true)
    } else if identity.contains("copilot") {
        (include_bytes!("../assets/agents/github-copilot.svg"), true)
    } else if identity.contains("cursor") {
        (include_bytes!("../assets/agents/cursor.svg"), true)
    } else if identity.contains("cline") {
        (include_bytes!("../assets/agents/cline.svg"), true)
    } else if identity.contains("qwen") {
        (include_bytes!("../assets/agents/qwen.svg"), false)
    } else if identity.contains("amazon") || identity.contains("qcli") {
        (include_bytes!("../assets/agents/amazon-q.svg"), false)
    } else {
        return icon("terminal", size).into();
    };
    iced::widget::svg(iced::widget::svg::Handle::from_memory(bytes))
        .width(size as f32)
        .height(size as f32)
        .style(move |_, _| iced::widget::svg::Style {
            color: monochrome.then(|| crate::color(0xe1e4ee)),
        })
        .into()
}

// Rounded outlines and small color accents keep these controls readable at toolbar size.
static WORKBENCH: LazyLock<HashMap<&'static str, iced::widget::svg::Handle>> = LazyLock::new(
    || {
        let artwork = [
            (
                "new-file",
                r##"
            <path d="M12 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h7l5 5v3M12 3v5h5"
                  stroke="#a5d8ff" fill="#264e75"/>
            <path d="M7 12h4m-4 4h2" stroke="#a5d8ff"/>
            <path d="M18 13v8m-4-4h8" stroke="#d0b7ff"/>
        "##,
            ),
            (
                "new-folder",
                r##"
            <path d="M12 20H4a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2h5l2 2h8a2 2 0 0 1 2 2v3"
                  stroke="#ffd38f" fill="#644e39"/>
            <path d="M3 10h17" stroke="#ffd38f"/>
            <path d="M18 14v7m-3.5-3.5h7" stroke="#9ef2d8"/>
        "##,
            ),
            (
                "refresh",
                r##"
            <path d="M5 8a8 8 0 0 1 13-2l2 3M20 4v5h-5" stroke="#b2f3e4"/>
            <path d="M19 16a8 8 0 0 1-13 2l-2-3m0 5v-5h5" stroke="#70d7bc"/>
        "##,
            ),
            (
                "split",
                r##"
            <rect x="2.5" y="4" width="19" height="16" rx="3" stroke="#b6dcff" fill="#294d80"/>
            <path d="M12 5v14" stroke="#b6dcff"/>
            <path d="M6 9h2.5m-2.5 4h2.5" stroke="#9cf1dc"/>
            <path d="M15.5 9H18m-2.5 4H18" stroke="#d7bbff"/>
        "##,
            ),
            (
                "smart_toy",
                r##"
            <path d="M12 7V4m-9 7v5m18-5v5" stroke="#d6baff"/>
            <circle cx="12" cy="3" r="1.5" fill="#a7f3df"/>
            <rect x="5" y="7" width="14" height="13" rx="4" stroke="#d6baff" fill="#57457e"/>
            <path d="M9 12v1m6-1v1" stroke="#c1ffe8"/>
            <path d="M10.5 16h3" stroke="#d6baff"/>
        "##,
            ),
            (
                "plus",
                r##"
            <circle cx="12" cy="12" r="9" stroke="#8be6bd" fill="#255d57"/>
            <path d="M12 7.5v9m-4.5-4.5h9" stroke="#d2ffeb"/>
        "##,
            ),
            (
                "code",
                r##"
            <path d="m7.5 6.5-5 5.5 5 5.5" stroke="#97d6ff"/>
            <path d="m16.5 6.5 5 5.5-5 5.5" stroke="#c3adff"/>
            <path d="m14 4.5-4 15" stroke="#ffd391"/>
        "##,
            ),
            (
                "terminal",
                r##"
            <rect x="2.5" y="4" width="19" height="16" rx="3" stroke="#94e0f5" fill="#173d55"/>
            <path d="m7 8.5 3.5 3.5L7 15.5m6.5 0H17" stroke="#aff0bc"/>
        "##,
            ),
            (
                "difference",
                r##"
            <path d="M5 6H3v14a1 1 0 0 0 1 1h13" stroke="#a7aef1"/>
            <rect x="7" y="3" width="14" height="15" rx="2.5" stroke="#d7c2ff" fill="#453e72"/>
            <path d="M14 6v5m-2.5-2.5h5" stroke="#adf5ca"/>
            <path d="M11.5 14.5h5" stroke="#ffb7a9"/>
        "##,
            ),
        ];
        artwork
        .into_iter()
        .map(|(name, shapes)| {
            let svg = format!(
                "<svg xmlns='http://www.w3.org/2000/svg' width='24' height='24' viewBox='0 0 24 24' fill='none' stroke-width='2.2' stroke-linecap='round' stroke-linejoin='round'>{shapes}</svg>"
            );
            (name, iced::widget::svg::Handle::from_memory(svg.into_bytes()))
        })
        .collect()
    },
);

/// Compact toolbar set: 16px grid, 1.5px strokes, and a 2px safe area.
pub fn toolbar(name: &str, size: u32) -> iced::Element<'static, crate::Message> {
    if let Some(artwork) = WORKBENCH.get(name) {
        return iced::widget::svg(artwork.clone())
            .width(size)
            .height(size)
            .into();
    }
    toolbar_tinted(
        name,
        size,
        if name == "breakpoint-active" {
            0xe28585
        } else {
            0xb8bfce
        },
    )
}

pub fn toolbar_tinted(name: &str, size: u32, tint: u32) -> iced::Element<'static, crate::Message> {
    let paths = match name {
        "terminal" => {
            "<rect x='2' y='3' width='12' height='10' rx='1.5'/><path d='m5 6 2 2-2 2m4 0h2'/>"
        }
        "plus" => "<path d='M8 3v10M3 8h10'/>",
        "send" => "<path d='m2.5 3 11 5-11 5 2-5-2-5Zm2 5h9'/>",
        "send-selection" => "<path d='M2 3h8M2 6h6M2 9h4m3 2h5m-2-2 2 2-2 2'/>",
        "close" => "<path d='m4 4 8 8m0-8-8 8'/>",
        "check" => "<path d='m3 8 3.5 3.5L13 5'/>",
        "save" => "<path d='M3 2.5h8l2 2V13H3V2.5Zm2 0v4h5v-4M5 13V9h6v4'/>",
        "autorenew" => {
            "<path d='M13 6a5 5 0 0 0-8.5-2L3 5.5m0-3v3h3M3 10a5 5 0 0 0 8.5 2l1.5-1.5m0 3v-3h-3'/>"
        }
        "breakpoint" | "breakpoint-active" => {
            "<path d='m5.5 2.5-3 3v5l3 3h5l3-3v-5l-3-3h-5Z'/><circle cx='8' cy='8' r='1.25'/>"
        }
        _ => return icon(name, size).color(crate::color(tint)).into(),
    };
    iced::widget::svg(iced::widget::svg::Handle::from_memory(
        format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16' fill='none' stroke='#b8bfce' stroke-width='1.5' stroke-linecap='round' stroke-linejoin='round'>{paths}</svg>").into_bytes(),
    ))
    .width(size as f32).height(size as f32)
    .style(move |_, _| iced::widget::svg::Style { color: Some(crate::color(tint)) })
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognized_file_types_resolve_to_bundled_artwork() {
        for (name, expected) in [
            ("main.c", "c"),
            ("src/main.CPP", "cpp"),
            ("Main.JAVA", "java"),
            (r"project\nested\Dockerfile.dev", "docker"),
            (r"project\nested\.env.local", "config"),
            ("bundle.tar.gz", "archive"),
            ("README", "text"),
            ("screen.png", "image"),
            ("DESIGN.md", "markdown"),
            ("code.html", "html"),
            ("unknown.ssss", "file"),
        ] {
            assert_eq!(entry_icon(name, false), expected);
            assert!(JETBRAINS.contains_key(expected));
        }
        assert_eq!(entry_icon("main.c", true), "folder");
    }
}
