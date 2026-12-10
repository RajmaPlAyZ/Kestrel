# Kestrel Native Preview

The Windows preview uses Iced and WGPU for the workbench and Alacritty Terminal over ConPTY for terminal tabs. It embeds the same Herdr build as Kestrel 0.4.0 and opens Runtime when a project loads. The production Tauri frontend is the reference for visual and workflow parity.

## Build and run

Use the Windows Rust MSVC toolchain. By default, the build expects `herdr/target/release/herdr.exe` in the sibling Herdr checkout. Set `KESTREL_HERDR_EXE` if the matching executable lives elsewhere. From the Kestrel repository root:

```powershell
cargo build --locked --manifest-path native/Cargo.toml
.\native\target\debug\kestrel-native.exe
```

The preview reads an existing Herdr configuration and stores its runtime files and session state under `%LOCALAPPDATA%\Kestrel\Native Preview`. If no shared Herdr configuration exists, it seeds its own preferences there.

Agent launcher overrides, model settings, and MCP servers are stored in the preview's `agent-settings.json`. API key entries refer to environment variable names.

## Scope

| Workflow | Preview status |
| --- | --- |
| Project home | Open a folder, clone a repository, open recent projects from File, and confirm cleanup of older installers |
| Workspace | Expand folders, create or delete entries, and follow file changes |
| Terminal | Embedded Herdr by default, managed agent launch, shell tabs, pane splits, session inventory, direct agent tabs, optional PowerShell, editor links, and send selection |
| Agent settings | Built-in and custom launchers, executable picker, argument lists, OpenCode model profiles, and remote or local MCP servers |
| Editor | Multiple UTF-8 tabs, line numbers, syntax highlighting, find, clipboard operations, undo and redo, external edits, disk comparison, and conflict-safe saves |
| Diagnostics | Live syntax checks for JavaScript, TypeScript, JSX/TSX, Rust, Python, JSON and TOML, plus a JavaScript/TypeScript debugger-statement warning |
| Remaining parity | Monaco's language-service intelligence, side-by-side diff decorations, automatic migration from Tauri's saved settings, exhaustive agent checks, comparative benchmarks, and the Windows installer |

The vendored MIT-licensed `iced_term` 0.8.0 adapter routes terminal URLs and file locations through the app. Kestrel opens HTTP and HTTPS links in the browser and resolves file links inside the active project.

```powershell
cargo test --locked --manifest-path native/Cargo.toml
cargo test --locked --manifest-path src-tauri/Cargo.toml
```
