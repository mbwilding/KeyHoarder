use super::{COMMIT, MANAGER, SIZE, ble, check, get, load, print, put};
use crate::word;

const NAME: usize = 0x2000a93b;
const CHANGED: usize = 0x2000a965;
const CALLBACK: usize = 0x2000a95c;
const CLOCK: usize = 0x20011eb0;

fn event(id: u8, count: u8, bytes: &[u8]) {
    let handler: extern "C" fn(&[u8; 48], usize) = unsafe { core::mem::transmute(0x321c5usize) };
    let mut event = [0; 48];
    event[0] = id;
    event[10] = count;
    event[12] = bytes.len() as u8;
    event[16..16 + bytes.len()].copy_from_slice(bytes);
    handler(&event, 0);
}

fn response(count: u8, bytes: &[u8]) {
    put(CHANGED, 0);
    put(MANAGER, 0);
    event(53, count, bytes);
    assert_eq!(get(CHANGED), count);
    assert_eq!(get(MANAGER), count);
}

pub(super) fn exercise(image: &mut [u8; SIZE]) {
    let timer: extern "C" fn(usize, u32) = unsafe { core::mem::transmute(0x426c1usize) };
    let tick = |now| {
        word(CLOCK, now);
        timer(MANAGER, 2000);
    };
    word(CALLBACK, 0x42131);
    let mut retained = 0;
    for first in 0..=32 {
        for second in 0..=32 {
            let mut cache = [0; 32];
            for i in 0..32 {
                put(NAME + i, 0);
            }
            image[1893] = ((first + second) % 5) as u8;
            load(image);
            put(MANAGER + 344, 0);
            response(0, b"ignored");
            response(1, &[b'A'; 32][..first]);
            assert!(ble::cache_name(&mut cache, &[b'A'; 32][..first]));
            tick(0);
            event(17, 0, &[]);
            response(1, &[b'B'; 32][..second]);
            assert!(ble::cache_name(&mut cache, &[b'B'; 32][..second]));
            tick(1500);
            for (i, &byte) in cache.iter().enumerate() {
                assert_eq!(get(NAME + i), byte);
            }
            retained += usize::from(cache[second..].contains(&b'A'));
            tick(3500);
            assert_eq!(get(COMMIT), 0);
            tick(3501);
            let mut pending = ble::Pending::default();
            let changed = pending.queue(image, ble::Edit::Name(&cache)).unwrap();
            pending.apply(image);
            check(image, changed as usize);
        }
    }
    assert_eq!(retained, 528);
    word(CALLBACK, 0);
    print(b"peers matched 1089 name responses and 528 retained tails\n\0");
}
