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

The UI bundles Google's complete Material Icons Regular font and name catalog in
`assets/fonts`, under the included Apache 2.0 license. Icons render locally through
Iced; no system font installation or network connection is needed. The shared
`src/icons.rs` helper accepts Material icon names and assigns colors to common file
types and project folders. Source: https://github.com/google/material-design-icons/tree/master/font.

The explorer and its sidebar actions use bundled JetBrains IntelliJ New UI SVGs
from `assets/jetbrains`, including file types, source/test/library folders, and the
IntelliJ Rust plugin's Rust icon. The original artwork, source manifest, and
licenses are included there. SVGs render at the current display scale. Material
Icons remain available for the other workbench controls.

The logo, application menus, and window controls share a custom Iced title bar.
Drag an empty part of the bar to move the window, double-click to maximize or
restore it, and drag its edges to resize. The close button uses the existing
unsaved-edit confirmation.

The slim title bar contains the logo, menus, sidebar toggle, and window controls;
Home is available in the activity rail. A narrow vertical
activity rail switches between Home, Files, Changes, Git, and Runtime, with settings
at the bottom. The rail remains available when the sidebar panel is collapsed.
Compact rounded file tabs sit inside the editor below its heading, including on
the right in Split view. File breadcrumbs below the tabs show the project-relative
path; selecting a folder reveals it in the explorer. The rail and compact controls
share the workbench's dark gray and muted purple theme.
Git displays
the current branch and working-tree status; Runtime lists live sessions, and
Changes lists the session's saved edits. File history remains available with
`Alt+Left` / `Alt+Right`. `Ctrl+plus` and `Ctrl+minus` enlarge
and shrink the window within the monitor bounds. In Code view, the bottom
terminal button or `Ctrl+backtick` opens an integrated terminal drawer.

The Group tab (`Ctrl+5`) shows saved changes across the entire project against an
in-memory snapshot taken when it opens. It polls independently of the terminal
sessions, so writes from multiple agents and external editors appear together,
including new and deleted files. Git projects respect Git ignore rules; the
fallback directory scan excludes common dependency and build directories.
Changes have added/removed line counts, inline diffs, and confirmed undo, which
skips files with newer disk contents or unsaved editor buffers. Binary files and
files over 2 MiB show a change indicator without a line diff; previews of very
large replacements use a single hunk. Snapshots reset when switching projects or
restarting the app, and do not attribute changes to individual agents.

Runtime detects configured agents at startup, every 30 seconds, and on refresh.
Discovery also checks the process/user/machine PATH, Windows App Paths, npm/bun/
pnpm installations, and common Python/uv/pipx, Scoop, WinGet, and local binary
directories. A catalog recognizes common agent command names; additional npm
CLIs need explicit coding-agent package metadata. Shell-profile functions and
arbitrary unknown executables cannot be reliably classified automatically; they
can be added as custom launchers. Discovery reads metadata without running the
candidate programs.

The **+ beside Agents** lists discovered agents, their call-out commands, and full
resolved paths. Selecting a row starts that exact executable in a Kestrel terminal.
Node-based npm entry points can launch directly even when their command shim
is missing from PATH. The terminal's + menu also includes discovered agents.
Its agent rows show local availability and offer Start, Install, or Set path.
Supported installers are [Claude Code through WinGet](https://code.claude.com/docs/en/setup),
[Codex through npm](https://github.com/openai/codex),
[Gemini CLI through npm](https://geminicli.com/docs/get-started/installation/), and
[OpenCode's official Windows archive](https://opencode.ai/docs/).
Each installation requires an explicit Yes in the app, naming its package and
source. Codex/Gemini installation also installs Node.js LTS through WinGet when
npm is missing, under that same confirmation. Custom launchers are configured
with Set path. CLI authentication remains in the agent's own interface.

Click a gutter line number or press F9 to set/clear one debug stop per file.
Choose an agent and use Send debug to submit the editor's current snapshot from
line 1 through that stop, including unsaved edits. Existing agent terminals receive
the request directly; supported agents can start with it as their initial prompt.
New-agent startup prompts are limited to 6,000 UTF-16 units to fit Windows command
limits. No prompt is sent to a generic shell. Debug stops bound the AI request;
they do not pause execution or enforce the agent's subsequent tool use. A real
execution debugger would require a debugger adapter.

Hot reload (Ctrl+F5) saves through the existing conflict checks, reloads the file,
and refreshes diagnostics. A running project dev server is responsible for its app
hot reload; Kestrel does not start arbitrary build or server commands. Long code
lines scroll horizontally with a fixed line-number gutter. Split view stacks the
editor and terminal when its available content width falls below 760px.

Runtime polish uses the existing graphite theme: 4px spacing steps, neutral
agent rows, three text roles, and semantic status colors. Agent actions and live
sessions are separate sections; no decorative images or animation were added.
Direction: compact, exact, calm; the workbench's line markers and live session
state supply its visual emphasis. This polish follows
[Unslop by Damir Sokolovsky](https://heydamir.design/unslop), CC BY 4.0.

Window edges/corners, the sidebar boundary, editor/terminal dividers, the editor's
terminal drawer, and disk-comparison panes show resize cursors and support dragging.
The settings window has a bottom-right resize grip. Pane sizes are clamped so both
sides remain visible. Resize choices are kept for the current app session.
Scrollbars have consistent neutral tracks and visible thumbs, including a terminal
scrollback bar when the active terminal has history. Full-screen terminal programs
manage their own internal scrolling; the outer bar does not fabricate history.

```powershell
cargo test --locked --manifest-path native/Cargo.toml
cargo test --locked --manifest-path src-tauri/Cargo.toml
```
