use super::{ACK, BASE, PORT, STATE, read, write};
use crate::pages::TIMER;
use core::{
    arch::naked_asm,
    ptr::{read_volatile, write_volatile},
};

const NVIC: usize = 0x241000;
const ABORT: usize = BASE + 0x2400;
extern "C" fn aborted(event: usize) {
    assert_eq!(read(event) & 0xffff00ff, 0x03820006);
    write(ABORT, read(ABORT) + 1);
}

const CDC: usize = 0x20007b14;
const CLASS: usize = 0x7de34;
const CLOCK: usize = 0x200082b8;
const RTC: usize = 0x220504;
const USB: usize = 0x240000;
const PENDING: usize = 0x20007d8c;
const TRANSFER: usize = 0x20007d90 + 24;
const LOCK: usize = BASE + 0x2300;
const RING: usize = 128;

const DEADLINE: u32 = 3277;

#[unsafe(naked)]
unsafe extern "C" fn advance(state: usize, mode: usize) -> u32 {
    naked_asm!(
        "push.w {{r4-r11,lr}}",
        "sub sp,#36",
        "mov r4,r0",
        "mov r5,r1",
        "adr lr,2f",
        "orr lr,lr,#1",
        "push {{r5-r7,lr}}",
        "ldr pc,=0x7bba9",
        "2:",
        "add sp,#36",
        "pop.w {{r4-r11,pc}}"
    )
}

fn patch(at: usize, old: u16, new: u16) {
    let p = at as *mut u16;
    unsafe {
        assert_eq!(read_volatile(p), old);
        write_volatile(p, new);
    }
}

fn begin(offset: usize) -> usize {
    for p in (CLOCK..CLOCK + 32).step_by(4) {
        write(p, 0);
    }
    write(RTC, 0);
    write(BASE, 3);
    write(BASE + 12, TIMER as u32);
    write(BASE + 16, (LOCK + 8) as u32);
    write(LOCK + 8, 0);
    write(STATE, 1);
    write(PORT, CDC as u32);
    write(PORT + 4, 0x7dcc8);
    write(CDC, CLASS as u32);
    write(CDC + 4, CLASS as u32);
    write(CDC + 16, LOCK as u32);
    write(CDC + 20, (LOCK + 4) as u32);
    write(CDC + 24, 0x01010000);
    write(CDC + 28, 0);
    write(0x200059e0, 0x20005ad4);
    let create: unsafe extern "C" fn(usize, *const usize) -> u32 =
        unsafe { core::mem::transmute(0x787a9usize) };
    for kind in [1, 2] {
        assert_eq!(
            unsafe { create(CDC + 4 + kind * 4, [kind, 0, RING].as_ptr()) },
            0
        );
    }
    let pair = read(CDC + 12) as usize;
    let tx = read(pair + 4) as usize;
    for q in [tx, read(pair + 8) as usize] {
        write(q + 8, RING as u32 | ((offset as u32) << 16));
        write(q + 12, offset as u32);
    }
    write(0x200081e4, CLASS as u32);
    let context = read(CLASS) as usize;
    write(context, 0);
    write(context + 32, 1);
    write(0x20008370, 1);
    write(0x20007fb4, aborted as *const () as u32);
    write(ABORT, 0);
    write(NVIC + 4, 0x80);
    write(USB + 0x500, 1);
    write(USB + 0x504, 1);
    write(0x200080c0, 0x20034000);
    write(0x200080c4, 0);
    write(0x200080c8, 0);
    write(0x200080cc, 0x80080);
    write(0x20007dfc, 4);
    write(PENDING, 0);
    write(USB + 0x510, 4);
    unsafe { write_volatile(0x2000823d as *mut u8, 2) };
    let input = read(read(CDC + 8) as usize + 8) as usize;
    let enqueue: unsafe extern "C" fn(usize, *const u8, usize) -> u32 =
        unsafe { core::mem::transmute(0x79b3busize) };
    assert_eq!(unsafe { enqueue(input, b"S#".as_ptr(), 2) }, 0);
    assert!(!service(0));
    assert_eq!(read(BASE) & 255, 4);
    assert_eq!(read(TIMER), DEADLINE);
    assert_eq!(read(TIMER + 4), 0);
    assert_eq!(read(tx + 12) >> 16, 5);
    read(pair + 8) as usize
}

