use crate::{MODEL, WIRING};

pub const KEYS: usize = MODEL.keys.len();
pub const ROWS: usize = MODEL.rows as usize;

pub const ELECTRICAL: [(u8, u8); KEYS] = {
    assert!(KEYS.is_multiple_of(2) && MODEL.columns.is_multiple_of(2));
    assert!(KEYS == MODEL.leds as usize);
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
}
