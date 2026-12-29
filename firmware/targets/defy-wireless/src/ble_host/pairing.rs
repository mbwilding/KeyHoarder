mod keypad;
pub use keyboard_s140::pairing::*;
pub use keypad::{Cancel, Keypad};

#[cfg(test)]
pub(super) mod tests;
