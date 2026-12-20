<div align="center">
  <img src="assets/kestrel-brand.png" alt="Kestrel" width="320" />

# Kestrel

**A native Windows workbench built with [Iced](https://github.com/iced-rs/iced) and WGPU.**  
*Embeds the [Herdr](https://github.com/herdrdev/herdr) Runtime and launches an isolated agent session the moment a project opens.*

<p>
  <a href="https://kestrel-omega-lac.doccupine.app/">
    <img src="https://img.shields.io/badge/Documentation-Doccupine-0284C7?style=for-the-badge&logo=readthedocs&logoColor=white" alt="Read the Docs on Doccupine" />
  </a>
  <img src="https://img.shields.io/badge/Platform-Windows_x64-0F172A?style=for-the-badge&logo=windows&logoColor=38BDF8" alt="Windows x64" />
  <img src="https://img.shields.io/badge/Rust-1.96.1-0F172A?style=for-the-badge&logo=rust&logoColor=white" alt="Rust 1.96.1" />
  <img src="https://img.shields.io/badge/Renderer-WGPU-0F172A?style=for-the-badge&logo=webgpu&logoColor=38BDF8" alt="WGPU" />
</p>

[Download for Windows x64](https://github.com/RajmaPlAyZ/Kestrel/releases/latest) · [Release notes](RELEASE.md)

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

## Agent team

Open a project and select **Chat → Team**. Kestrel scans installed agents at startup and every 30 seconds. Refresh to rescan immediately. Hover over a team member to see its resolved executable. The scanner reads PATH, Windows installation metadata, launcher settings and common installation directories without starting the agents. Detection does not establish sign-in.

1. Choose a lead and select **Run lead**. Work only in projects you trust. The CLI may load project configuration, edit files and share data with its provider. Start with a clean working tree.
2. Inspect the tagged report. Select reviewers and choose **Share report for review**. Reviewers receive the task and lead report and share the working directory. Review-only is a prompt instruction, not enforced isolation.
3. Check the reports before selecting **Send reviews to lead**. Successful reviews and the task go to a fresh lead session. Inspect Changes before committing.

Native Antigravity and OpenCode use ACP. Kiro CLI requires ACP with explicit untrusted workspace support. Codex uses its app server and requires an authenticated, idle thread. These sessions use dedicated protocol pipes outside the terminal. Team never answers permission requests. Unknown startup states, authentication requests and incompatible versions stop automatic dispatch. An interrupted turn may already have changed files. Check before retrying.

Claude and script wrappers use manual handoff. Select **Open in Runtime**, handle any dialogs yourself, and use **Copy task** to paste the prepared text into the correct Herdr tab once its composer is ready. Submit it yourself. Use **Collect report** when done. Team never pastes or presses Enter in an agent. Other discovered CLIs appear as terminal-only.

Use **Agents** and **Latest** to jump between the roster and the newest report. The main controls stay visible as you scroll. If the lead fails, check Changes first. **Edit task or change lead** restores your draft and waits for you to choose **Run lead**. If every review fails, select another reviewer and share the existing lead report again. For a provider usage limit, switch agents or wait for the provider to restore capacity.

Only complete tagged reports enter the shared bus. Reports stay in memory until you clear the task, change projects or exit. **Stop tracking** ignores late results. Check Runtime for work still running in manual tabs.

## ChatGPT and OpenRouter

Open **Chat** in the activity rail. With a project open it replaces Explorer. Without a project it occupies the whole workspace.

Choose **Continue with ChatGPT** and approve Kestrel in the system browser. This uses [OpenAI’s open-source OAuth flow](https://developers.openai.com/siwc/token-sharing-open-source/sign-in) and requires an eligible plan and inference permission. No CLI or API key is needed. Windows DPAPI protects the saved registration and rotating credentials in `%LOCALAPPDATA%\Kestrel\ChatGPT`. Sign out to revoke and remove the session. The registration remains available for later sign-in.

- Pick a model available to your account. Enter sends, Shift+Enter adds a line. Stop cancels streaming. Copy copies the Markdown source.
- **File** selects multiple files, up to 20 MiB total per message. **Editor** attaches selected text or the active text buffer, including unsaved edits. Review names and remove sensitive files before sending. Model and service limits apply to file types and context size.
- Choose **OpenRouter** and **Continue with OpenRouter** to authorize Kestrel through [OAuth with PKCE](https://openrouter.ai/docs/guides/overview/auth/oauth). Windows DPAPI protects the key. Paid models use your OpenRouter balance. Signing out removes the local key. You can revoke it in [OpenRouter settings](https://openrouter.ai/settings/keys).
- **New** starts a fresh chat in the selected workspace. Open **History** in the sidebar or **Recent chats** in full screen to resume. Use the expand icon to switch layouts.
- Search chats by title or message. Open the three-dot menu beside a chat to rename, pin, unpin or delete it. Confirming deletion removes the local conversation. Quick actions prepare editable prompts. Attach the relevant files before sending.
- Kestrel encrypts prompts, replies, workspace paths and attachment names locally per ChatGPT registration or OpenRouter key. A new OpenRouter key starts separate history. Drafts and attachment bytes stay in memory. Reattach files after reopening a saved conversation. Follow-ups send conversation context and in-memory attachments to the provider.
- **Share code from workspace** is on by default when a workspace is selected. Sending a prompt without manual attachments shares up to eight source excerpts (8 KiB each, 32 KiB total) with your selected provider. Kestrel prioritizes the active selection or editor buffer, filenames mentioned in your prompt and common entry points. It scans a limited set of files, skips hidden and ignored paths and filters common secret filenames. These filters cannot catch every secret. Turn sharing off before sending sensitive code.
- The switch applies to fresh excerpts. Earlier messages and manual attachments still travel with follow-up prompts. Automatic excerpts are not stored in local chat history. Attach files manually to control exactly which new files you send. **Attach list** shares relative filenames only.
- Chat cannot access existing ChatGPT web conversations, execute commands or edit your files. Terminal agents remain available separately.

## Windows setup options

The EXE installer offers **Add Kestrel to PATH (current user)** and **Add Open with Kestrel to Explorer** as independent choices. Open a new terminal after setup and use `kestrel .` to open the current folder. You can also pass a quoted folder or file path. In Explorer, right-click a folder or its background and choose **Open with Kestrel**. On Windows 11 this can appear under **Show more options**.

The editor supports UTF-8 files up to 8 MiB, subject to line-size limits. Larger text opens in a paged read-only viewer. Images such as PNG, JPEG, WebP, GIF and SVG have inline previews. GIF previews show a still frame. Use **Image** and **Source** in the SVG toolbar to switch views. The image preview includes unsaved editor changes, which stay in the same tab. If SVG markup is invalid, you can inspect and fix it in Source. Other readable files open in a paged viewer with **View text** and **View hex** controls.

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
| **Agent Multiplexer** | **Herdr** *(embedded)* | [Apache-2.0](herdr/LICENSE), modified for Kestrel |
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

## Ownership and licensing

[Aryan Kaul (@RajmaPlAyZ)](https://github.com/RajmaPlAyZ) is the sole owner of the official Kestrel project and repository. Contributors receive credit for their work and retain their applicable copyrights. See [contribution terms](CONTRIBUTING.md).

Kestrel’s original code and documentation use the [MIT License](LICENSE). Kestrel builds and embeds a modified version of [Herdr](https://github.com/herdrdev/herdr) under [Apache 2.0](herdr/LICENSE). The [project notice](NOTICE) describes the modifications and third-party attribution.
