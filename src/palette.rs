//! Shared colors for the Kestrel workbench and embedded runtime.
pub(crate) const BACKGROUND: u32 = 0x00171f;
pub(crate) const SIDEBAR: u32 = 0x012a4a;
pub(crate) const PANEL: u32 = 0x003459;
pub(crate) const HOVER: u32 = 0x013a63;
pub(crate) const ACTIVE: u32 = 0x014f86;

pub(crate) const FIELD: u32 = 0x002135;
pub(crate) const DIVIDER: u32 = 0x204761;
pub(crate) const BORDER: u32 = 0x376685;
pub(crate) const SCROLL_THUMB: u32 = 0x4d7793;
pub(crate) const MUTED: u32 = 0x8eafc5;
pub(crate) const SECONDARY: u32 = 0xb1cadc;
pub(crate) const TEXT: u32 = 0xe1eff9;
pub(crate) const ACCENT: u32 = 0x89c9f5;

pub(crate) fn hex(rgb: u32) -> String {
    format!("#{rgb:06x}")
}
