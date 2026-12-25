use crate::wired::{BATTERY_LEVEL, BATTERY_STATUS};
use core::cell::RefCell;
use critical_section::Mutex;
use dygma_device::diagnostic_wire::{BATTERY_MAGIC, BATTERY_SAMPLES};
use dygma_protocol::{Packet, Side};

type Samples = [[u8; 12]; BATTERY_SAMPLES];
static LAST: Mutex<RefCell<Samples>> = Mutex::new(RefCell::new([[0; 12]; BATTERY_SAMPLES]));

pub fn record(side: Side, radio: bool, now_ms: u32, packet: Packet<'_>) {
    let (status, data) = match (packet.command, packet.payload) {
        (BATTERY_LEVEL, [v]) => (false, [1, *v, 0, 0]),
        (BATTERY_LEVEL, [v, lo, hi]) => (false, [3, *v, *lo, *hi]),
        (BATTERY_STATUS, [v]) => (true, [1, *v, 0, 0]),
        _ => return,
    };
    let index = usize::from(side == Side::Right) * 4 + usize::from(radio) * 2 + usize::from(status);
    critical_section::with(|cs| {
        let sample = &mut LAST.borrow_ref_mut(cs)[index];
        let count = u32::from_le_bytes(sample.first_chunk().copied().unwrap());
        sample[..4].copy_from_slice(&count.wrapping_add(1).to_le_bytes());
        sample[4..8].copy_from_slice(&now_ms.to_le_bytes());
        sample[8..].copy_from_slice(&data);
    });
}

pub fn append(out: &mut [u8], len: usize) -> usize {
    let (tag, values) = out[len..].split_at_mut(4);
    tag.copy_from_slice(&BATTERY_MAGIC);
    critical_section::with(|cs| {
        let samples = LAST.borrow_ref(cs);
        let bytes = samples.as_flattened();
        values[..bytes.len()].copy_from_slice(bytes);
        len + 4 + bytes.len()
    })
}
