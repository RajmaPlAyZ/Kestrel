Kestrel Native Preview v1.0.0
=============================

Installation Instructions:
-------------------------
1. Copy Kestrel.exe to a permanent location (e.g., C:\Program Files\Kestrel\)
2. (Optional) Create a desktop shortcut to Kestrel.exe
3. (Optional) Add to PATH for command-line access

Requirements:
------------
- Windows 10/11 (64-bit)
- No additional runtime dependencies required

Features:
---------
- Embedded terminal emulator
- Integrated AI agents (Claude, Codex, OpenCode, Gemini, custom agents)
- herdr runtime for agent execution
- Debug mode with breakpoint support
- Send selection to any agent or terminal

Usage:
------
Simply double-click Kestrel.exe to launch the application.

GitHub: https://github.com/RajmaPlAyZ/Kestrel
License: MIT

Bug Fixes in v1.0.0:
-------------------
- Fixed runtime lock (os error 5) with content-stamped binaries
- Fixed debug button for custom agents with delayed paste injection
- Suppressed herdr startup message in embedded mode
- Improved send selection target priority
- Auto-download Zig toolchain on build

