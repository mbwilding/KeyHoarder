use crate::geometry::COLORS;

/// Two palette indices per byte, with the first LED in the low four bits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColorMap([u8; Self::BYTES]);

impl ColorMap {
    pub const BYTES: usize = COLORS / 2;

    pub const fn factory() -> Self {
        assert!(COLORS.is_multiple_of(2));
        let mut bytes = [0; Self::BYTES];
        let mut i = 0;
        while i < bytes.len() {
            let low = keyboards::BOARD.factory_color(2 * i);
            let high = keyboards::BOARD.factory_color(2 * i + 1);
            assert!(low < 16 && high < 16);
            bytes[i] = low | (high << 4);
            i += 1;
        }
        Self(bytes)
    }

    pub fn packed(&self) -> &[u8] {
        &self.0
    }

    pub fn load_packed(&mut self, bytes: &[u8]) {
        let n = bytes.len().min(self.0.len());
        self.0[..n].copy_from_slice(&bytes[..n]);
        self.0[n..].fill(0);
    }

    pub fn get(&self, index: usize) -> Option<u8> {
        let pair = self.0.get(index / 2)?;
        Some((pair >> (4 * (index % 2))) & 15)
    }

    pub fn unpack(&self) -> [u8; COLORS] {
        core::array::from_fn(|i| self.get(i).unwrap())
    }

    pub fn write(&mut self, offset: usize, values: &[u8]) -> Option<()> {
        if values.len() > COLORS.checked_sub(offset)? || values.iter().any(|&v| v >= 16) {
            return None;
        }
        for (i, &value) in (offset..).zip(values) {
            let pair = &mut self.0[i / 2];
            let shift = 4 * (i % 2);
            *pair = (*pair & !(15 << shift)) | (value << shift);
        }
        Some(())
    }
}

impl Default for ColorMap {
    fn default() -> Self {
        Self([0; Self::BYTES])
    }
}
