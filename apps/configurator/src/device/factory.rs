use keyboard_settings::{LAYER_NAME_BYTES, LAYER_NAMES_COUNT, Model};

const _: () = {
    let mut i = 0;
    while i < keyboards::ALL.len() {
        let board = &keyboards::ALL[i];
        assert!(board.layers.len() <= LAYER_NAMES_COUNT);
        assert!(board.palette.len() <= 16);
        assert!(board.positions() <= keyboards::BOARD.positions());
        assert!(!board.features.lighting || board.leds <= keyboards::BOARD.leds);
        let mut layer = 0;
        while layer < board.layers.len() {
            let name = board.layers[layer].name;
            assert!(name.len() <= LAYER_NAME_BYTES);
            let mut n = 0;
            while n < name.len() {
                assert!(name.as_bytes()[n] != 0);
                n += 1;
            }
            layer += 1;
        }
        i += 1;
    }
};

/// Table sizes in bytes as firmware built for this board has them.
pub fn tables(board: &keyboards::Keyboard) -> [usize; 6] {
    [
        LAYER_NAMES_COUNT * board.positions() * 2,
        774 * 2,
        289 * 2,
        2048,
        if board.features.lighting { 64 } else { 0 },
        if board.features.lighting {
            LAYER_NAMES_COUNT * usize::from(board.leds)
        } else {
            0
        },
    ]
}

pub fn model(board: &keyboards::Keyboard) -> Model {
    let mut model = Model::default();
    model
        .set_multi_actions(0, &board.factory_multi_actions())
        .unwrap();
    model.set_macros(0, &board.factory_macros()).unwrap();
    for layer in 0..LAYER_NAMES_COUNT {
        let name = board.layers.get(layer).map_or("", |l| l.name);
        model.set_layer_name(layer, name).unwrap();
    }
    let keys: Vec<_> = (0..LAYER_NAMES_COUNT * board.positions())
        .map(|i| board.factory_code(i))
        .collect();
    model.set_keys(0, &keys).unwrap();
    while model.remap_step() {}
    if board.features.lighting {
        let mut palette = [0; 64];
        let entries = board.palette.as_flattened();
        palette[..entries.len()].copy_from_slice(entries);
        model.set_palette(0, &palette).unwrap();
        let colors: Vec<_> = (0..LAYER_NAMES_COUNT * usize::from(board.leds))
            .map(|i| board.factory_color(i))
            .collect();
        model.set_colors(0, &colors).unwrap();
    }
    model
}
