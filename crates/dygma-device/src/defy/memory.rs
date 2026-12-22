//! nRF52833 flash layout of the Defy Wireless Neuron with the historical N2 loader.

pub const FLASH_SIZE: u32 = 0x8_0000;
pub const PAGE: u32 = 0x1000;
pub const RF: u32 = 0x2_7000;
pub const APP: u32 = 0x2_e000;
pub const SETTINGS: u32 = 0x7_5000;
pub const SLOT_SIZE: u32 = 3 * PAGE;
pub const SETTINGS_START: u32 = SETTINGS - 2 * SLOT_SIZE;
pub const BONDS: core::ops::Range<u32> = SETTINGS_START - 3 * PAGE..SETTINGS_START;
pub const APP_LIMIT: u32 = BONDS.start - PAGE;
pub const LOADER: u32 = 0x7_7000;
pub const LOADER_END: u32 = 0x7_df54;
pub const MBR_PARAMETERS: u32 = 0x7_e000;
pub const REQUEST_PAGE: u32 = 0x7_f000;
pub const MBR_LOADER_WORD: u32 = 0xff8;
pub const MBR_PARAMETERS_WORD: u32 = 0xffc;
