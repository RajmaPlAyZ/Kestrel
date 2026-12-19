# Kestrel 1.0.2 for Windows x64

## Workspace chat

- Chat with ChatGPT or OpenRouter in the sidebar or full screen. Search, rename, pin and delete saved chats.
- Select a workspace and ask about your code. Kestrel prioritizes the active selection, files named in your prompt and common entry points.
- **Share code from workspace** defaults to on. Each message without manual attachments can send up to 32 KiB of source excerpts to the provider. Turn it off for private projects. Ignore rules and filename filters cannot detect every secret.
- Attach files manually to supply specific context. Chat is read-only.

## Install

Run `Kestrel_1.0.2_x64-setup.exe`. Setup works offline and installs for the current Windows user. Its optional components can be selected independently.

If Setup finds an existing Kestrel installation for your Windows account, it shows **Update** and replaces the application in its current folder. Close Kestrel before updating. Your settings, PATH choice and Explorer integration are preserved. This also applies when the installed version already says 1.0.2.

- **Add Kestrel to PATH (current user)** enables `kestrel .` from a newly opened terminal. Kestrel also accepts a quoted folder or file path.
- **Add Open with Kestrel to Explorer** adds the command to folder and folder-background context menus. In Windows 11, check **Show more options** if the entry is absent from the compact menu.

Use **Installed apps** in Windows Settings to uninstall. Setup removes the integrations it installed.

## Portable executable

Run `Kestrel_1.0.2_x64.exe` to launch directly. See `SHA256SUMS.txt` for file verification and `THIRD-PARTY-LICENSE.txt` for bundled notices.

## Build and verify

Use the Windows verification and packaging commands in [README.md](README.md). See [SECURITY-MAINTENANCE.md](SECURITY-MAINTENANCE.md) for signing and clean-machine acceptance.
