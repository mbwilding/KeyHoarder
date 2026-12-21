use super::{IO, fail, get, print, put, radio::TABLE, word};
use dygma_protocol::{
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
    transmit();
    bursts(false);
    print(b"pipe drained 5632 key frames across 256 paired backlogs\n\0");
    bursts(true);
    print(b"pipe drained 6656 mixed key frames across 256 full rings\n\0");
    routing();
    print(b"pipe passed 18676 RF receive cases\n\0");
}

const TX_COUNT: usize = PIPE + 0x1106;
const SPACE: usize = DATA + 64;
const STATUS: usize = SPACE + 1;
const SENT: usize = SPACE + 2;

extern "C" fn space(_: u32, out: *mut u16) -> u32 {
    unsafe { out.write(u16::from(get(SPACE))) };
    0
}
extern "C" fn load(_: u32, out: *mut u16) -> u32 {
    unsafe { out.write(0) };
    0
}
extern "C" fn send(id: u32, bytes: usize, len: usize) -> u32 {
    if id != u32::from(get(PIPE)) || len > MAX_RF_SIZE || get(SENT) != 0 {
        fail(b"invalid send\0")
    }
    put(SENT, len as u8);
    for i in 0..len {
        put(SENT + 1 + i, get(bytes + i))
    }
    get(STATUS).into()
}

fn transmit() {
    use rf::{Transmit, Transmitter};
    let init: extern "C" fn(usize, u32) = unsafe { core::mem::transmute(0x4b625usize) };
    let connect: extern "C" fn(usize) = unsafe { core::mem::transmute(0x4b755usize) };
    let disconnect: extern "C" fn(usize) = unsafe { core::mem::transmute(0x4b75busize) };
    let enqueue: extern "C" fn(usize, *mut u8) -> u32 =
        unsafe { core::mem::transmute(0x4b785usize) };
    let run: extern "C" fn(usize) = unsafe { core::mem::transmute(0x4b6e3usize) };
    word(TABLE + 0x48, space as *const () as u32);
    word(TABLE + 0x4c, load as *const () as u32);
    word(TABLE + 0x3c, send as *const () as u32);
    half(BUFFER + 14, 0);
    let mut calls = 0;
    for id in [1, 2] {
        init(PIPE, id);
        let mut tx = Transmitter::default();
        for round in 0..4 {
            for i in usize::from(round != 0)..130 {
                if i == 1 {
                    tx.set_connected(true);
                    connect(PIPE);
                }
                let payload = [i as u8; MAX_PAYLOAD];
                let packet = Packet {
                    command: i as u8,
                    device: 6,
                    more: i % 2 == 1,
                    payload: &payload[..i % 29],
                };
                let mut slot = packet.to_spi_slot().unwrap();
                slot[3] ^= 0xff;
                let accepted = enqueue(PIPE, slot.as_mut_ptr()) != 0;
                if accepted != tx.enqueue(packet).unwrap() || read(TX_COUNT) != tx.queued() {
                    fail(b"transmit enqueue\0")
                }
            }
            for i in 0..if round == 3 { 16 } else { 130 } {
                let len = 6 + (i + 1) % 29;
                for free in [len - 1, len] {
                    put(SENT, 0);
                    put(SPACE, free as u8);
                    put(STATUS, round);
                    run(PIPE);
                    let result = tx.transmit(free, |bytes| {
                        if usize::from(get(SENT)) != bytes.len()
                            || bytes
                                .iter()
                                .enumerate()
                                .any(|(j, b)| get(SENT + 1 + j) != *b)
                        {
                            fail(b"transmit bytes\0")
                        }
                        calls += 1;
                        round
                    });
                    if matches!(result, Transmit::Submitted(_)) != (get(SENT) > 0)
                        || tx.queued() != read(TX_COUNT)
                    {
                        fail(b"transmit pop\0")
                    }
                }
            }
            if round == 3 {
                disconnect(PIPE);
                tx.set_connected(false);
                if tx.queued() != 0 || read(TX_COUNT) != 0 {
                    fail(b"tx disconnect\0")
                }
            }
        }
    }
    if calls != 794 {
        fail(b"tx count\0")
    }
    print(b"pipe sent 794 frames including gateway errors\n\0")
}

