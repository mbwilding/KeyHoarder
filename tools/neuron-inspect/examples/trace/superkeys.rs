use super::{Marker, Marker::*};

pub(super) fn analyse(events: Vec<(Marker, usize)>) {
    let mut trace = events.into_iter().peekable();
    let mut read_delay = None;
    println!("case delay poll turn spi macro hid socket1 socket2");
    for (case, pattern) in [
        (69, ["release", "press", "none", "none"]),
        (73, ["press", "release", "none", "none"]),
    ] {
        for delay in 0..4 {
            for _ in 0..2 {
                assert_eq!(trace.next().unwrap().0, Armed);
            }
            let mut turn = 0usize;
            let mut edges = 0;
            for (index, packets) in [1, 84, 1, 73].into_iter().enumerate() {
                assert_eq!(trace.next().unwrap().0, Begin);
                let mut polls = 0;
                let mut sent = 0;
                let write_turn = match index {
                    0 => Some(170),
                    2 => Some(148 + delay),
                    _ => None,
                };
                while trace.peek().unwrap().0 != Finish {
                    let (marker, start) = trace.next().unwrap();
                    assert_eq!(marker, Inject);
                    let mut expect = |expected| {
                        let (m, i) = trace.next().unwrap();
                        assert_eq!(m, expected);
                        i - start
                    };
                    expect(One);
                    expect(Two);
                    expect(Usb);
                    let one = expect(Armed);
                    let two = expect(Armed);
                    let edge = match trace.next_if(|v| matches!(v.0, TapPress | TapRelease)) {
                        Some((marker, _)) => {
                            assert_eq!(marker, if edges % 2 == 0 { TapPress } else { TapRelease });
                            edges += 1;
                            if marker == TapPress {
                                "press"
                            } else {
                                "release"
                            }
                        }
                        None => "none",
                    };
                    let hid = trace.next_if(|e| e.0 == HidSent).is_some();
                    assert!(edge == "none" || hid);
                    let packet = trace.next_if(|e| e.0 == Packet).is_some();
                    polls += 1;
                    if let Some(ack) = write_turn {
                        assert_eq!(packet, polls == ack);
                    } else if polls == 1 {
                        let skipped = !packet;
                        assert_eq!(*read_delay.get_or_insert(skipped), skipped);
                    } else {
                        assert!(packet);
                    }
                    sent += usize::from(packet);
                    if index == 2 && polls > delay {
                        let poll = polls - delay;
                        assert_eq!(edge, pattern[turn % 4], "case {case} turn {turn}");
                        assert!(hid, "missing HID report in case {case} turn {turn}");
                        let spi = if turn % 2 == 1 { "data" } else { "grant" };
                        println!(
                            "{case} {delay} {poll} {turn} {spi} {edge} {} {one} {two}",
                            usize::from(hid)
                        );
                    }
                    turn += 1;
                }
                assert_eq!(sent, packets);
                if let Some(ack) = write_turn {
                    assert_eq!(polls, ack);
                }
                trace.next();
            }
        }
    }
    assert_eq!(trace.next().unwrap().0, Success);
    assert!(trace.next().is_none());
}
