# Kestrel 1.0.1 for Windows x64

Kestrel 1.0.1 adds Image and Source controls for SVGs. The image preview includes unsaved edits. Files without an image preview or editable text view can be inspected with paged text and hex views. Setup includes refreshed Kestrel artwork.

In the file explorer, right-click a file or folder to rename it, choose a destination folder, copy its path, or reveal it in Windows File Explorer. Drop an entry on the center of a folder to move it inside. Drop at a line between rows to move it into the indicated parent folder, or onto the project header to move it to the root. The tree sorts entries by name after the move. Select an entry, keep the pointer over the file explorer, and press **Shift+Delete** to confirm permanent deletion. Open editor tabs follow moved files and keep unsaved edits. Moves refuse to overwrite existing files.

The Explorer filename field now uses the same typography as the file tree and keeps the confirm and cancel buttons aligned in narrow sidebars. Cancel closes the filename field.

## Install

Run `Kestrel_1.0.1_x64-setup.exe`. Setup works offline and installs for the current Windows user. Its optional components can be selected independently.

If Setup finds an existing Kestrel installation for your Windows account, it shows **Update** and replaces the application in its current folder. Close Kestrel before updating. Your settings, PATH choice and Explorer integration are preserved. This also applies when the installed version already says 1.0.1.

- **Add Kestrel to PATH (current user)** enables `kestrel .` from a newly opened terminal. Kestrel also accepts a quoted folder or file path.
- **Add Open with Kestrel to Explorer** adds the command to folder and folder-background context menus. In Windows 11, check **Show more options** if the entry is absent from the compact menu.

Use **Installed apps** in Windows Settings to uninstall. Setup removes the integrations it installed.

## Portable executable

Run `Kestrel_1.0.1_x64.exe` to launch directly. See `SHA256SUMS.txt` for file verification and `THIRD-PARTY-LICENSE.txt` for bundled notices.

## Build and verify

Use the Windows verification and packaging commands in [README.md](README.md). See [SECURITY-MAINTENANCE.md](SECURITY-MAINTENANCE.md) for signing and clean-machine acceptance.
