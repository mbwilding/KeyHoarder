pub(in crate::pages) mod identity;
mod start;
use super::{APP, BASE, BATCHES, COUNT, END, LIMIT, LOG, NEXT, PAGE, queue, read, write};
use core::{
    arch::naked_asm,
    ptr::{read_volatile, write_volatile},
};
pub(super) use start::exercise as start_ack;
const STATE: usize = 0x20008374;
const RX: usize = BASE + 0x2100;
const TX: usize = RX + 0x20;
const PORT: usize = TX + 0x20;
const METHODS: usize = PORT + 0x10;
const PARSER: usize = METHODS + 0x20;
const REPLY: usize = PARSER + 0x40;

extern "C" fn rx() -> usize {
    RX
}
extern "C" fn tx() -> usize {
    TX
}

#[unsafe(naked)]
unsafe extern "C" fn poll(state: usize) {
    naked_asm!(
        "push.w {{r4-r11,lr}}",
        "sub sp,#36",
        "mov r4,r0",
        "ldr pc,=0x7bbbb"
    )
}

fn setup() {
    assert_eq!(read(0x7879c) as usize, STATE);
    write(STATE + 4, PARSER as u32);
    write(STATE + 8, PORT as u32);
    write(STATE + 16, BASE as u32);
    write(STATE + 20, 0x79c01);
    write(PARSER + 20, (PARSER + 24) as u32);
    write(PORT + 4, METHODS as u32);
    write(METHODS + 4, rx as *const () as u32);
    write(METHODS + 24, tx as *const () as u32);
}

fn poll_return(enable: bool) {
    for (addr, old, new) in [
        (0x7bbce, 0x692f, 0xb009),
        (0x7bbd0, 0x783b, 0xe8bd),
        (0x7bbd2, 0x3b01, 0x8ff0),
    ] {
        let (old, new) = if enable { (old, new) } else { (new, old) };
        let ptr = addr as *mut u16;
        unsafe {
            assert_eq!(read_volatile(ptr), old);
            write_volatile(ptr, new);
        }
    }
}

pub fn prepare() {
    setup();
    poll_return(true);
    let timer = 0x78b5c as *mut u16;
    unsafe {
        assert_eq!(read_volatile(timer), 0xb570);
        write_volatile(timer, 0x4770);
    }
}

fn receive(bytes: &[u8], len: usize, reply: &[u8], remaining: usize) {
    queue(RX, bytes.as_ptr() as usize, bytes.len());
    write(RX + 12, len as u32 * 0x10001);
    write(
        RX + 16,
        ((bytes.len() as u32) << 16) | (bytes.len() - len) as u32,
    );
    poll_reply(reply, remaining);
}

fn poll_reply(reply: &[u8], remaining: usize) {
    write(REPLY, 0);
    write(REPLY + 4, 0);
    queue(TX, REPLY, 16);
    write(TX + 12, 0);
    unsafe { poll(STATE) };
    assert_eq!((read(RX + 12) >> 16) as usize, remaining);
    assert_eq!((read(TX + 12) >> 16) as usize, reply.len());
    for (i, &byte) in reply.iter().enumerate() {
        assert_eq!(unsafe { read_volatile((REPLY + i) as *const u8) }, byte);
    }
}

fn send(bytes: &[u8], reply: &[u8]) {
    receive(bytes, bytes.len(), reply, 0)
}

const ERR: &[u8] = b"ERR\r\n";
const CRC_FRAME: usize = 28;
const ACK: &[u8] = b"ACK\r\n";

pub const RUST: &[u8] = include_bytes!(concat!(env!("TRIAL_DIR"), "/application.stream"));
pub const STOCK: &[u8] = include_bytes!(concat!(env!("TRIAL_DIR"), "/stock.stream"));

fn reset() {
    write(STATE, 1);
    write(COUNT, 0);
    write(BATCHES, 0);
}

