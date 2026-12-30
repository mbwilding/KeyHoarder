//! Matrix and table sizes for the selected keyboard and the host catalogue.

pub const LIGHTING: bool = keyboards::BOARD.features.lighting;
pub const ANIMATIONS: bool = keyboards::BOARD.features.animations;
pub const ROWS: usize = keyboards::BOARD.rows as usize;
pub const COLUMNS: usize = keyboards::BOARD.columns as usize;
pub const POSITIONS: usize = ROWS * COLUMNS;

/// Layers the key and color tables hold.
pub const LAYERS: usize = 10;
pub const KEYS: usize = LAYERS * POSITIONS;
pub const COLORS: usize = Sizes::for_board(&keyboards::BOARD).colors;
pub const PALETTE_BYTES: usize = Sizes::for_board(&keyboards::BOARD).palette;

pub struct Sizes {
    pub keys: usize,
    pub colors: usize,
    pub palette: usize,
}

impl Sizes {
    pub const fn for_board(board: &keyboards::Keyboard) -> Self {
        let lighting = board.features.lighting;
        Self {
            keys: LAYERS * board.positions(),
            colors: if lighting {
                LAYERS * board.leds as usize
            } else {
                0
            },
            palette: if lighting { 64 } else { 0 },
        }
    }
}

/// Host tools edit every keyboard in the catalogue. Firmware includes only its own board.
pub const CAPACITY: Sizes = {
    let mut sizes = Sizes::for_board(&keyboards::BOARD);
    let mut i = 0;
    while i < keyboards::ALL.len() {
        let board = &keyboards::ALL[i];
        let next = Sizes::for_board(board);
        assert!(board.columns <= u16::BITS as u8 && board.rows <= 8);
        if next.keys > sizes.keys {
            sizes.keys = next.keys;
        }
        if next.colors > sizes.colors {
            sizes.colors = next.colors;
        }
        if next.palette > sizes.palette {
            sizes.palette = next.palette;
        }
        i += 1;
    }
    sizes
};
