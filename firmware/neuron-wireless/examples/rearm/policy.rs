use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Packet {
    Key(u8),
    Lens(u8, u8),
    Auxiliary,
}

const OVERLAY: u8 = 4;
const MACRO: u8 = 8;
const LAYER: u8 = 16;
const ESCAPE: u8 = 2;
const CHORD: u8 = 32;

const A: u8 = 1;
const B: u8 = 2;
const ESC: u8 = 8;
const BACKSPACE: u8 = 16;
const BOTH: u8 = ESC | BACKSPACE;

fn check(index: usize, timed: bool, packets: &[Packet]) {
    use Packet::{Auxiliary as Aux, Key as K, Lens as L};
    const UP: Packet = K(0);
    const HOLD: Packet = L(4, 2);
    const RELEASE: Packet = L(4, 0);
    const LAYER_ON: Packet = L(2, 1);
    const LAYER_OFF: Packet = L(2, 0);
    let expected: &[Packet] = match (index, timed) {
        (0 | 1, false) => &[HOLD, K(A), K(A | BACKSPACE), K(A), UP, RELEASE, K(B), UP],
        (2 | 3, false) => &[HOLD, K(BACKSPACE), UP, RELEASE],
        (4 | 5, false) => &[LAYER_ON, LAYER_OFF],
        (6, _) | (7, false) => &[K(ESC), K(BOTH), K(ESC), UP],
        (0 | 2 | 4 | 7, true) => &[UP, Aux, Aux, Aux],
        (1, true) => &[HOLD, K(A), UP, Aux, Aux, Aux, RELEASE],
        (3, true) => &[HOLD, UP, Aux, Aux, Aux, RELEASE],
        (5, true) => &[LAYER_ON, UP, Aux, Aux, Aux, LAYER_OFF],
        (8 | 10 | 11, false) => &[K(ESC), K(BOTH), K(BOTH | A), K(BOTH), K(BACKSPACE), UP],
        (9, false) => &[K(ESC), K(BOTH), K(BOTH | A), K(BOTH), K(ESC), UP],
        (12, false) => &[
            K(ESC),
            K(BOTH),
            K(BOTH | A),
            K(BOTH),
            K(BOTH | A),
            K(BOTH),
            K(BOTH | A),
            K(BOTH),
            K(BACKSPACE),
            UP,
        ],
        (8, true) => &[K(ESC), K(BOTH), K(BACKSPACE), UP, Aux, Aux, Aux],
        (9, true) => &[K(ESC), K(BOTH), K(ESC), UP, Aux, Aux, Aux],
        // Known failures: a held key can repeat, and a deeper release pair collapses.
        (10 | 11, true) => &[
            K(ESC),
            K(BOTH),
            K(BACKSPACE),
            UP,
            Aux,
            Aux,
            Aux,
            K(BACKSPACE),
            UP,
        ],
        (12, true) => &[K(ESC), K(BOTH), UP, Aux, Aux, Aux],
        _ => unreachable!(),
    };
    assert_eq!(packets, expected);
}

#[inline(never)]
pub(super) fn measure(
    index: usize,
    traffic: &Traffic,
    service: &mut impl FnMut(),
    usb: &mut impl FnMut(),
) {
    let (button, block, duration) = [
        (MACRO, 10, 1500),
        (MACRO, 40, 1500),
        (OVERLAY, 10, 1500),
        (OVERLAY, 40, 1500),
        (LAYER, 10, 1500),
        (LAYER, 40, 1500),
        (ESCAPE, 10, 999),
        (ESCAPE, 10, 1000),
        (CHORD, 10, 1500),
        (CHORD, 10, 1500),
        (CHORD, 10, 1500),
        (CHORD, 10, 1500),
        (CHORD, 10, 1500),
    ][index];
    let mut packets = heapless::Vec::<Packet, 32>::new();
    for ms in 0..2200 {
        put(RTC, ((ms + 2usize) * 32768).div_ceil(1000) as u32);
        traffic.blocked.set((block..block + duration).contains(&ms));
        if button == CHORD {
            let (left, right) = [(40, 60), (60, 40), (40, 1200), (40, 1700), (40, 60)][index - 8];
            if [1, 10, 11, left].contains(&ms)
                || (index == 12 && (12..16).contains(&ms))
                || ms.is_multiple_of(250)
            {
                input(
                    0,
                    (ESCAPE * u8::from((1..left).contains(&ms)))
                        | (CHORD * u8::from(ms == 10 || index == 12 && matches!(ms, 12 | 14))),
                    service,
                );
            }
            if [2, right].contains(&ms) || ms.is_multiple_of(250) {
                input(1, 2 * u8::from((2..right).contains(&ms)), service);
            }
        } else {
            let release = if button == MACRO { 11 } else { 60 };
            if ms == 10 || ms == release || ms.is_multiple_of(250) {
                input(0, if ms == 10 { button } else { 0 }, service);
            }
            if ms == 40 || ms == 41 || ms.is_multiple_of(250) {
                input(1, if ms == 40 { 2 } else { 0 }, service);
            }
        }
        service();
        let before = traffic.reports.get();
        let keys = traffic.keyboard_reports.get();
        usb();
        if traffic.blocked.get() {
            assert_eq!(before, traffic.reports.get());
            assert!(traffic.lens.get().is_none());
        }
        if let Some(bytes) = traffic.lens.take() {
            assert_eq!(before, traffic.reports.get());
            assert_eq!(bytes[..2], [5, 0xaa]);
            assert!(bytes[4..].iter().all(|b| *b == 0));
            packets.push(Packet::Lens(bytes[2], bytes[3])).unwrap();
        } else if traffic.reports.get() != before {
            assert_eq!(traffic.reports.get(), before + 1);
            if traffic.keyboard_reports.get() != keys {
                let data = traffic.keyboard.get();
                let bits = (data[2] >> 4) | (data[7] << 2);
                let mut expected = [0; 30];
                expected[0] = 1;
                expected[2] = (bits & 3) << 4;
                expected[7] = bits >> 2;
                assert_eq!(data, expected);
                packets.push(Packet::Key(bits)).unwrap();
            } else {
                packets.push(Packet::Auxiliary).unwrap();
            }
        }
    }
    assert!(traffic.blocked_polls.get() > 0);
    assert!(!traffic.keys_down.get());
    check(index, cfg!(feature = "rearm-recovery"), &packets);
    print(format_args!(
        "policy timed={} case={index} {packets:?}",
        cfg!(feature = "rearm-recovery")
    ));
}
