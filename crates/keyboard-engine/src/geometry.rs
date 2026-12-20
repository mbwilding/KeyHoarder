//! Matrix sizes of the keyboard this build is for. A row is a 16 bit map, so a board has at
//! most 16 columns, and the key tables hold ten layers of at most 80 positions.

pub const ROWS: usize = keyboards::BOARD.rows as usize;
pub const COLUMNS: usize = keyboards::BOARD.columns as usize;
pub const POSITIONS: usize = ROWS * COLUMNS;

const _: () = assert!(COLUMNS <= 16 && POSITIONS <= 80);
