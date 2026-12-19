use super::{
    HOST, IO,
    connection::{Ble, Signals, connection_frames},
    fail, get, print, put, word,
};
use dygma_protocol::{MAX_RF_SIZE, Side, rf};
const SIDES: [usize; 2] = [0x20011ee0, 0x20014160];
const PIPES: [usize; 2] = [0x20036000, 0x20039000];

pub fn exercise() {
    let init: extern "C" fn(usize, u32) = unsafe { core::mem::transmute(0x4bf55usize) };
    let pipe_init: extern "C" fn(usize, u32) = unsafe { core::mem::transmute(0x4b625usize) };
    let callback: extern "C" fn(*const usize) = unsafe { core::mem::transmute(0x4bdf5usize) };
    for i in 0..2 {
        init(SIDES[i], i as u32 + 1);
        pipe_init(PIPES[i], i as u32 + 1);
        word(SIDES[i] + 0x24, PIPES[i] as u32);
        word(SIDES[i] + 0x58, (SIDES[i] + 0x2c) as u32);
    }
    let mut cases = 0;
    for bits in 0u32..256 {
        let bit = |n: u32| ((bits >> n) & 1) as u8;
        put(HOST, bit(0));
        put(IO + 4, bit(1));
        put(IO + 2, bit(2));
        put(IO + 3, bit(3));
        let signals = Signals {
            ble: if bit(1) != 0 {
                Ble::Initialised
            } else {
                Ble::Off
            },
            connectors: [bit(2) != 0, bit(3) != 0],
            ..Signals::default()
        };
        let status = signals.host_status(bit(0) != 0);
        for left in [0usize, 125, 126, 127] {
            for right in [0usize, 125, 126, 127] {
                let counts = [left, right];
                for i in 0..2 {
                    put(SIDES[i] + 0x5c, if bit(4 + i as u32) != 0 { 4 } else { 3 });
                    put(PIPES[i] + 1, bit(6 + i as u32));
                    put(PIPES[i] + 0x1102, 0);
                    put(PIPES[i] + 0x1104, counts[i] as u8);
                    put(PIPES[i] + 0x1106, counts[i] as u8);
                }
                callback(&0);
                for i in 0..2 {
                    let side = if i == 0 { Side::Left } else { Side::Right };
                    let mut count = counts[i];
                    if bit(4 + i as u32) != 0 && bit(6 + i as u32) != 0 {
                        for frame in connection_frames(&status) {
                            if count >= rf::QUEUE_CAPACITY {
                                break;
                            }
                            let expected =
                                rf::outgoing(side, frame).unwrap().to_spi_slot().unwrap();
                            let slot = PIPES[i] + 4 + count * MAX_RF_SIZE;
                            if expected
                                .iter()
                                .enumerate()
                                .any(|(j, b)| get(slot + j) != *b)
                            {
                                fail(b"broadcast bytes\0")
                            }
                            count += 1;
                        }
                    }
                    if get(PIPES[i] + 0x1106) as usize != count {
                        fail(b"broadcast count\0")
                    }
                }
                cases += 1;
            }
        }
    }
    if cases != 4096 {
        fail(b"broadcast cases\0")
    }
    print(b"broadcast passed 4096 configuration and status pairs\n\0")
}
