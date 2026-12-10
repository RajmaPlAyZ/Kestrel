# Kestrel v1.0.0 Release

## Release Package

**File:** `Kestrel-v1.0.0-Windows-x64.zip` (19.38 MB)

### Contents
- `Kestrel.exe` (55.55 MB) - Main application executable
- `Install.ps1` - PowerShell installer script (creates shortcuts, sets up paths)
- `Uninstall.ps1` - PowerShell uninstaller script
- `README.txt` - Installation instructions and release notes
- `kestrel.ico` - Application icon

### Installation Methods

#### Method 1: Using the Installer Script (Recommended)
1. Extract `Kestrel-v1.0.0-Windows-x64.zip`
2. Right-click `Install.ps1` → "Run with PowerShell"
   - For system-wide install: Run PowerShell as Administrator first
   - For current user only: Run normally
3. Follow the prompts

The installer will:
- Copy Kestrel.exe to `C:\Program Files\Kestrel` (admin) or `%LOCALAPPDATA%\Programs\Kestrel` (user)
- Create Start Menu shortcut
- Optionally create desktop shortcut

#### Method 2: Manual Installation
1. Extract `Kestrel-v1.0.0-Windows-x64.zip`
2. Copy `Kestrel.exe` to your preferred location
3. Create shortcuts manually if desired

### Uninstallation
Run `Uninstall.ps1` with PowerShell, or manually delete the installation folder and shortcuts.

## Bug Fixes in v1.0.0

### 1. Runtime Lock (os error 5) - FIXED
**Problem:** Multiple instances of herdr runtime prevented new terminals/agents from opening due to locked `runtime.exe` file.

**Solution:** Implemented content-stamped runtime binaries (`runtime-<hash>.exe`) that allow multiple versions to coexist. New builds install alongside running copies instead of replacing them.

**Technical Details:**
- Uses SHA-256 hash of runtime content as filename suffix
- Best-effort cleanup of old runtime copies during installation
- Added test: `install_survives_a_locked_runtime_copy`

### 2. Debug Button for Custom Agents - FIXED
**Problem:** Debug button showed "Start this custom agent first" error for custom agents (like Antigravity), only worked for hardcoded agents (Claude, Codex, OpenCode, Gemini).

**Solution:** Implemented delayed bracketed-paste injection for agents that don't accept `--prompt` CLI argument.

**Technical Details:**
- Added `Launch::accepts_prompt_arg()` helper to identify CLI-capable agents
- Agents without CLI support get debug data via bracketed-paste after 3.5s settle delay
- Fixed bracketed-paste sequence: `\x1b[200~...\x1b[201~\r` (added missing `\r` to submit)
- Improved `send_selection` target priority: active → debug_agent match → any agent → any terminal

### 3. Herdr Startup Message - FIXED
**Problem:** herdr's "client + endpoint: runtime.toml; herdr config check" status line appeared in Runtime tabs.

**Solution:** Suppressed herdr startup diagnostic in embedded mode.

**Technical Details:**
- Added `HERDR_EMBEDDED=1` environment variable set by Kestrel's `runtime_env()`
- Modified herdr's `App::new()` to skip `config_diagnostic` when embedded
- Patched: `herdr/src/app/mod.rs` lines 390-407

## Build System Improvements

### Auto-Download Zig Toolchain
The build system now automatically downloads Zig 0.16.0 (169 MB) on first build and caches it in `target/debug/build/`. No manual Zig installation required.

**Technical Details:**
- Downloads from https://ziglang.org/download/0.16.0/
- Cached in build output directory (not committed to git)
- Respects existing `ZIG` environment variable if set
- Uses PowerShell for download and extraction

### Single-Command Build
```bash
cargo run
```
Automatically:
1. Downloads Zig 0.16.0 (if needed)
2. Builds herdr runtime with bundled dependencies
3. Embeds runtime in Kestrel
4. Builds Kestrel native app

## Testing
All 20 tests passing:
- Runtime installation with locked copies
- Content-stamped binary generation
- Agent prompt argument detection
- Debug paste injection timing
- Send selection target priority

## Requirements
- **OS:** Windows 10/11 (64-bit)
- **Build:** Rust 1.96.1+ (for development)
- **Runtime:** No additional dependencies

## GitHub Repository
https://github.com/RajmaPlAyZ/Kestrel

## License
MIT License