const MODEL: usize = IO + 1408;
const EVENT: usize = MODEL + 32;

extern "C" fn reconnect(instance: usize, event: u32) {
    if instance != MODEL || event != 1 || get(EVENT) != 0 {
        fail(b"reconnect callback\0")
    }
    put(EVENT, 1)
}

fn routing() {
    use dygma_protocol::{Side, rf::Incoming};
    let attach: extern "C" fn(usize, usize) = unsafe { core::mem::transmute(0x4b3edusize) };
    let send: extern "C" fn(usize, *mut u8) -> u32 = unsafe { core::mem::transmute(0x4b3ffusize) };
    let receive: extern "C" fn(usize, *mut u8) -> u32 =
        unsafe { core::mem::transmute(0x4b439usize) };
    let detach: extern "C" fn(usize) = unsafe { core::mem::transmute(0x4b423usize) };
    let initialise: extern "C" fn(usize, *const u8) -> u32 =
        unsafe { core::mem::transmute(0x4b475usize) };
    let mut reconnects = 0;
    let mut accepted = 0;
    for (kind, side) in [(1u8, Side::Left), (2u8, Side::Right)] {
        initialise(MODEL, &kind);
        word(MODEL + 16, MODEL as u32);
        word(MODEL + 20, reconnect as *const () as u32);
        for id in [1, 2] {
            put(PIPE, id);
            put(PIPE + 1, 1);
            attach(MODEL, PIPE);
            for device in 0..=255 {
                let packet = Packet {
                    command: 10,
                    device,
                    more: true,
                    payload: &[1, 2, 3, 4, 5],
                };
                let mut bytes = packet.to_spi_slot().unwrap();
                let expected = rf::outgoing(side, packet);
                if (send(MODEL, bytes.as_mut_ptr()) != 0) != expected.is_ok() {
                    fail(b"rf send route\0")
                }
                if let Ok(routed) = expected {
                    if bytes != routed.to_spi_slot().unwrap() {
                        fail(b"rf sender identity\0")
                    }
                    accepted += 1;
                }
                put(EVENT, 0);
                half(RX + 0x1100, 0);
                half(WRITE, 1);
                half(COUNT, 1);
                for (i, b) in packet.to_spi_slot().unwrap().into_iter().enumerate() {
                    put(RX + 2 + i, b);
                }
                let success = receive(MODEL, bytes.as_mut_ptr()) != 0;
                let valid = matches!(rf::incoming(side, packet), Incoming::Deliver(_));
                if success != valid
                    || get(EVENT) != u8::from(!valid)
                    || read(COUNT) != 0
                    || bytes != packet.to_spi_slot().unwrap()
                {
                    fail(b"rf receive route\0")
                }
                reconnects += get(EVENT) as u32;
            }
            if read(TX_COUNT) != 2 {
                fail(b"rf routed count\0")
            }
            detach(MODEL);
            if read(TX_COUNT) != 0 || get(PIPE + 1) != 1 {
                fail(b"rf model detach\0")
            }
        }
    }
    if reconnects != 1020 || accepted != 8 {
        fail(b"rf route count\0")
    }
    print(b"pipe matched 1024 device routes in each direction\n\0")
}

const BURST: usize = 0x20039000;
const RING: usize = 128;
const STOCK_FRAMES: usize = 11;
const MIXED_FRAMES: usize = 13;

extern "C" fn burst_buffer(id: u32, out: *mut usize) -> u32 {
    if !(1..=2).contains(&id) {
        fail(b"burst pipe id\0");
    }
    unsafe {
        out.write(BURST + (id as usize - 1) * 256);
    }
    0
}

