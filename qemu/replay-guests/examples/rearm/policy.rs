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
    let tracked = cfg!(feature = "rearm-tracked");
    let expected: &[Packet] = match (index, timed) {
        (0 | 1, false) => &[HOLD, K(A), K(A | BACKSPACE), K(A), UP, RELEASE, K(B), UP],
        (2 | 3, false) => &[HOLD, K(BACKSPACE), UP, RELEASE],
        (4 | 5, _) => &[LAYER_ON, LAYER_OFF],
        (6, _) | (7, false) => &[K(ESC), K(BOTH), K(ESC), UP],
        (0 | 2 | 7, true) => &[UP, Aux, Aux, Aux],
        (1, true) => &[HOLD, K(A), UP, Aux, Aux, Aux, RELEASE],
        (3, true) => &[HOLD, UP, Aux, Aux, Aux, RELEASE],
        (8 | 10 | 11, false) => &[K(ESC), K(BOTH), K(BOTH | A), K(BOTH), K(BACKSPACE), UP],
        (9, false) => &[K(ESC), K(BOTH), K(BOTH | A), K(BOTH), K(ESC), UP],
        (12 | 13, false) => &[
            K(ESC),
            K(BOTH),
            K(BOTH | A),
            K(BOTH),
            K(BOTH | A),
            K(BOTH),
            K(BOTH | A),
            K(BOTH),
            K(if index == 12 { BACKSPACE } else { ESC }),
            UP,
        ],
        (14 | 15, false) => &[
            K(ESC),
            K(BOTH),
            K(BOTH | A),
            K(BOTH),
            K(BACKSPACE),
            UP,
            K(ESC),
            UP,
        ],
        (16, false) => &[
            K(ESC),
            K(BOTH),
            K(BOTH | A),
            K(BOTH),
            K(BOTH | A),
            K(BOTH),
            K(BACKSPACE),
            UP,
        ],
        (13, true) if tracked => &[K(ESC), K(BOTH), K(ESC), UP, Aux, Aux, Aux],
        (14, true) if tracked => &[K(ESC), K(BOTH), K(BACKSPACE), UP, Aux, Aux, Aux],
        (14 | 15, true) => &[K(ESC), K(BOTH), K(BACKSPACE), UP, Aux, Aux, Aux, K(ESC), UP],
        (16, true) if tracked => &[K(ESC), K(BOTH), Aux, Aux, Aux, K(BACKSPACE), UP],
        (16, true) => &[
            K(ESC),
            K(BOTH),
            UP,
            Aux,
            Aux,
            Aux,
            K(BOTH),
            K(BOTH | A),
            K(BOTH),
            K(BACKSPACE),
            UP,
        ],
        (12, true) if tracked => &[K(ESC), K(BOTH), K(BACKSPACE), UP, Aux, Aux, Aux],
        (10 | 11, true) if tracked => &[K(ESC), K(BOTH), K(BACKSPACE), Aux, Aux, Aux, UP],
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
        (12 | 13, true) => &[K(ESC), K(BOTH), UP, Aux, Aux, Aux],
        _ => unreachable!(),
    };
    // Lens events travel on the configuration interface, so only their order among
    // themselves and the order of keyboard reports can be compared. A timed recovery no longer
    // holds them back. It resynchronises the layer, and resetting the Lens state there drops
    // the release of a held gesture.
    let lens = |p: &&Packet| matches!(p, Packet::Lens(..));
    let timed_lens: &[Packet] = match index {
        0 | 1 => &[HOLD, LAYER_OFF],
        2 | 3 => &[HOLD, RELEASE, LAYER_OFF],
        4 | 5 => &[LAYER_ON, LAYER_OFF],
        6 => &[],
        16 => &[LAYER_OFF; 3],
        _ => &[LAYER_OFF],
    };
    if timed {
        assert!(packets.iter().filter(lens).eq(timed_lens));
    } else {
        assert!(packets.iter().filter(lens).eq(expected.iter().filter(lens)));
    }
    assert!(
        packets
            .iter()
            .filter(|p| !lens(p))
            .eq(expected.iter().filter(|p| !lens(p)))
    );
}

#[inline(never)]
pub(super) fn measure(
    index: usize,
    traffic: &Traffic,
    service: &mut impl FnMut(),
    usb: &mut impl FnMut(),
) {
    let (button, block, duration) = match index {
        0..=5 => (
            [MACRO, OVERLAY, LAYER][index / 2],
            [10, 40][index % 2],
            1500,
        ),
        6 => (ESCAPE, 10, 999),
        7 => (ESCAPE, 10, 1000),
        8..=15 => (CHORD, 10, 1500),
        16 => (CHORD, 10, 3500),
        _ => unreachable!(),
    };
    let mut packets = heapless::Vec::<Packet, 32>::new();
    for ms in 0..(block + duration + 1200) {
        put(RTC, ((ms + 2usize) * 32768).div_ceil(1000) as u32);
        traffic.blocked.set((block..block + duration).contains(&ms));
        if button == CHORD {
            let (left, right) = match index {
                9 | 13 => (60, 40),
                10 => (40, 1200),
                11 => (40, 1700),
                16 => (3700, 3800),
                _ => (40, 60),
            };
            let second_up = match index {
                14 => 1200,
                15 => 1700,
                _ => 0,
            };
            let deep = matches!(index, 12 | 13);
            if [1, 10, 11, left].contains(&ms)
                || (deep && (12..16).contains(&ms))
                || (second_up != 0 && (ms == 900 || ms == second_up))
                || (index == 16 && matches!(ms, 3300 | 3310))
                || ms.is_multiple_of(250)
            {
                let escape = (1..left).contains(&ms) || (900..second_up).contains(&ms);
                let tap = ms == 10 || deep && matches!(ms, 12 | 14) || index == 16 && ms == 3300;
                input(
                    0,
                    (ESCAPE * u8::from(escape)) | (CHORD * u8::from(tap)),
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
        }
        if let Some(event) = traffic::take_event(&traffic.event) {
            packets
                .push(match event {
                    Event::Layer(layer) => Packet::Lens(2, layer),
                    Event::Lens { kind, value } => Packet::Lens(kind, value),
                    Event::Save(_) | Event::Keys(_) | Event::Battery(_) => unreachable!(),
                })
                .unwrap();
        }
        if traffic.reports.get() != before {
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
    assert!(
        traffic.blocked_polls.get() > 0 || packets.iter().all(|p| matches!(p, Packet::Lens(..)))
    );
    assert!(!traffic.keys_down.get());
    print(format_args!(
        "policy timed={} tracked={} case={index} {packets:?}",
        cfg!(feature = "rearm-recovery"),
        cfg!(feature = "rearm-tracked")
    ));
    check(index, cfg!(feature = "rearm-recovery"), &packets);
}
