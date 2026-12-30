use keyboard_engine::{
    geometry::{CAPACITY, Sizes},
    lighting::ColorMap,
};

pub const fn table_sizes(board: &keyboards::Keyboard) -> [usize; 6] {
    let sizes = Sizes::for_board(board);
    [
        sizes.keys * 2,
        774 * 2,
        289 * 2,
        2048,
        sizes.palette,
        sizes.colors,
    ]
}

#[repr(C, align(4))]
pub(super) struct Tables {
    pub(super) macros: [u8; 2048],
    pub(super) colors: ColorMap,
    pub(super) palette: [u8; CAPACITY.palette],
    pub(super) multi_actions: [u16; 774],
    pub(super) mode: u8,
    pub(super) chords: [u16; 289],
}

impl Tables {
    pub(super) const fn new(board: &keyboards::Keyboard) -> Self {
        let mut chords = [0; 289];
        let mut i = 1;
        while i < chords.len() {
            chords[i] = keyboard_engine::chords::EMPTY_ROW[(i - 1) % 9];
            i += 1;
        }
        Self {
            mode: 0,
            chords,
            multi_actions: board.factory_multi_actions(),
            macros: board.factory_macros(),
            palette: keyboard_engine::layout::palette_for(board),
            colors: ColorMap::for_board(board),
        }
    }
}
