<div align="center">
  <img src="https://yourimageshare.com/ib/oG54frZExC.png" alt="Kestrel Logo" width="104" height="104" />
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="128" y2="128" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#090D16" />
      <stop offset="100%" stop-color="#1E293B" />
    </linearGradient>
    <linearGradient id="wing" x1="28" y1="24" x2="104" y2="104" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#38BDF8" />
      <stop offset="100%" stop-color="#0284C7" />
    </linearGradient>
  </defs>
  <rect width="128" height="128" rx="28" fill="url(#bg)" />
  <rect x="2" y="2" width="124" height="124" rx="26" stroke="#38BDF8" stroke-opacity="0.3" stroke-width="2" />
  <path d="M98 28L56 54L30 44L46 66L28 96L62 78L86 100L76 68L98 28Z" fill="url(#wing)" />
  <path d="M98 28L76 68L62 78L72 56L98 28Z" fill="#E0F2FE" fill-opacity="0.7" />
</svg>

# Kestrel

**A native Windows workbench built with [Iced](https://github.com/iced-rs/iced) and WGPU.**  
*Embeds the [Herdr](https://github.com/RajmaPlAyZ/herdr) Runtime and launches an isolated agent session the moment a project opens.*

<p>
  <a href="https://kestrel-omega-lac.doccupine.app/">
    <img src="https://img.shields.io/badge/Documentation-Doccupine-0284C7?style=for-the-badge&logo=readthedocs&logoColor=white" alt="Read the Docs on Doccupine" />
  </a>
  <img src="https://img.shields.io/badge/Platform-Windows_x64-0F172A?style=for-the-badge&logo=windows&logoColor=38BDF8" alt="Windows x64" />
  <img src="https://img.shields.io/badge/Rust-1.96.1-0F172A?style=for-the-badge&logo=rust&logoColor=white" alt="Rust 1.96.1" />
  <img src="https://img.shields.io/badge/Renderer-WGPU-0F172A?style=for-the-badge&logo=webgpu&logoColor=38BDF8" alt="WGPU" />
</p>

<br />

<a href="https://youtu.be/EelVyxJhD38" title="Watch the Kestrel Walkthrough">
  <img src="https://img.youtube.com/vi/EelVyxJhD38/maxresdefault.jpg" alt="Kestrel Video Walkthrough" width="88%" />
</a>

<p><sub>▲ Click the preview above to watch the full Kestrel walkthrough on YouTube</sub></p>

</div>

---

## Core Capabilities

<table>
  <tr>
    <td width="50%" valign="top">
      <h3>🗂️ Workspace & File Explorer</h3>
      Open local folders, clone Git repositories, browse project history, clean up installers, expand directory trees, manage files/folders, and follow live agent edits in real time.
    </td>
    <td width="50%" valign="top">
      <h3>📝 Multi-Tab UTF-8 Editor</h3>
      Full syntax highlighting, fast find, undo/redo history, side-by-side disk comparison, and conflict-safe saving backed by exclusive Windows file locks.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h3>🖥️ Terminal & Split Panes</h3>
      Powered by the embedded <strong>Herdr Runtime</strong> by default over ConPTY, complete with shell tabs, flexible pane splits, direct agent tabs, and selection-to-terminal dispatch.
    </td>
    <td width="50%" valign="top">
      <h3>🤖 Agent Discovery & Launchers</h3>
      Automatic CLI discovery across <code>PATH</code>, <code>npm</code>, <code>WinGet</code>, and <code>Scoop</code>, one-click installation with user confirmation, and custom launcher profiles.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h3>🔍 Session Changes & Diffs</h3>
      Track every modification against an open-time snapshot with inline diffs and confirmed undo rollbacks.
    </td>
    <td width="50%" valign="top">
      <h3>🌿 Git & Gutter Debugging</h3>
      Live branch and working-tree status, plus gutter / <code>F9</code> line markers to paste code directly through a target line into the active terminal.
    </td>
  </tr>
</table>

> **Settings & Configuration:** Manage custom launcher overrides, OpenCode model profiles, and MCP server endpoints directly inside the workbench.

---

## Windows setup options

The EXE installer offers **Add Kestrel to PATH (current user)** and **Add Open with Kestrel to Explorer** as independent choices. Open a new terminal after setup and use `kestrel .` to open the current folder. You can also pass a quoted folder or file path. In Explorer, right-click a folder or its background and choose **Open with Kestrel**. On Windows 11 this can appear under **Show more options**.

The editor supports UTF-8 files up to 8 MiB subject to line-size limits. Larger text opens in a paged read-only viewer. Images such as PNG, JPEG, WebP, GIF, and SVG have inline previews. The GIF preview shows a still frame. Files without a matching viewer open in a paged hex view. SVG previews can switch to editable source.

## Building from Source

### Prerequisites
- **OS:** Windows x64
- **C++ Toolchain:** Visual Studio C++ Build Tools & Windows SDK
- **Rust:** `1.96.1` (pinned in `rust-toolchain.toml` — Rustup installs this automatically on first Cargo invocation)
- **Zig:** `0.16.0` (required for the vendored runtime; set `ZIG` or run the bundled setup script)

> **Build Integrity:** Every build compiles the vendored Herdr source from scratch using its lockfile, target, and matching profile. Missing prerequisites fail the build immediately—prebuilt binaries and `KESTREL_HERDR_EXE` cannot bypass compilation.

### Compile & Package

```powershell
# 1. Verify SHA-256 and extract Zig 0.16.0
. .\scripts\setup-zig.ps1

# 2. Build the release binary
cargo build --release --locked

# 3. Package the portable executable and offline installer
.\scripts\build-installer.ps1
```

Outputs—including the portable executable, offline per-user installer (with Start menu shortcut and Windows uninstall entry), and SHA-256 checksums—are written to `target/distribution`. *Git and individual agent CLIs are configured separately.*

---

## Verification & Testing

```powershell
. .\scripts\setup-zig.ps1
cargo install cargo-audit --version 0.22.2 --locked
.\scripts\check.ps1 -Release
```

The verification suite executes:
1. **Code Quality:** Formatting checks and strict Clippy lints.
2. **Unit & Safety Tests:** Vendored LRU panic-safety tests and isolated application test suites.
3. **Security Audits:** Dual dependency vulnerability audits via `cargo-audit`.
4. **Release & Smoke Checks:** Verifies Windows x64 architecture, static MSVC runtime linkage, binary parity with the embedded runtime, and runs a headless runtime smoke test in a temporary profile.

> Dependency maintenance notices and release acceptance tracking live in [`SECURITY-MAINTENANCE.md`](SECURITY-MAINTENANCE.md). Generated binaries require code signing and clean-machine packaging verification prior to public release.

---

## Architecture & Stack

<div align="center">

| Layer | Technology | License / Notes |
| :--- | :--- | :--- |
| **UI & Rendering** | **Iced 0.14** + **WGPU** | Hardware-accelerated native desktop UI |
| **Terminal Emulation** | **iced_term** *(vendored)* | Alacritty terminal engine over Windows ConPTY (`MIT`) |
| **Agent Multiplexer** | **Herdr** *(embedded)* | Source-compiled multiplexed agent Runtime |
| **UI & File Iconography** | **Material Icons** & **JetBrains UI SVGs** | Bundled icon font and file-type icons (`Apache 2.0`) |

</div>

---

## Data Safety & Security Model

- **Storage Location:** Runtime state and user settings reside under `%LOCALAPPDATA%\Kestrel\Native Preview`.
- **Conflict-Safe File Locking:** Saving and undoing existing text files acquires an exclusive Windows file handle while comparing and writing contents.
- **Automatic Recovery Store:** Previous file versions are preserved in `%LOCALAPPDATA%\Kestrel\Native Preview\recovery` with a JSON manifest mapping original paths (retaining up to 100 backups, replacing older snapshots per path).
- **Transport Encryption:** Remote model providers, MCP servers, and Git clones enforce encrypted transport; unencrypted HTTP is restricted strictly to loopback endpoints.
- **Execution Guardrails:** Running workspace ESLint prompts for explicit user confirmation before executing project-local code.

---

<div align="center">
  <br />
  <a href="https://kestrel-omega-lac.doccupine.app/">
    <img src="https://img.shields.io/badge/Explore_Full_Documentation_%E2%86%92-kestrel--omega--lac.doccupine.app-0284C7?style=for-the-badge" alt="Explore Full Documentation" />
  </a>
</div>
