use crate::geometry::{CAPACITY, Sizes};

/// Two palette indices per byte, with the first LED in the low four bits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColorMap {
    bytes: [u8; Self::BYTES],
    #[cfg(not(target_os = "none"))]
    len: usize,
}

impl ColorMap {
    pub const BYTES: usize = CAPACITY.colors / 2;

    pub const fn factory() -> Self {
        Self::for_board(&keyboards::BOARD)
    }

    pub const fn for_board(board: &keyboards::Keyboard) -> Self {
        let count = Sizes::for_board(board).colors;
        assert!(count.is_multiple_of(2));
        let mut bytes = [0; Self::BYTES];
        let mut i = 0;
        while i < count / 2 {
            let low = board.factory_color(2 * i);
            let high = board.factory_color(2 * i + 1);
            assert!(low < 16 && high < 16);
            bytes[i] = low | (high << 4);
            i += 1;
        }
        Self {
            bytes,
            #[cfg(not(target_os = "none"))]
            len: count / 2,
        }
    }

    pub fn packed(&self) -> &[u8] {
        #[cfg(not(target_os = "none"))]
        return &self.bytes[..self.len];
        #[cfg(target_os = "none")]
        &self.bytes
    }

    pub fn load_packed(&mut self, bytes: &[u8]) {
        let n = bytes.len().min(self.packed().len());
        self.bytes[..n].copy_from_slice(&bytes[..n]);
        self.bytes[n..].fill(0);
    }

    pub fn get(&self, index: usize) -> Option<u8> {
        let pair = self.packed().get(index / 2)?;
        Some((pair >> (4 * (index % 2))) & 15)
    }

    pub fn unpack(&self) -> impl Iterator<Item = u8> + '_ {
        self.packed()
            .iter()
            .flat_map(|&pair| [pair & 15, pair >> 4])
    }

    pub fn write(&mut self, offset: usize, values: &[u8]) -> Option<()> {
        if values.len() > (self.packed().len() * 2).checked_sub(offset)?
            || values.iter().any(|&v| v >= 16)
        {
            return None;
        }
        for (i, &value) in (offset..).zip(values) {
            let pair = &mut self.bytes[i / 2];
            let shift = 4 * (i % 2);
            *pair = (*pair & !(15 << shift)) | (value << shift);
        }
        Some(())
    }
}

impl Default for ColorMap {
    fn default() -> Self {
        Self {
            bytes: [0; Self::BYTES],
            #[cfg(not(target_os = "none"))]
            len: crate::geometry::COLORS / 2,
        }
    }
}
