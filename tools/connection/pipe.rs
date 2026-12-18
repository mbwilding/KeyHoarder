use super::{IO, fail, get, print, put, radio::TABLE, word};
use defy_protocol::{
    MAX_PAYLOAD, MAX_RF_SIZE, Packet,
    rf::{self, QUEUE_CAPACITY, Receive},
};

const PIPE: usize = 0x20036000;
const RX: usize = PIPE + 0x1108;
const WRITE: usize = RX + 0x1102;
const COUNT: usize = RX + 0x1104;
const BUFFER: usize = IO + 1024;
const DATA: usize = BUFFER + 32;

fn half(at: usize, val: usize) {
    unsafe { core::ptr::write_volatile(at as *mut u16, val as u16) }
}
fn read(at: usize) -> usize {
    unsafe { core::ptr::read_volatile(at as *const u16) as usize }
}
extern "C" fn buffer(id: u32, out: *mut usize) -> u32 {
    if id != 1 && id != 2 {
        fail(b"pipe id\0")
    }
    unsafe { out.write(BUFFER) };
    0
}
fn compare(data: &[u8], size: usize, pos: usize, count: usize) {
    let parse: extern "C" fn(usize) = unsafe { core::mem::transmute(0x4b68fusize) };
    let index = 127;
    half(WRITE, index);
    half(COUNT, count);
    half(RX + 0x1100, (index + 128 - count) % 128);
    word(BUFFER + 4, DATA as u32);
    half(BUFFER + 8, size);
    half(BUFFER + 10, pos);
    half(BUFFER + 12, (pos + data.len()) % size);
    half(BUFFER + 14, data.len());
    half(BUFFER + 16, size - 1 - data.len());
    for (i, &byte) in data.iter().enumerate() {
        put(DATA + (pos + i) % size, byte);
    }
    parse(PIPE);
    let (first, second) = data.split_at((size - pos).min(data.len()));
    let result = rf::receive(first, second, size - 1, |packet| {
        if count == QUEUE_CAPACITY {
            return false;
        }
        let at = RX + index * MAX_RF_SIZE + 2;
        for (i, byte) in packet.to_spi_slot().unwrap().into_iter().enumerate() {
            if get(at + i) != byte {
                fail(b"pipe data\0")
            }
        }
        true
    });
    let accepted = usize::from(matches!(result, Receive::Accepted(_)));
    if read(WRITE) != (index + accepted) % 128 || read(COUNT) != count + accepted {
        fail(b"pipe queue\0")
    }
    let used = result.consumed();
    if read(BUFFER + 10) != (pos + used) % size
        || read(BUFFER + 14) != data.len() - used
        || read(BUFFER + 16) != size - 1 - data.len() + used
    {
        fail(b"pipe cursor\0")
    }
}
pub fn exercise() {
    word(TABLE + 0x44, buffer as *const () as u32);
    let mut cases = 0;
    for id in [1, 2] {
        put(PIPE, id);
        for len in 0..=MAX_PAYLOAD {
            for more in [true, false] {
                let mut bytes = [0; MAX_RF_SIZE];
                let payload = core::array::from_fn::<_, MAX_PAYLOAD, _>(|i| i as u8 + 1);
                let packet = Packet {
                    command: 10,
                    device: id + 2,
                    more,
                    payload: &payload[..len],
                };
                let n = packet.write_rf(&mut bytes).unwrap().len();
                for pos in 0..40 {
                    for count in [0, 126, 127] {
                        compare(&bytes[..n], 40, pos, count);
                        cases += 1;
                    }
                }
                for cut in 0..n {
                    compare(&bytes[..cut], 40, 39, 0);
                    cases += 1;
                }
                compare(&bytes[..n], n + 1, n, 0);
                cases += 1;
                for at in 0..n {
                    bytes[at] ^= 1;
                    compare(&bytes[..n], 40, 37, 0);
                    bytes[at] ^= 1;
                    cases += 1;
                }
            }
        }
    }
    if cases != 18676 {
        fail(b"pipe cases\0")
    }
    print(b"pipe passed 18676 RF receive cases\n\0");
}
