//! Process helpers the workbench shares with the agent layer.

use std::path::PathBuf;

/// CREATE_NO_WINDOW: keep helper processes from flashing a console window.
pub(crate) const NO_WINDOW: u32 = 0x08000000;

pub(crate) fn shell() -> PathBuf {
    // Prefer a PowerShell 7 executable on PATH, then use Windows PowerShell.
    if let Some(path) = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .filter(|path| path.is_absolute())
        .map(|dir| dir.join("pwsh.exe"))
        .find(|path| path.is_file())
    {
        return path;
    }
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()))
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
}
