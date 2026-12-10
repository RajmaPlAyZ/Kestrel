# Kestrel

Kestrel is a Windows workbench with a Monaco editor, PowerShell terminals, and agent launchers. It uses Tauri 2, Rust, React, and TypeScript.

## Build on Windows

1. Install Node.js, the Rust MSVC toolchain, and Visual Studio C++ Build Tools. Development also requires the WebView2 runtime.
2. Place a compatible Windows runtime executable at `../herdr/target/release/herdr.exe` relative to this checkout. Kestrel embeds it at compile time. The runtime must support `status server --json`, `api snapshot`, `tab create`, `tab focus`, `pane split`, and `agent start`. See [the upstream runtime](https://github.com/herdrdev/herdr).
3. From the Kestrel checkout, run:

   ```powershell
   npm.cmd ci
   npm.cmd run tauri build
   ```

The build produces `src-tauri/target/release/kestrel.exe` and a Windows installer under `src-tauri/target/release/bundle/nsis`. Use `npm.cmd run tauri dev` to run the app in development.

The agent providers use local CLI installations. Use **Agent settings → Launchers** to set an executable path or add a custom launcher. Use **OpenCode connections** to configure a model endpoint or MCP servers for new OpenCode tabs.

## Agent workbench

Use the **+** menu in Agents to launch a direct session or start a supported agent in the embedded Runtime. The Runtime uses Herdr's workspace, tab, pane, and agent lifecycle APIs. **Runtime sessions** lists its workspaces and tabs and lets you focus a running tab from the sidebar.

**Live changes** lists file writes in the open workspace. Monaco refreshes clean buffers as changes reach disk. **Follow** opens changed files while the editor is idle. If a file changes while you have unsaved edits, use **Compare** to review the two versions before reloading or merging.
