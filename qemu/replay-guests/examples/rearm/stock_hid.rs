use super::*;

const FIFO: usize = 0x2001d244;
const BUFFER: usize = 0x2001b304;
const ACCEPT: usize = 0x20001200;
const INDEX: usize = ACCEPT + 4;
const CTRL_FIRST: usize = INDEX + 4;
const ATTEMPTS: usize = CTRL_FIRST + 4;

fn payload(index: usize, ctrl_first: bool) -> [u8; 29] {
    let mut bytes = [0; 29];
    bytes[0] = u8::from((1..240).contains(&index) || (index == 240 && !ctrl_first));
    bytes[3] = u8::from(index < 240 || (index == 240 && ctrl_first)) << 3;
    bytes[6] = u8::from((2..240).contains(&index) && index.is_multiple_of(2)) << 1;
    bytes
}

extern "C" fn usb(_: usize, id: u32, data: *const u8, len: usize) -> u32 {
    assert_eq!((id, len), (1, 29));
    put(ATTEMPTS, get(ATTEMPTS) + 1);
    let index = get(INDEX);
    let expected = payload(index as usize, get(CTRL_FIRST) != 0);
    assert_eq!(unsafe { core::slice::from_raw_parts(data, len) }, expected);
    let accepted = get(ACCEPT);
    put(INDEX, index + accepted);
    accepted
}

pub(super) fn run() -> ! {
    // The guest controls the mode and USB acknowledgements while the stock queue runs.
    for (entry, value) in [(0x3db52, 1), (0x3db56, 0), (0x3234c, 0), (0x32358, 0)] {
        unsafe {
            write_volatile(entry as *mut u16, 0x2000 | value);
            write_volatile((entry + 2) as *mut u16, 0x4770);
        }
    }
    put(0x3e2b0, 0xf000f8df);
    put(0x3e2b4, usb as *const () as u32);
    cortex_m::asm::dsb();
    cortex_m::asm::isb();
    let config: unsafe extern "C" fn(usize, usize, u32, u32, u32) -> u32 =
        unsafe { transmute(0x30d89usize) };
    let enqueue: unsafe extern "C" fn(usize, u32, *const u8, usize) -> u32 =
        unsafe { transmute(0x4c755usize) };
    let send: unsafe extern "C" fn(usize) -> u32 = unsafe { transmute(0x4c7ddusize) };
    let peek: unsafe extern "C" fn(usize, *mut u8, u32) -> u32 = unsafe { transmute(0x30e81usize) };
    for ctrl_first in [false, true] {
        put(CTRL_FIRST, ctrl_first as u32);
        for overflow in [false, true] {
            assert_eq!(unsafe { config(FIFO, BUFFER, 8000, 1, 1) }, 1);
            put(ATTEMPTS, 0);
            put(INDEX, 0);
            put(ACCEPT, 0);
            for index in 0..242 {
                let bytes = payload(index, ctrl_first);
                assert_eq!(unsafe { enqueue(0, 1, bytes.as_ptr(), bytes.len()) }, 1);
                assert_eq!(unsafe { send(0) }, 0);
            }
            assert_eq!(get(ATTEMPTS), 242);
            if overflow {
                let bytes = payload(0, ctrl_first);
                unsafe { enqueue(0, 1, bytes.as_ptr(), bytes.len()) };
                let mut header = [0xff; 4];
                assert_eq!(unsafe { peek(FIFO, header.as_mut_ptr(), 4) }, 4);
                assert_eq!(get(FIFO + 8) >> 16, 19);
                assert_eq!(header, [0; 4]);
                continue;
            }
            put(ACCEPT, 1);
            for _ in 0..242 {
                assert_eq!(unsafe { send(0) }, 1);
            }
            assert_eq!(unsafe { send(0) }, 1);
            assert_eq!(get(INDEX), 242);
            assert_eq!(get(ATTEMPTS), 484);
        }
    }
    passed()
}
