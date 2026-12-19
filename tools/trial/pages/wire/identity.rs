use super::{ACK, ERR, METHODS, TX, poll_return, read, reset, send, setup, write};

const SNAPSHOT: usize = 0x310000;
const MBR: usize = 0xff8;
const SPAN: usize = 0x7b8e8;
const CODE: &[u8; 28] = b"C00077000,00006f54,080f9450#";
const POINTERS: [(u32, &[u8; 28]); 3] = [
    (0x75000, b"C00000ff8,00000004,02b9676b#"),
    (0x77000, b"C00000ff8,00000004,3af4218b#"),
    (u32::MAX, b"C00000ff8,00000004,ffffffff#"),
];

extern "C" fn reply_queue() -> usize {
    // Only install the guest return after the loader has finished reading itself.
    poll_return(true);
    TX
}

fn compare(request: &[u8; 28], matches: bool) {
    assert!((request.as_ptr() as usize + request.len()) <= SNAPSHOT);
    assert_eq!(request[0], b'C');
    reset();
    for at in (4..0x80000).step_by(4) {
        write(SNAPSHOT + at, read(at));
    }
    send(request, if matches { ACK } else { ERR });
    poll_return(false);
    for at in (4..0x80000).step_by(4) {
        assert_eq!(read(at), read(SNAPSHOT + at));
    }
}

pub fn exercise() {
    let saved = read(MBR);
    let original = read(SPAN);
    assert_eq!(original, 0x76000);
    setup();
    write(METHODS + 24, reply_queue as *const () as u32);
    compare(CODE, true);
    compare(b"C00077000,00006f54,080f9451#", false);
    for candidate in [0x75000, 0x77000, u32::MAX, 0x76000] {
        write(MBR, candidate);
        for (expected, request) in POINTERS {
            compare(request, candidate == expected);
        }
        compare(CODE, true);
    }
    write(MBR, 0x77000);
    write(SPAN, 0x74000);
    compare(CODE, false);
    compare(POINTERS[1].1, true);
    write(SPAN, original);
    write(MBR, saved);
    compare(CODE, true);
}
