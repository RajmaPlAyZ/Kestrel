# Kestrel

A Windows workbench built with [Iced](https://github.com/iced-rs/iced) and WGPU. It embeds [Herdr](https://github.com/RajmaPlAyZ/herdr) and opens a Runtime session when a project loads.

## Build

Requires the Windows MSVC Rust toolchain. The build embeds a Herdr binary — by default it expects `../herdr/target/release/herdr.exe` relative to this directory. Set `KESTREL_HERDR_EXE` to point to a different path.

```powershell
cargo build --release --locked
.\target\release\kestrel-native.exe
```

## Test

```powershell
cargo test --locked
```

## What it does

| Area | Features |
| --- | --- |
| Home | Open folder, Git clone, project history, installer cleanup |
| File explorer | Expand folders, create/delete files and folders, follow agent edits |
| Editor | Multi-tab UTF-8, syntax highlighting, find, undo/redo, disk compare, conflict-safe save |
| Terminal | Herdr Runtime by default, shell tabs, pane splits, direct agent tabs, send selection |
| Agents | Discovery across PATH/npm/WinGet/Scoop, one-click install with confirmation, custom launchers |
| Changes | Session diff against open-time snapshot, inline diffs, confirmed undo |
| Git | Branch and working-tree status |
| Debug | Per-file debug stops, send editor snapshot to any running agent |
| Settings | Launcher overrides, OpenCode model profiles, MCP servers |

## Stack

- **Iced 0.14** — UI framework (WGPU renderer)
- **iced_term** (vendored, MIT) — Alacritty terminal over ConPTY
- **Herdr** (embedded) — multiplexed agent Runtime
- **Material Icons Regular** — bundled icon font (Apache 2.0)
- **JetBrains IntelliJ New UI SVGs** — file-type icons (Apache 2.0)

Runtime state and settings are stored under `%LOCALAPPDATA%\Kestrel\Native Preview`.