fn service(tick: u32) -> bool {
    write(RTC, tick);
    unsafe { advance(STATE, BASE) != 0 }
}

fn complete(pos: usize) -> usize {
    assert_eq!(read(PENDING) & 4, 4);
    let addr = read(TRANSFER) as usize;
    let len = read(TRANSFER + 4) as usize;
    assert!(len > 0 && pos + len <= 5);
    for i in 0..len {
        assert_eq!(
            unsafe { read_volatile((addr + i) as *const u8) },
            ACK[pos + i]
        );
    }
    write(PENDING, 0);
    let event: unsafe extern "C" fn(usize, u32) =
        unsafe { core::mem::transmute(read(CLASS + 28) as usize) };
    unsafe { event(CLASS, 1) };
    pos + len
}

pub(in crate::pages) fn exercise() {
    // This replay exercises the parser and timer through USB teardown.
    super::poll_return(false);
    patch(0x78b5c, 0x4770, 0xb570);
    patch(0x7c1f2, 0x4b18, 0x2001);
    patch(0x7c1f4, 0xf04f, 0xbde0);
    // Guest RAM models the POWER, NVIC and USBD registers.
    patch(0x793ac, 0xf04f, 0xf44f);
    patch(0x793ae, 0x4380, 0x1300);
    for at in [0x79070, 0x78828, 0x7899c, 0x7a67c] {
        assert_eq!(read(at), 0xe000e100);
        write(at, NVIC as u32);
    }
    for at in [0x782b8, 0x7a680, 0x7a6b0, 0x796d8] {
        assert_eq!(read(at), 0x40027000);
        write(at, USB as u32);
    }
    crate::button::flash::snapshot();
    for offset in 0..RING {
        for at in [Some(DEADLINE - 1), Some(DEADLINE), None] {
            begin(offset);
            assert!(!service(1));
            assert_eq!(read(TRANSFER + 4) as usize, (RING - offset).min(ACK.len()));
            for tick in [DEADLINE - 1, DEADLINE] {
                assert!(!service(tick));
                assert_eq!(read(BASE) & 255, if tick == DEADLINE { 5 } else { 4 });
                if at == Some(tick) {
                    let mut pos = complete(0);
                    if pos < ACK.len() {
                        pos = complete(pos);
                    }
                    assert_eq!(pos, ACK.len());
                }
            }
            handoff(at.is_none());
        }
        let consumer = begin(offset);
        write(read(CLASS) as usize + 32, 0);
        assert!(!service(DEADLINE));
        assert_eq!(read(PENDING), 0);
        assert_eq!(read(consumer + 12) >> 16, 5);
        handoff(false);
    }
    for prefix in 1..ACK.len() {
        begin(RING - prefix);
        assert!(!service(1));
        assert_eq!(complete(0), prefix);
        assert_eq!(read(TRANSFER + 4) as usize, ACK.len() - prefix);
        assert!(!service(DEADLINE));
        handoff(true);
    }
    begin(0);
    assert!(!service(DEADLINE));
    handoff(true);
    crate::button::flash::unchanged();
    patch(0x7c1f2, 0x2001, 0x4b18);
    patch(0x7c1f4, 0xbde0, 0xf04f);
}

fn handoff(abort: bool) {
    assert_eq!(read(BASE) & 255, 5);
    assert_eq!(read(PENDING), if abort { 4 } else { 0 });
    assert!(service(DEADLINE + 1));
    assert_eq!(read(USB + 0x504), 0);
    assert_eq!(read(USB + 0x500), 0);
    assert_eq!(read(ABORT), abort as u32);
    assert_eq!(read(PENDING), 0);
}
