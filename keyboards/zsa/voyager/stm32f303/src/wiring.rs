//! How the Voyager's switches are wired, and where each sits in the logical matrix of
//! `keyboard.toml`. The left half is a matrix on the controller's own pins. The right half's
//! is behind an MCP23018, whose port A strobes seven lines and port B senses six.

/// Logical rows, as the manifest has them.
pub const ROWS: usize = 5;
pub const KEYS: usize = 52;
pub const ELECTRICAL_ROWS: usize = 12;
pub const ELECTRICAL_COLUMNS: usize = 7;
/// Electrical rows 0 to 5 are the left half's, 6 to 11 the right half's.
pub const HALF_ROWS: usize = ELECTRICAL_ROWS / 2;

/// The electrical row and column of each key, in the vendor's key order.
pub const ELECTRICAL: [(u8, u8); KEYS] = [
    (0, 1),
    (0, 2),
    (0, 3),
    (0, 4),
    (0, 5),
    (0, 6),
    (1, 1),
    (1, 2),
    (1, 3),
    (1, 4),
    (1, 5),
    (1, 6),
    (2, 1),
    (2, 2),
    (2, 3),
    (2, 4),
    (2, 5),
    (2, 6),
    (3, 1),
    (3, 2),
    (3, 3),
    (3, 4),
    (3, 5),
    (4, 4),
    (5, 0),
    (5, 1),
    (6, 0),
    (6, 1),
    (6, 2),
    (6, 3),
    (6, 4),
    (6, 5),
    (7, 0),
    (7, 1),
    (7, 2),
    (7, 3),
    (7, 4),
    (7, 5),
    (8, 0),
    (8, 1),
    (8, 2),
    (8, 3),
    (8, 4),
    (8, 5),
    (10, 2),
    (9, 1),
    (9, 2),
    (9, 3),
    (9, 4),
    (9, 5),
    (11, 5),
    (11, 6),
];

/// The logical row and column of a key in the vendor's key order: four rows of six per half,
/// then the thumb keys on the last row.
pub const fn logical(key: usize) -> (u8, u8) {
    let (half, key) = (key / 26, key % 26);
    let (row, column) = if key < 24 {
        (key / 6, key % 6)
    } else {
        (4, key - 20)
    };
    (row as u8, (column + half * 6 - half * (key / 24) * 4) as u8)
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
    use keyboards::ZSA_VOYAGER;

    #[test]
    fn every_key_maps_to_its_manifest_position() {
        assert_eq!(ZSA_VOYAGER.keys.len(), KEYS);
        assert_eq!(usize::from(ZSA_VOYAGER.rows), ROWS);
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
            let listed = ZSA_VOYAGER
                .keys
                .iter()
                .find(|k| (k.row, k.column) == (row, column))
                .unwrap_or_else(|| panic!("key {key} is not in the manifest"));
            assert_eq!(listed.led, Some(key as u16));
        }
        assert_eq!(rows(&electrical), seen);
        assert_eq!(seen.iter().map(|row| row.count_ones()).sum::<u32>(), 52);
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

    #[test]
    fn the_thumb_keys_sit_on_the_last_row() {
        assert_eq!(
            [logical(24), logical(25), logical(50), logical(51)],
            [(4, 4), (4, 5), (4, 6), (4, 7)]
        );
        assert_eq!([logical(0), logical(23)], [(0, 0), (3, 5)]);
        assert_eq!([logical(26), logical(49)], [(0, 6), (3, 11)]);
    }

    #[test]
    fn switches_without_a_key_are_dropped() {
        let mut electrical = [0x7f; ELECTRICAL_ROWS];
        assert!(!plausible(&electrical));
        assert_eq!(rows(&electrical), [0xfff, 0xfff, 0xfff, 0xfff, 0x0f0]);
        electrical[HALF_ROWS..].copy_from_slice(&POPULATED[HALF_ROWS..]);
        assert!(plausible(&electrical));
    }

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
}