fn bursts(mixed: bool) {
    let init: extern "C" fn(usize, u32) = unsafe { core::mem::transmute(0x4b625usize) };
    let connect: extern "C" fn(usize) = unsafe { core::mem::transmute(0x4b755usize) };
    let run: extern "C" fn(usize) = unsafe { core::mem::transmute(0x4b6e3usize) };
    let pop: extern "C" fn(usize, *mut u8) -> u32 = unsafe { core::mem::transmute(0x4b7b1usize) };
    word(TABLE + 0x44, burst_buffer as *const () as u32);
    let pipes = [PIPE, 0x2003a000];

    let buffers = [BURST, BURST + 256];
    let frames = if mixed { MIXED_FRAMES } else { STOCK_FRAMES };
    let frame = |hand: usize, index: usize, chord: bool, out: &mut [u8; MAX_RF_SIZE]| {
        let key = [[0, 0, 0, 0, 1], [0, 4, 0, 0, 0]][hand];
        let mut encoded = [0; 10];
        let rows = if index + 1 == frames {
            [0; 5]
        } else if chord {
            key
        } else {
            [index as u8 + 1, 0, 0, 0, 0]
        };
        let payload = if mixed {
            let report = match index {
                1 | 10..=12 => rf::KeyReport::default(),
                2 | 4 | 6 | 8 => rf::KeyReport::new(key, key),
                _ => rf::KeyReport::new(key, [0; 5]),
            };
            report.encode(&mut encoded)
        } else {
            &rows
        };
        Packet {
            command: 10,
            device: hand as u8 + 3,
            more: false,
            payload,
        }
        .write_rf(out)
        .unwrap()
        .len()
    };
    let mut offsets = [0; MIXED_FRAMES + 1];
    for i in 0..frames {
        offsets[i + 1] = offsets[i] + frame(0, i, false, &mut [0; MAX_RF_SIZE]);
    }
    let total = offsets[frames];
    if total != if mixed { RING - 1 } else { STOCK_FRAMES * 11 } {
        fail(b"burst frame sizes\0");
    }
    for start in 0..RING {
        for blocked in 0..2 {
            let filler = Packet {
                command: 40,
                device: 3 + blocked as u8,
                more: false,
                payload: &[75],
            }
            .to_spi_slot()
            .unwrap();
            let chord = start % 2 == 0;
            let positions = [start, RING - 1 - start];
            for hand in 0..2 {
                let pipe = pipes[hand];
                init(pipe, hand as u32 + 1);
                connect(pipe);
                let buf = buffers[hand];
                word(buf + 4, (buf + 32) as u32);
                half(buf + 8, RING);
                half(buf + 10, positions[hand]);
                half(buf + 12, (positions[hand] + total) % RING);
                half(buf + 14, total);
                half(buf + 16, RING - 1 - total);
                for i in 0..frames {
                    let mut bytes = [0; MAX_RF_SIZE];
                    let len = frame(hand, i, chord, &mut bytes);
                    for (j, &byte) in bytes[..len].iter().enumerate() {
                        put(buf + 32 + (positions[hand] + offsets[i] + j) % RING, byte);
                    }
                }
                if hand == blocked {
                    for index in 0..QUEUE_CAPACITY {
                        for (j, &byte) in filler.iter().enumerate() {
                            put(pipe + (RX - PIPE) + index * MAX_RF_SIZE + 2 + j, byte);
                        }
                    }
                    half(pipe + COUNT - PIPE, QUEUE_CAPACITY);
                    half(pipe + WRITE - PIPE, QUEUE_CAPACITY);
                }
            }
            for t in 0..frames + QUEUE_CAPACITY {
                for hand in 0..2 {
                    let pipe = pipes[hand];
                    let buf = buffers[hand];
                    run(pipe);
                    let delay = usize::from(hand == blocked);
                    let consumed = offsets[(t + 1 - delay).min(frames)];
                    if read(buf + 10) != (positions[hand] + consumed) % RING
                        || read(buf + 14) != total - consumed
                        || read(buf + 16) != RING - 1 - total + consumed
                    {
                        fail(b"burst ring cursor\0");
                    }
                    let mut slot = [0u8; dygma_protocol::SLOT_SIZE];
                    let got = pop(pipe, slot.as_mut_ptr()) != 0;
                    let prior = delay * QUEUE_CAPACITY;
                    if t < prior && slot[..5] != filler[..5] {
                        fail(b"burst previous queue\0");
                    }
                    if got != (t < prior + frames) {
                        fail(b"burst queue count\0");
                    }
                    if (prior..prior + frames).contains(&t) {
                        let mut bytes = [0; MAX_RF_SIZE];
                        let len = frame(hand, t - prior, chord, &mut bytes);
                        if slot[..len - 2] != bytes[2..len] {
                            fail(b"burst key order\0");
                        }
                    }
                }
            }
        }
    }
    word(TABLE + 0x44, buffer as *const () as u32);
}
