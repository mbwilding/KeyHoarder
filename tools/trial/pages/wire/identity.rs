use super::{ACK, ERR, METHODS, TX, poll_return, read, reset, send, setup, write};

const SNAPSHOT: usize = 0x310000;
const MBR: usize = 0xff8;
const SPAN: usize = 0x7b8e8;
const STREAM: &[u8; 112] = include_bytes!(concat!(env!("TRIAL_DIR"), "/identity.stream"));

extern "C" fn reply_queue() -> usize {
    // Only install the guest return after the loader has finished reading itself.
    poll_return(true);
    TX
}

fn compare(request: &[u8; 28], matches: bool) {
    assert!((request.as_ptr() as usize + request.len()) <= SNAPSHOT);
    assert_eq!(request[0], b'C');
    for at in (4..0x80000).step_by(4) {
        write(SNAPSHOT + at, read(at));
    }
    send(request, if matches { ACK } else { ERR });
    poll_return(false);
    for at in (4..0x80000).step_by(4) {
        assert_eq!(read(at), read(SNAPSHOT + at));
    }
}

fn session(candidate: u32, historical: bool) {
    write(MBR, candidate);
    reset();
    let expected = [
        historical,
        candidate == 0x75000,
        candidate == 0x77000,
        candidate == u32::MAX,
    ];
    for (request, matches) in STREAM.as_chunks::<28>().0.iter().zip(expected) {
        compare(request, matches);
    }
}

pub fn exercise() {
    let code = &STREAM.as_chunks::<28>().0[0];
    let saved = read(MBR);
    let original = read(SPAN);
    assert_eq!(original, 0x76000);
    setup();
    write(METHODS + 24, reply_queue as *const () as u32);
    reset();
    compare(code, true);
    compare(b"C00077000,00006f54,080f9451#", false);
    for candidate in [0x75000, 0x77000, u32::MAX, 0x76000] {
        session(candidate, true);
    }
    write(SPAN, 0x74000);
    session(0x77000, false);
    write(SPAN, original);
    guarded();
    write(MBR, saved);
    compare(code, true);
}

fn guarded() {
    const TRIAL: &[u8; 168] = include_bytes!(concat!(env!("TRIAL_DIR"), "/application.guard"));
    const ROLLBACK: &[u8; 140] = include_bytes!(concat!(env!("TRIAL_DIR"), "/stock.guard"));
    assert!(TRIAL.starts_with(ROLLBACK) && ROLLBACK.starts_with(STREAM));
    let rf = read(crate::RF);
    write(MBR, 0x77000);
    if !crate::pages::rollback::PRIOR.is_empty() {
        reset();
        compare(TRIAL[140..].try_into().unwrap(), false);
        crate::pages::rollback::seed_prior();
    }
    let app = read(crate::APP);
    for (damage_rf, damage_app) in [(false, false), (false, true), (true, false)] {
        write(crate::APP, app ^ damage_app as u32);
        write(crate::RF, rf ^ damage_rf as u32);
        for stream in [TRIAL.as_slice(), ROLLBACK.as_slice()] {
            reset();
            let expected = [true, false, true, false, !damage_rf, !damage_app];
            for (i, request) in stream.as_chunks::<28>().0.iter().enumerate() {
                compare(request, expected[i]);
                if i >= 4 && !expected[i] {
                    break;
                }
            }
        }
    }
    write(crate::APP, app);
    write(crate::RF, rf);
}
