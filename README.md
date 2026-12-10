# Kestrel

A Windows workbench built with [Iced](https://github.com/iced-rs/iced) and WGPU. It embeds [Herdr](https://github.com/RajmaPlAyZ/herdr) and opens a Runtime session when a project loads.

## Build

Supports Windows x64 with the Visual Studio C++ build tools and Windows SDK. Rust 1.96.1 is pinned in `rust-toolchain.toml`. The vendored runtime requires Zig 0.16.0. Set `ZIG` to your installed executable, or run the setup script, which verifies the official archive's SHA-256 before extraction.

Each build compiles the vendored Herdr source with its lockfile, target, and matching profile. Missing runtime prerequisites fail the build. Existing executables and `KESTREL_HERDR_EXE` cannot bypass compilation. The build script does not download toolchains; Rustup may install the pinned Rust toolchain when Cargo is first invoked.

```powershell
. .\scripts\setup-zig.ps1
cargo build --release --locked
.\scripts\build-installer.ps1
```

The portable executable, offline per-user installer, and SHA-256 checksums are written to `target/distribution`. The installer bundles the compiled Herdr runtime and registers a Start menu shortcut and Windows uninstall entry. Git and individual agent CLIs are configured separately.

## Test

```powershell
. .\scripts\setup-zig.ps1
cargo install cargo-audit --version 0.22.2 --locked
.\scripts\check.ps1 -Release
```

The check script runs formatting, strict Clippy, the vendored LRU panic-safety tests, isolated application tests, both dependency audits, and an optional release build plus runtime smoke test. Release checks verify Windows x64 architecture, static MSVC runtime linkage, and that the embedded runtime matches the source-built release executable. The smoke test starts the embedded runtime in a temporary profile and executes a shell command without opening the GUI. The Windows CI workflow runs the release checks on a fresh runner.

Dependency maintenance notices and remaining release acceptance work are tracked in [SECURITY-MAINTENANCE.md](SECURITY-MAINTENANCE.md). Generated executables require signing and clean-machine packaging acceptance before public distribution.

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
| Debug | Mark a line with F9 or the gutter and paste code through that line into the active terminal |
| Settings | Launcher overrides, OpenCode model profiles, MCP servers |

## Stack

- **Iced 0.14** — UI framework (WGPU renderer)
- **iced_term** (vendored, MIT) — Alacritty terminal over ConPTY
- **Herdr** (embedded) — multiplexed agent Runtime
- **Material Icons Regular** — bundled icon font (Apache 2.0)
- **JetBrains IntelliJ New UI SVGs** — file-type icons (Apache 2.0)

Runtime state and settings are stored under `%LOCALAPPDATA%\Kestrel\Native Preview`.

Saving and undoing existing text files hold an exclusive Windows file handle while comparing and updating the contents. Previous contents are stored in `recovery` under that data directory, with a JSON file identifying the original path. Up to 100 previous-file copies are retained; the newest backup for a path replaces its older backup. Remote model/MCP services and clones require encrypted transport; HTTP is supported only for loopback model/MCP endpoints. Running project ESLint asks for confirmation because it executes project code.
