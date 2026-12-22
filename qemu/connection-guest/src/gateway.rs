use super::{IO, fail, get, print, put, redirect, word};
use dygma_protocol::{
    MAX_PAYLOAD, Packet,
    rf::{Transmit, Transmitter},
};

const INSTANCE: usize = IO + 2048;
const TABLE: usize = INSTANCE + 8;
const RING: usize = TABLE + 48;
const START: usize = RING + 32;
const SIZE: usize = 40;
const ONLINE: usize = START + SIZE;
const SIGNAL: usize = ONLINE + 1;

extern "C" fn lookup(id: u32, out: *mut usize) -> u32 {
    if id != u32::from(get(ONLINE)) {
        return 1;
    }
    unsafe { out.write(INSTANCE) };
    0
}
extern "C" fn ring(instance: usize) -> usize {
    if instance != RING {
        fail(b"gateway instance\0")
    }
    RING
}
extern "C" fn notify(instance: usize) {
    if instance != RING || get(SIGNAL) != 0 {
        fail(b"gateway notify\0")
    }
    put(SIGNAL, 1)
}
fn value(offset: usize) -> usize {
    unsafe { core::ptr::read_volatile((RING + offset) as *const u16) as usize }
}
fn set(offset: usize, val: usize) {
    unsafe { core::ptr::write_volatile((RING + offset) as *mut u16, val as u16) }
}
fn prepare(pos: usize, free: usize) {
    set(10, (pos + free + 1) % SIZE);
    set(12, pos);
    set(14, SIZE - 1 - free);
    set(16, free);
}
fn check(pos: usize, free: usize, accepted: &[u8]) {
    if value(10) != (pos + free + 1) % SIZE
        || value(12) != (pos + accepted.len()) % SIZE
        || value(14) != SIZE - 1 - free + accepted.len()
        || value(16) != free - accepted.len()
        || get(SIGNAL) != u8::from(!accepted.is_empty())
    {
        fail(b"gateway ring state\0")
    }
    for i in 0..SIZE {
        let expected = accepted.get(i).copied().unwrap_or(0xab);
        if get(START + (pos + i) % SIZE) != expected {
            fail(b"gateway ring bytes\0")
        }
    }
}

pub fn exercise(api: &mut dygma_rf_gateway::Gateway) {
    use dygma_protocol::{Side, rf::Radio};
    let mut radio = unsafe { dygma_rf_gateway::Radio::new(api) };
    redirect(0x2761c, lookup as *const ());
    unsafe { core::arch::asm!("dsb", "isb") };
    word(INSTANCE, RING as u32);
    word(INSTANCE + 4, TABLE as u32);
    word(TABLE + 4, ring as *const () as u32);
    word(TABLE + 0x18, ring as *const () as u32);
    word(TABLE + 0x24, notify as *const () as u32);
    word(RING + 4, START as u32);
    set(8, SIZE);
    let mut queue = Transmitter::default();
    queue.set_connected(true);
    let mut cases = 0;
    for id in [1u8, 2] {
        for pos in 0..SIZE {
            for len in 0..=MAX_PAYLOAD {
                let payload = core::array::from_fn::<_, MAX_PAYLOAD, _>(|i| i as u8);
                let packet = Packet {
                    command: 42,
                    device: 6,
                    more: len % 2 == 0,
                    payload: &payload[..len],
                };
                let mut frame = [0; dygma_protocol::MAX_RF_SIZE];
                let expected = packet.write_rf(&mut frame).unwrap();
                if !queue.enqueue(packet).unwrap() {
                    fail(b"gateway enqueue\0")
                }
                for i in 0..SIZE {
                    put(START + i, 0xab);
                }
                put(SIGNAL, 0);
                put(ONLINE, id);
                prepare(pos, expected.len());
                let side = if id == 1 { Side::Left } else { Side::Right };
                let free = radio.free(side).unwrap_or_else(|_| fail(b"gateway free\0"));
                if free != expected.len() {
                    fail(b"gateway space\0")
                }
                for (online, available, accepted) in [
                    (0, expected.len(), false),
                    (id, expected.len() - 1, false),
                    (id, expected.len(), true),
                ] {
                    put(ONLINE, online);
                    prepare(pos, available);
                    let result = queue.try_transmit(free, |bytes| {
                        if bytes != expected {
                            fail(b"gateway retry frame\0")
                        }
                        match radio.send(side, bytes) {
                            Ok(()) => Ok(()),
                            Err(1) => Err(()),
                            _ => fail(b"gateway result\0"),
                        }
                    });
                    if result
                        != if accepted {
                            Ok(Transmit::Submitted(()))
                        } else {
                            Err(())
                        }
                        || queue.queued() != usize::from(!accepted)
                    {
                        fail(b"gateway retained\0")
                    }
                    check(pos, available, if accepted { expected } else { &[] });
                }
                let len = expected.len();
                prepare((pos + len) % SIZE, SIZE - 1 - len);
                let mut received = [0; dygma_protocol::MAX_RF_SIZE];
                put(ONLINE, 0);
                if radio.read(side, &mut received) != Err(1) || value(14) != len {
                    fail(b"gateway offline read\0")
                }
                put(ONLINE, id);
                let split = len / 2;
                if radio.read(side, &mut received[..split]) != Ok(split)
                    || radio.read(side, &mut received[split..]) != Ok(len - split)
                    || radio.read(side, &mut received) != Ok(0)
                    || received[..len] != *expected
                    || value(10) != (pos + len) % SIZE
                    || value(14) != 0
                    || value(16) != SIZE - 1
                {
                    fail(b"gateway partial read\0")
                }
                cases += 1;
            }
        }
    }
    if cases != 2320 {
        fail(b"gateway count\0")
    }
    print(b"gateway read 2320 frames in two parts each\n\0");
    print(b"gateway passed 2320 retries after 4640 rejected writes\n\0");
}
