//! Flash timing shared by the Neuron and the wired scanner replay.

pub const SERVICE_MS: u32 = 1;
pub const WRITE_WORDS: usize = 16;

pub const fn page_erase<const PEERS: bool>() -> (u8, u32) {
    let slice_ms = if PEERS { 10 } else { 1 };
    (slice_ms, 100 / slice_ms as u32)
}
