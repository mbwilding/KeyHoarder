//! Matrix sizes of the keyboard this build is for. A row is a 16 bit map, so a board has at
//! most 16 columns, and the key tables hold ten layers of at most 80 positions.

pub const LIGHTING: bool = keyboards::BOARD.features.lighting;
pub const ANIMATIONS: bool = keyboards::BOARD.features.animations;
pub const ROWS: usize = keyboards::BOARD.rows as usize;
pub const COLUMNS: usize = keyboards::BOARD.columns as usize;
pub const POSITIONS: usize = ROWS * COLUMNS;

const _: () = assert!(COLUMNS <= 16 && POSITIONS <= 80);

/// Layers the key and color tables hold.
pub const LAYERS: usize = 10;
/// Words in the key table.
pub const KEYS: usize = LAYERS * POSITIONS;
/// Bytes in the color table: a palette entry per LED and layer.
pub const COLORS: usize = if LIGHTING {
    LAYERS * keyboards::BOARD.leds as usize
} else {
    0
};
pub const PALETTE_BYTES: usize = if LIGHTING { 64 } else { 0 };
