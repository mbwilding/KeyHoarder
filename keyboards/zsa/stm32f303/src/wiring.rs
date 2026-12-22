#[cfg(moonlander)]
pub use keyboards::{ZSA_MOONLANDER as MODEL, ZSA_MOONLANDER_WIRING as WIRING};
#[cfg(not(moonlander))]
pub use keyboards::{ZSA_VOYAGER as MODEL, ZSA_VOYAGER_WIRING as WIRING};

pub const KEYS: usize = MODEL.keys.len();
pub const ROWS: usize = MODEL.rows as usize;

pub const ELECTRICAL: [(u8, u8); KEYS] = {
    let mut switches = [(0, 0); KEYS];
    let mut used = [0u8; ELECTRICAL_ROWS];
    let mut i = 0;
    while i < KEYS {
        let [mut row, mut col] = WIRING[i].0;
        assert!((row as usize) < HALF_ROWS && (col as usize) < ELECTRICAL_COLUMNS);
        let right = logical(i).1 >= MODEL.columns / 2;
        assert!(right == (i >= KEYS / 2));
        if right {
            row += HALF_ROWS as u8;
            col = ELECTRICAL_COLUMNS as u8 - 1 - col;
        }
        assert!(used[row as usize] & (1 << col) == 0);
        used[row as usize] |= 1 << col;
        switches[i] = (row, col);
        i += 1;
    }
    switches
};

pub const ELECTRICAL_ROWS: usize = 12;
pub const ELECTRICAL_COLUMNS: usize = 7;
/// Electrical rows 0 to 5 are the left half's, 6 to 11 the right half's.
pub const HALF_ROWS: usize = ELECTRICAL_ROWS / 2;

pub const LEDS: keyboard_engine::lighting::KeyLeds<KEYS> =
    keyboard_engine::lighting::KeyLeds::new(&MODEL, 20);

pub const fn logical(key: usize) -> (u8, u8) {
    LEDS.position(key)
}

/// Columns that have a switch on each electrical row.
pub const POPULATED: [u8; ELECTRICAL_ROWS] = {
    let mut rows = [0; ELECTRICAL_ROWS];
    let mut key = 0;
    while key < KEYS {
        let (row, column) = ELECTRICAL[key];
        rows[row as usize] |= 1 << column;
        key += 1;
    }
    rows
};

/// The logical matrix for an electrical one. Bits with no switch are dropped.
pub fn rows(electrical: &[u8; ELECTRICAL_ROWS]) -> [u16; ROWS] {
    let mut rows = [0; ROWS];
    for (key, &(row, column)) in ELECTRICAL.iter().enumerate() {
        if electrical[row as usize] & 1 << column != 0 {
            let (row, column) = logical(key);
            rows[row as usize] |= 1 << column;
        }
    }
    rows
}

/// Folds one reading of the expander's port B into the electrical matrix. A sense line reads
/// low through a closed switch on the strobed line.
pub fn sense(strobe: usize, port_b: u8, electrical: &mut [u8; ELECTRICAL_ROWS]) {
    for line in 0..HALF_ROWS {
        if port_b & 1 << line == 0 {
            electrical[ELECTRICAL_ROWS - 1 - line] |= 1 << (ELECTRICAL_COLUMNS - 1 - strobe);
        }
    }
}

