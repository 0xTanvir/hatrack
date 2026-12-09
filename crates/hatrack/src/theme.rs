//! The app's colors. The design is dark only.

use gpui::{Rgba, rgb};

/// The window behind the main pane.
pub const WINDOW: u32 = 0x000D_0E10;
/// The title bar and the sidebar.
pub const CHROME: u32 = 0x0011_1316;
/// Lines between the big areas.
pub const DIVIDER: u32 = 0x001E_2125;
/// Borders of controls and of the doctor card.
pub const BORDER: u32 = 0x0025_282E;
/// Borders of cards and table rows.
pub const CARD_BORDER: u32 = 0x0022_252A;
pub const CARD: u32 = 0x0013_151A;
pub const PANEL: u32 = 0x0011_1317;
pub const BUTTON: u32 = 0x0016_181C;
pub const SELECTED: u32 = 0x001C_1F24;
pub const HOVER: u32 = 0x001A_1D22;
pub const GLYPH: u32 = 0x001F_2228;
pub const GLYPH_BORDER: u32 = 0x002A_2E35;

pub const TEXT: u32 = 0x00E7_E9EC;
pub const TEXT_SOFT: u32 = 0x00CD_D1D6;
pub const TEXT_CHIP: u32 = 0x00B4_B9C1;
pub const MUTED: u32 = 0x0090_96A0;
/// Text on top of a context's color.
pub const ON_COLOR: u32 = 0x000D_0E10;
/// The marker when no context is worn.
pub const IDLE: u32 = 0x003A_3E45;

pub const OK: u32 = 0x004C_C38A;
pub const WARNING: u32 = 0x00E8_B339;

/// Shorthand: every color above goes through this on its way into an element.
pub fn c(hex: u32) -> Rgba {
    rgb(hex)
}
