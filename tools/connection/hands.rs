use super::{IO, connection::hands::Hands, fail, get, ignore, print, put, redirect};
use defy_protocol::{HAS_KEYS, Packet, Side};
const CONNECTIONS: usize = 0x20010270;
const HAND: [usize; 2] = [0x2000ff80, 0x200100f8];
const ROWS: usize = 0x168;
const DIRTY: usize = 0x170;
const DEVICES: [u8; 6] = [9, 1, 3, 10, 2, 4];

fn check(hands: &Hands, changed: [bool; 2]) {
    for (i, hand) in HAND.iter().copied().enumerate() {
        let side = if i == 0 { Side::Left } else { Side::Right };
        let preferred: extern "C" fn() -> u32 =
            unsafe { core::mem::transmute([0x44055usize, 0x44069][i]) };
        for slot in 0..3 {
            let actual = get(CONNECTIONS + i * 3 + slot);
            if actual != hands.connections[i][slot] {
                fail(b"connection slot\0")
            }
        }
        if hands.preferred(side).unwrap_or(0) as u32 != preferred() {
            fail(b"preferred device\0")
        }
        if hands.rows(side) != core::array::from_fn(|j| get(hand + ROWS + j))
            || get(hand + DIRTY) != u8::from(changed[i])
        {
            fail(b"hand matrix\0")
        }
        put(hand + DIRTY, 0);
    }
}

fn event(hands: &mut Hands, device: u8, command: u8, ble: bool) {
    let packet = Packet {
        device,
        command,
        more: false,
        payload: if command == HAS_KEYS {
            &[1, 2, 4, 8, 16]
        } else {
            &[]
        },
    };
    let slot = packet.to_spi_slot().unwrap();
    let at = match command {
        2 => 0x43a7d,
        3 => 0x439fd,
        _ => 0x435a5,
    };
    let callback: extern "C" fn(*const usize, *const u8) =
        unsafe { core::mem::transmute(at as usize) };
    let mut dirty = [false; 2];
    if command == HAS_KEYS {
        for hand in HAND {
            callback(&hand, slot.as_ptr());
        }
        if hands.keys(packet) == Ok(true) {
            dirty[usize::from(packet.key_state().unwrap().0 == Side::Right)] = true;
        }
    } else {
        callback(core::ptr::null(), slot.as_ptr());
        if command == 2 {
            hands.connected(device, ble);
        } else {
            dirty = hands.disconnected(device);
        }
    }
    check(hands, dirty);
}

pub fn exercise() {
    redirect(0x492a4, ignore as *const ());
    unsafe { core::arch::asm!("dsb", "isb") };
    let mut cases = 0;
    for ble in [false, true] {
        put(IO + 4, ble as u8);
        for mask in 0..64u8 {
            for device in 0..=255 {
                for i in 0..6 {
                    put(CONNECTIONS + i, 0);
                }
                for (i, hand) in HAND.into_iter().enumerate() {
                    put(hand, 1 - i as u8);
                    for j in 0..=8 {
                        put(hand + ROWS + j, 0);
                    }
                }
                let mut hands = Hands::default();
                for (i, id) in DEVICES.into_iter().enumerate() {
                    if mask & (1 << i) != 0 {
                        event(&mut hands, id, 2, ble);
                    }
                }
                event(&mut hands, device, 2, ble);
                event(&mut hands, device, HAS_KEYS, ble);
                event(&mut hands, device, HAS_KEYS, ble);
                event(&mut hands, 1, HAS_KEYS, ble);
                event(&mut hands, 2, HAS_KEYS, ble);
                event(&mut hands, device, 3, ble);
                event(&mut hands, device, 3, ble);
                cases += 1;
            }
        }
    }
    if cases != 32768 {
        fail(b"hand count\0")
    }
    print(b"hands passed 32768 connection, key and release sequences\n\0")
}
