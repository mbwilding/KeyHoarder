use super::*;

#[derive(Default)]
struct SerialQueue {
    callbacks: std::collections::VecDeque<(usize, u32)>,
    now: u32,
    timed_out: usize,
}

impl SerialQueue {
    fn submit(&mut self, id: usize) {
        self.callbacks.push_back((id, self.now + 5000));
    }

    fn timeout(&mut self) {
        self.now = self.callbacks.back().unwrap().1;
        self.timed_out += 1;
    }

    fn reply(&mut self) -> Option<usize> {
        let (id, deadline) = self.callbacks.pop_front().unwrap();
        (self.now < deadline).then_some(id)
    }
}

#[test]
fn bazecor_timeout_keeps_the_callback_until_a_complete_reply_arrives() {
    let lines = profile();
    let initial = *Journal::factory().selected();
    let expected = replay_over(initial, &lines, 0, 1001);
    for lost in 0..lines.len() {
        for reset in [false, true] {
            let mut journal = Journal::new(initial).unwrap();
            let mut client = SerialQueue::default();
            live(&mut journal, |io, clock, turn| {
                for (index, line) in lines
                    .iter()
                    .map(String::as_str)
                    .chain(["led.mode 0\n", "settings.crc\n"])
                    .enumerate()
                {
                    client.submit(index);
                    if index == lost {
                        io.limit_in(0x82, 0);
                        for packet in line.as_bytes().chunks(64) {
                            io.send(1, packet);
                            settle(turn);
                        }
                        client.timeout();
                        clock.now.set(client.now);
                        settle(turn);
                        assert_eq!(io.recv(0x82), None);
                        if reset {
                            io.event(Event::Reset);
                            settle(turn);
                            io.limit_in(0x82, usize::MAX);
                            crate::mount(io, &mut || settle(turn));
                            crate::release_reports(io);
                            if let Some(lens) = io.recv(0x83) {
                                assert_eq!(&lens[..4], &[5, 0xaa, 2, 3]);
                            }
                            assert_eq!(io.recv(0x83), None);
                            assert_eq!(io.recv(0x82), None);
                        }
                        continue;
                    }
                    if !reset && index == lost + 1 {
                        io.limit_in(0x82, usize::MAX);
                        settle(turn);
                        let late: Vec<_> = std::iter::from_fn(|| io.recv(0x82)).flatten().collect();
                        assert_eq!(late, b"\r\n.\r\n");
                        assert_eq!(client.reply(), None);
                    }
                    let body = request(io, &mut || settle(turn), line);
                    if index == lines.len() + 1 {
                        assert_eq!(body, b"7418/7418");
                    } else {
                        assert!(body.is_empty());
                    }
                    if reset && index > lost {
                        assert_eq!(client.reply(), None);
                        client.timeout();
                        clock.now.set(client.now);
                        settle(turn);
                    } else {
                        assert_eq!(client.reply(), Some(index));
                    }
                }
                assert_eq!(
                    client.timed_out,
                    if reset { lines.len() + 2 - lost } else { 1 }
                );
                assert_eq!(client.callbacks.len(), usize::from(reset));
                clock.now.set(client.now + 1001);
                settle(turn);
                assert!(clock.idle.get());
                let mut fresh = SerialQueue::default();
                fresh.submit(0);
                let help = request(io, &mut || settle(turn), "help\n");
                assert!(
                    help.split(|&b| b == b'\n')
                        .any(|line| line.trim_ascii() == b"keymap.custom")
                );
                assert_eq!(fresh.reply(), Some(0));
            });
            assert!(
                journal.selected() == expected.selected(),
                "lost {lost}, reset {reset}"
            );
        }
    }
}

#[test]
fn overlapping_queries_can_deliver_battery_data_to_a_backup_callback() {
    let mut journal = replay(&profile(), 0, 1001);
    live_input(&mut journal, |io, _, halves, _, turn| {
        use defy_core::wired::{BATTERY_LEVEL, Port};
        let port = Port::Two;
        let half = &halves[port.index()];
        half.request.set(Some(vec![2, 1]));
        turn();
        assert_eq!(*half.armed.borrow(), [2, 0x80]);
        half.request
            .set(Some(crate::typing::frame(port, BATTERY_LEVEL, &[&[63]])));
        settle(turn);
        let battery = "wireless.battery.left.level\n";
        let level = request(io, &mut || settle(turn), battery);
        assert_eq!(level, b"63 ");
        let mut wrong = 0;
        for name in image::backup_commands() {
            let query = format!("{name}\n");
            let value = request(io, &mut || settle(turn), &query);
            for battery_first in [true, false] {
                for missing in [true, false] {
                    let mut client = SerialQueue::default();
                    if missing {
                        client.submit(0);
                        client.timeout();
                    }
                    let (lines, first, second) = if battery_first {
                        (format!("{battery}{query}"), &level, &value)
                    } else {
                        (format!("{query}{battery}"), &value, &level)
                    };
                    client.submit(1);
                    client.submit(2);
                    io.limit_in(0x82, 0);
                    io.send(1, lines.as_bytes());
                    settle(turn);
                    io.limit_in(0x82, usize::MAX);
                    settle(turn);
                    let replies: Vec<_> = std::iter::from_fn(|| io.recv(0x82)).flatten().collect();
                    let end = b"\r\n.\r\n";
                    assert!(replies == [first.as_slice(), end, second.as_slice(), end].concat());
                    let first_id = client.reply();
                    let second_id = client.reply();
                    if missing {
                        assert_eq!((first_id, second_id), (None, Some(1)));
                        let cached = &replies[first.len() + end.len()..replies.len() - end.len()];
                        if !battery_first && cached.trim_ascii() != value.trim_ascii() {
                            wrong += 1;
                        }
                        client.timeout();
                        assert_eq!(client.callbacks.len(), 1);
                    } else {
                        assert_eq!((first_id, second_id), (Some(1), Some(2)));
                        assert!(client.callbacks.is_empty());
                    }
                }
            }
        }
        assert_eq!(wrong, 43);
    });
}
