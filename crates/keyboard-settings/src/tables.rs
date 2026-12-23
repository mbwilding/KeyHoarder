use keyboard_engine::lighting::ColorMap;

#[repr(C, align(4))]
pub(super) struct Tables {
    pub(super) macros: [u8; 2048],
    pub(super) colors: ColorMap,
    pub(super) palette: [u8; keyboard_engine::geometry::PALETTE_BYTES],
    pub(super) multi_actions: [u16; 774],
    pub(super) mode: u8,
    pub(super) chords: [u16; 289],
}

impl Tables {
    pub(super) const fn new() -> Self {
        let mut chords = [0; 289];
        let mut i = 1;
        while i < chords.len() {
            chords[i] = keyboard_engine::chords::EMPTY_ROW[(i - 1) % 9];
            i += 1;
        }
        Self {
            mode: 0,
            chords,
            multi_actions: keyboards::BOARD.factory_multi_actions(),
            macros: keyboards::BOARD.factory_macros(),
            palette: keyboard_engine::layout::default_palette(),
            colors: ColorMap::factory(),
        }
    }
}
