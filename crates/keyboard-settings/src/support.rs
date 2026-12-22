use keyboards::Keyboard;

pub struct Support {
    pub caps_word: bool,
    pub chords: bool,
    pub multi: bool,
    pub mouse: bool,
    pub lighting: bool,
    pub animations: bool,
    pub underglow: bool,
    pub wireless_lighting: bool,
    pub wireless_underglow: bool,
    pub battery: bool,
    pub wireless: bool,
}

impl Support {
    pub const fn for_board(board: &Keyboard) -> Self {
        let f = board.features;
        let underglow = f.lighting && !board.strips.is_empty();
        Self {
            caps_word: f.caps_word,
            chords: f.chords,
            multi: f.multi,
            mouse: f.mouse,
            lighting: f.lighting,
            animations: f.lighting && f.animations,
            underglow,
            wireless_lighting: f.lighting && f.wireless,
            wireless_underglow: underglow && f.wireless,
            battery: f.battery,
            wireless: f.wireless,
        }
    }
}