fn pages(start: usize, end: usize) {
    let count = (end - start) / PAGE;
    assert_eq!(read(COUNT) as usize, count);
    assert_eq!(read(BATCHES) as usize, count.div_ceil(15));
    for i in 0..count {
        assert_eq!(read(LOG + i * 4) as usize, start + i * PAGE);
    }
}

fn prefix(frame: &[u8], split: usize) {
    receive(frame, split, &[], split);
    let append: unsafe extern "C" fn(usize, usize) = unsafe { core::mem::transmute(0x773d9usize) };
    unsafe { append(RX, frame.len() - split) };
}

pub fn controls(limit: usize, rust_end: usize, stock_end: usize) {
    for (stream, end) in [(RUST, rust_end), (STOCK, stock_end)] {
        for split in 1..19 {
            reset();
            prefix(&stream[..19], split);
            pages(APP, APP);
            poll_reply(ACK, 0);
            pages(APP, super::rollback::ceiling(end));
        }
    }
    for (command, start, end) in [
        (&b"E00027000,0004b000#"[..], super::RF, 0x72000),
        (b"E00027000#", super::RF, limit),
        (b"E0002e000,00001000#", APP, APP + PAGE),
        (b"E0002e000,00001001#", APP, APP + 2 * PAGE),
        (b"E0002e000,#", APP, limit),
    ] {
        reset();
        send(command, ACK);
        pages(start, end);
    }
    reset();
    send(b"E0002e000,0004a000#", ERR);
    pages(APP, APP);
}

pub fn replay(mut stream: &[u8], end: usize) {
    reset();
    send(&stream[..19], ACK);
    stream = &stream[19..];
    pages(APP, super::rollback::ceiling(end));
    for start in (APP..end).step_by(PAGE) {
        let last = (start + PAGE).min(end);
        let len = last - start;
        send(&stream[..10], ACK);
        assert_eq!(read(STATE) & 255, 2);
        assert_eq!(read(STATE + 12) as usize, len);
        for part in stream[10..10 + len].chunks(200) {
            send(part, &[]);
        }
        assert_eq!(read(STATE) & 255, 1);
        stream = &stream[10 + len..];
        write(NEXT, start as u32);
        write(END, last as u32);
        send(&stream[..19], ACK);
        assert_eq!(read(NEXT) as usize, last);
        assert_eq!(read(LIMIT) as usize, last + 4);
        stream = &stream[19..];
    }
    let (crc, stream) = stream.split_at(CRC_FRAME);
    assert_eq!(crc[0], b'C');
    send(crc, ACK);
    assert_eq!(stream, b"S#");
    send(stream, ACK);
    assert_eq!(read(BASE) & 255, 4);
    write(BASE, 0);
}

pub fn check_interrupted(stream: &[u8], complete: bool) {
    let payload = stream.strip_suffix(b"S#").unwrap();
    reset();
    send(
        &payload[payload.len() - CRC_FRAME..],
        if complete { ACK } else { ERR },
    );
    pages(APP, APP);
    assert_ne!(read(BASE) & 255, 4);
}

pub fn crc_controls(stream: &[u8], combined: &[u8; CRC_FRAME], end: usize) {
    let before_start = stream.strip_suffix(b"S#").unwrap();
    let crc = &before_start[before_start.len() - CRC_FRAME..];
    reset();
    for split in 1..crc.len() {
        prefix(crc, split);
        poll_reply(ACK, 0);
    }
    send(combined, ACK);
    for (addr, bit) in [
        (super::RF, 1),
        (APP, 1),
        (APP + PAGE, 1),
        (end - 4, 1 << 31),
        (end, 1),
    ] {
        let original = read(addr);
        write(addr, original ^ bit);
        send(crc, if (APP..end).contains(&addr) { ERR } else { ACK });
        send(combined, if addr < end { ERR } else { ACK });
        write(addr, original);
    }
    assert_ne!(read(BASE) & 255, 4);
    pages(APP, APP);
}
