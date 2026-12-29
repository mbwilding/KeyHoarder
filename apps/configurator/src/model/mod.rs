//! Settings as the firmware stores them, decoded for the editors. No device access here.

pub(crate) mod artwork;
pub mod chords;
pub mod keycode;
pub mod macros;
pub mod multi_actions;
pub mod settings;
pub mod text;

/// Little endian words, as the word tables store them.
pub fn words(bytes: &[u8]) -> Vec<u16> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|w| u16::from_le_bytes(*w))
        .collect()
}
