# Kestrel 1.0.0 for Windows x64

Kestrel includes the native editor, Git and workspace changes views, and an embedded Herdr runtime. This release adds the animated Home screen, refined explorer and editor layouts, and broader file previews.

## Install

Run `Kestrel_1.0.0_x64-setup.exe`. Setup works offline and installs for the current Windows user. Its optional components can be selected independently.

- **Add Kestrel to PATH (current user)** enables `kestrel .` from a newly opened terminal. Kestrel also accepts a quoted folder or file path.
- **Add Open with Kestrel to Explorer** adds the command to folder and folder-background context menus. In Windows 11, check **Show more options** if the entry is absent from the compact menu.

Use **Installed apps** in Windows Settings to uninstall. Setup removes the integrations it installed.

## Portable executable

Run `Kestrel_1.0.0_x64.exe` to launch directly. See `SHA256SUMS.txt` for file verification and `THIRD-PARTY-LICENSE.txt` for bundled notices.

## Build and verify

Use the Windows verification and packaging commands in [README.md](README.md). See [SECURITY-MAINTENANCE.md](SECURITY-MAINTENANCE.md) for signing and clean-machine acceptance.
