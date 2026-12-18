use super::{Marker, Marker::*};

#[derive(Default)]
pub(super) struct CopyTrace {
    first: Option<usize>,
    shim: usize,
}

impl CopyTrace {
    pub(super) fn observe(
        &mut self,
        index: usize,
        line: &[u8],
        name: &[u8],
        return_pc: u64,
    ) -> Option<usize> {
        if name == b"__aeabi_memcpy" {
            self.shim = index - *self.first.get_or_insert(index) + 1;
            return None;
        }
        let start = self.first?;
        if name.ends_with(b"3mem6memcpy") {
            return None;
        }
        self.first = None;
        let address = line.split(|&b| b == b'/').nth(1).expect("missing guest PC");
        let pc = u64::from_str_radix(std::str::from_utf8(address).unwrap(), 16)
            .expect("invalid guest PC");
        if pc != return_pc {
            return None;
        }
        assert_eq!(self.shim, 4, "check the memcpy shim and one-insn-per-tb=on");
        Some(index - start)
    }
}

fn packet_bytes(poll: usize) -> usize {
    const UPLOAD: usize = b"superkeys.map".len() + 774 * b" 65534".len() + 1;
    if poll.is_multiple_of(2) {
        return 0;
    }
    UPLOAD.saturating_sub((poll / 2) * 64).min(64)
}

pub(super) enum Mode {
    Normal,
    Receive,
    Dma { polls: usize, reverse: bool },
}

fn dma_window(
    trace: &mut impl Iterator<Item = (Marker, usize)>,
    polls: usize,
    reverse: bool,
) -> [usize; 3] {
    let mut irq = [0; 2];
    assert_eq!(trace.next().unwrap().0, Usb);
    for poll in 1..=polls {
        assert_eq!(trace.next().unwrap().0, DmaPoll);
        if matches!(poll, 1 | 5) {
            let socket = usize::from((poll == 5) ^ reverse);
            let (m, i) = trace.next().unwrap();
            assert_eq!(m, [One, Two][socket]);
            irq[socket] = i;
        }
    }
    let (m, end) = trace.next().unwrap();
    assert_eq!(m, DmaDone);
    [irq[0], irq[1], end]
}

pub(super) fn analyse(events: Vec<(Marker, usize)>, mode: Mode) {
    let mut trace = events.into_iter().peekable();
    let mut read_delay = None;
    let extra = match mode {
        Mode::Normal => "",
        Mode::Receive => " bytes copy",
        Mode::Dma { .. } => " irq1_done irq2_done done_arm1 done_arm2",
    };
    println!("case delay poll turn spi macro hid socket1 socket2{extra}");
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
                    let window = if let Mode::Dma {
                        polls: wait,
                        reverse,
                    } = mode
                        && index == 2
                        && polls >= delay
                        && packet_bytes(polls + 1 - delay) != 0
                    {
                        Some(dma_window(&mut trace, wait, reverse))
                    } else {
                        for expected in [One, Two, Usb] {
                            assert_eq!(trace.next().unwrap().0, expected);
                        }
                        None
                    };
                    let copy = if let Some(&(Receive(n), _)) = trace.peek() {
                        trace.next();
                        n
                    } else {
                        0
                    };
                    let mut arm = || {
                        let (m, i) = trace.next().unwrap();
                        assert_eq!(m, Armed);
                        i - start
                    };
                    let one = arm();
                    let two = arm();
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
                    if index == 2 && polls <= delay {
                        assert_eq!(copy, 0, "unexpected CDC receive during delay");
                    }
                    if index == 2 && polls > delay {
                        let poll = polls - delay;
                        assert_eq!(edge, pattern[turn % 4], "case {case} turn {turn}");
                        assert!(hid, "missing HID report in case {case} turn {turn}");
                        let spi = if turn % 2 == 1 { "data" } else { "grant" };
                        let extra = if let Some([a, b, end]) = window {
                            format!(
                                " {} {} {} {}",
                                end - a,
                                end - b,
                                start + one - end,
                                start + two - end
                            )
                        } else if matches!(mode, Mode::Dma { .. }) {
                            " 0 0 0 0".to_owned()
                        } else if matches!(mode, Mode::Receive) {
                            let bytes = packet_bytes(poll);
                            assert_eq!(
                                copy > 0,
                                bytes > 0,
                                "case {case} delay {delay} poll {poll} receive mismatch"
                            );
                            format!(" {bytes} {copy}")
                        } else {
                            String::new()
                        };
                        println!(
                            "{case} {delay} {poll} {turn} {spi} {edge} {} {one} {two}{extra}",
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

#[cfg(test)]
mod tests {
    use super::*;

    fn delayed(first: Marker, second: Marker) -> impl Iterator<Item = (Marker, usize)> {
        [
            Usb, DmaPoll, first, DmaPoll, DmaPoll, DmaPoll, DmaPoll, second, DmaPoll, DmaPoll,
            DmaPoll, DmaDone, Armed, Armed,
        ]
        .into_iter()
        .zip(0..)
    }

    #[test]
    fn staggered_irq_times_follow_socket_identity() {
        for (reverse, first, second, expected) in
            [(false, One, Two, [2, 7, 11]), (true, Two, One, [7, 2, 11])]
        {
            let mut trace = delayed(first, second);
            assert_eq!(dma_window(&mut trace, 8, reverse), expected);
            assert_eq!(trace.collect::<Vec<_>>(), [(Armed, 12), (Armed, 13)]);
        }
    }

    #[test]
    #[should_panic]
    fn early_dma_completion_is_rejected() {
        dma_window(&mut delayed(One, Two), 64, false);
    }

    #[test]
    #[should_panic]
    fn premature_rearm_is_rejected() {
        dma_window(&mut delayed(One, Armed), 8, false);
    }

    #[test]
    fn superkey_receive_schedule() {
        let packets: Vec<_> = (1..=148).map(packet_bytes).collect();
        assert_eq!(packets.iter().sum::<usize>(), 4658);
        assert!(packets[..144].chunks_exact(2).all(|pair| pair == [64, 0]));
        assert_eq!(packets[144..], [50, 0, 0, 0]);
    }

    #[test]
    fn only_the_selected_copy_includes_the_shim_and_body() {
        let mut trace = CopyTrace::default();
        for (pc, expected) in [(0x120, None), (0x124, Some(6))] {
            for (i, symbol) in [
                b"__aeabi_memcpy".as_slice(),
                b"__aeabi_memcpy",
                b"__aeabi_memcpy",
                b"__aeabi_memcpy",
                b"3mem6memcpy",
                b"3mem6memcpy",
            ]
            .into_iter()
            .enumerate()
            {
                assert_eq!(trace.observe(i, b"", symbol, pc), None);
            }
            assert_eq!(
                trace.observe(6, b"Trace 0: [0/00000124/0]", b"caller", pc),
                expected
            );
            assert_eq!(trace.observe(7, b"", b"caller", pc), None);
        }
    }
}