/// Whether the right half shows only switches that exist. Anything else means the expander
/// lost its configuration.
pub fn plausible(electrical: &[u8; ELECTRICAL_ROWS]) -> bool {
    (HALF_ROWS..ELECTRICAL_ROWS).all(|row| electrical[row] & !POPULATED[row] == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_maps_to_its_manifest_position() {
        assert_eq!(MODEL.keys.len(), KEYS);
        assert_eq!(usize::from(MODEL.rows), ROWS);
        let mut electrical = [0u8; ELECTRICAL_ROWS];
        let mut seen = [0u16; ROWS];
        for (key, &(row, column)) in ELECTRICAL.iter().enumerate() {
            assert!(usize::from(row) < ELECTRICAL_ROWS && usize::from(column) < ELECTRICAL_COLUMNS);
            assert_eq!(electrical[usize::from(row)] & 1 << column, 0, "key {key}");
            electrical[usize::from(row)] |= 1 << column;
            assert_eq!(usize::from(row) < HALF_ROWS, key < KEYS / 2, "key {key}");

            let (row, column) = logical(key);
            assert_eq!(seen[usize::from(row)] & 1 << column, 0, "key {key}");
            seen[usize::from(row)] |= 1 << column;
            let listed = MODEL
                .keys
                .iter()
                .find(|k| (k.row, k.column) == (row, column))
                .unwrap_or_else(|| panic!("key {key} is not in the manifest"));
            assert_eq!(listed.led, Some(key as u16));
        }
        assert_eq!(rows(&electrical), seen);
        assert_eq!(
            seen.iter().map(|row| row.count_ones()).sum::<u32>(),
            KEYS as u32
        );
        assert_eq!(electrical, POPULATED);
    }

    #[test]
    fn one_switch_sets_one_logical_position() {
        for (key, &(row, column)) in ELECTRICAL.iter().enumerate() {
            let mut electrical = [0u8; ELECTRICAL_ROWS];
            electrical[usize::from(row)] = 1 << column;
            let (row, column) = logical(key);
            let mut expected = [0u16; ROWS];
            expected[usize::from(row)] = 1 << column;
            assert_eq!(rows(&electrical), expected, "key {key}");
        }
    }

    #[cfg(not(moonlander))]
    #[test]
    fn the_thumb_keys_sit_on_the_last_row() {
        assert_eq!(
            [logical(24), logical(25), logical(50), logical(51)],
            [(4, 4), (4, 5), (4, 6), (4, 7)]
        );
        assert_eq!([logical(0), logical(23)], [(0, 0), (3, 5)]);
        assert_eq!([logical(26), logical(49)], [(0, 6), (3, 11)]);
    }

    #[cfg(not(moonlander))]
    #[test]
    fn switches_without_a_key_are_dropped() {
        let mut electrical = [0x7f; ELECTRICAL_ROWS];
        assert!(!plausible(&electrical));
        assert_eq!(rows(&electrical), [0xfff, 0xfff, 0xfff, 0xfff, 0x0f0]);
        electrical[HALF_ROWS..].copy_from_slice(&POPULATED[HALF_ROWS..]);
        assert!(plausible(&electrical));
    }

    #[cfg(not(moonlander))]
    #[test]
    fn the_expander_lines_run_against_the_matrix() {
        assert_eq!(POPULATED[HALF_ROWS..], [0x3f, 0x3f, 0x3f, 0x3e, 0x04, 0x60]);
        let mut electrical = [0u8; ELECTRICAL_ROWS];
        sense(0, 0b1111_1110, &mut electrical);
        assert_eq!(electrical[11], 1 << 6);
        sense(6, 0b1101_1111, &mut electrical);
        assert_eq!(electrical[6], 1);
        sense(4, 0xff, &mut electrical);
        assert_eq!(
            electrical.iter().map(|row| row.count_ones()).sum::<u32>(),
            2
        );
    }
    #[cfg(moonlander)]
    #[test]
    fn rockets_thumbs_and_flash_reach_their_oryx_positions() {
        let mut input = [0; 12];
        input[5] = 0xf;
        for strobe in 0..4 {
            sense(strobe, 0xfe, &mut input);
        }
        sense(0, 0xdf, &mut input);
        assert_eq!(rows(&input), [0x8000, 0, 0, 0x0240, 0x07e0]);
        assert_eq!(rows(&POPULATED), [0xfe7f, 0xfe7f, 0xfe7f, 0xfe7f, 0xffff]);
    }

    #[cfg(moonlander)]
    #[test]
    fn paired_keys_use_the_same_channels_on_opposite_drivers() {
        for key in MODEL.keys {
            let mirror = MODEL
                .keys
                .iter()
                .find(|k| k.row == key.row && k.column == MODEL.columns - 1 - key.column)
                .unwrap();
            assert_eq!(
                crate::lighting::channels(key.led.unwrap() as usize),
                crate::lighting::channels(mirror.led.unwrap() as usize)
            );
        }
    }
}
