# Kestrel 1.0.1 for Windows x64

Kestrel 1.0.1 introduces the wing logo and wordmark on Home. Windows now uses the new icon in the title bar, taskbar, installer, uninstaller and Explorer shortcuts. The executable and installer both report version 1.0.1.

## Install

Run `Kestrel_1.0.1_x64-setup.exe`. Setup works offline and installs for the current Windows user. Its optional components can be selected independently.

- **Add Kestrel to PATH (current user)** enables `kestrel .` from a newly opened terminal. Kestrel also accepts a quoted folder or file path.
- **Add Open with Kestrel to Explorer** adds the command to folder and folder-background context menus. In Windows 11, check **Show more options** if the entry is absent from the compact menu.

Use **Installed apps** in Windows Settings to uninstall. Setup removes the integrations it installed.

## Portable executable

Run `Kestrel_1.0.1_x64.exe` to launch directly. See `SHA256SUMS.txt` for file verification and `THIRD-PARTY-LICENSE.txt` for bundled notices.

## Build and verify

Use the Windows verification and packaging commands in [README.md](README.md). See [SECURITY-MAINTENANCE.md](SECURITY-MAINTENANCE.md) for signing and clean-machine acceptance.
