use crate::{RF, Result};

const DIRECTORY: usize = 0x27200 - RF;

struct Table {
    address: usize,
    mark: &'static str,
    functions: &'static [u32],
}

const TABLES: [Table; 4] = [
    Table {
        address: 0x2cbe0,
        mark: "RFHDEV_API",
        functions: &[0x27421],
    },
    Table {
        address: 0x2cab4,
        mark: "BUFFER_API",
        functions: &[
            0x274cd, 0x274d1, 0x2741d, 0x27419, 0x274d5, 0x274dd, 0x27d3b, 0x27ce7, 0x2753b,
        ],
    },
    Table {
        address: 0x2cb10,
        mark: "CRC32_API",
        functions: &[0x27ac5],
    },
    Table {
        address: 0x2cb8c,
        mark: "RFGW_API",
        functions: &[
            0x27e95, 0x27365, 0x27371, 0x273a1, 0x27da1, 0x27b85, 0x27df5, 0x27bd1, 0x28429,
            0x27451, 0x273e5, 0x27c2d, 0x27d45, 0x278d9, 0x2765d, 0x27909, 0x28379,
        ],
    },
];

pub(crate) fn verify(image: &[u8]) -> Result<()> {
    for (index, table) in TABLES.iter().enumerate() {
        let position = DIRECTORY + 4 * index;
        if image.get(position..position + 4) != Some(&(table.address as u32).to_le_bytes()) {
            return Err(format!("unexpected {} directory entry", table.mark).into());
        }
        let offset = table.address - RF;
        let mut mark = [0; 16];
        mark[..table.mark.len()].copy_from_slice(table.mark.as_bytes());
        if image.get(offset..offset + 16) != Some(&mark) {
            return Err(format!("invalid {} marker", table.mark).into());
        }
        for (slot, &expected) in table.functions.iter().enumerate() {
            let at = offset + 16 + slot * 4;
            if image.get(at..at + 4) != Some(&expected.to_le_bytes()) {
                return Err(format!("unexpected {} function slot {slot}", table.mark).into());
            }
        }
    }
    println!("Matched the four RF API tables and 28 declared Thumb entry points.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_every_declared_slot_and_rejects_truncation() {
        let mut bytes = vec![0xff; 0x5cd0];
        let mut checked = 0;
        for (index, table) in TABLES.iter().enumerate() {
            let at = DIRECTORY + index * 4;
            bytes[at..at + 4].copy_from_slice(&(table.address as u32).to_le_bytes());
            let at = table.address - RF;
            bytes[at..at + 16].fill(0);
            bytes[at..at + table.mark.len()].copy_from_slice(table.mark.as_bytes());
            for (i, entry) in table.functions.iter().enumerate() {
                assert_eq!(entry & 1, 1);
                assert!((RF + 0x210..0x2cab4).contains(&(*entry as usize - 1)));
                let slot = at + 16 + 4 * i;
                bytes[slot..slot + 4].copy_from_slice(&entry.to_le_bytes());
                checked += 1;
            }
        }
        assert_eq!(checked, 28);
        verify(&bytes).unwrap();
        for (index, table) in TABLES.iter().enumerate() {
            let at = table.address - RF;
            let end = at + 16 + table.functions.len() * 4;
            assert!(verify(&bytes[..end - 1]).is_err());
            for position in (at..end).chain([DIRECTORY + index * 4]) {
                bytes[position] ^= 1;
                assert!(verify(&bytes).is_err());
                bytes[position] ^= 1;
            }
        }
    }
}
