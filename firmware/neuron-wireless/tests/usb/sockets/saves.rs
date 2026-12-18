use super::bursts::with_focus_turns;
use crate::{Event, address_and_configure, persistence, request, session_with};
use defy_core::focus::{
    Focus,
    image::{
        self,
        writer::{Completion, Failure, Input, Save, Step},
    },
};
use std::{
    cell::{Cell, RefCell},
    task::Context,
};

#[derive(Default)]
struct Clock {
    now: Cell<u32>,
    erases: Cell<usize>,
    programs: Cell<usize>,
    deadline: Cell<Option<u32>>,
    hold: Cell<Option<usize>>,
    pending: Cell<Option<u64>>,
    completion: Cell<Option<Completion>>,
    accepted: Cell<Option<bool>>,
    fault: Cell<Option<Failure>>,
}

struct Driver<'a> {
    clock: &'a Clock,
    save: &'a mut Save,
    pages: &'a mut [u8; image::SIZE],
    polled: bool,
}

impl Driver<'_> {
    fn step(&mut self, focus: Option<&mut Input<'_>>) -> bool {
        let now = self.clock.now.get();
        let step = match focus {
            Some(focus) => self.save.poll_input(focus, now, self.pages),
            None => match self.save.active() {
                Some(active) => active.poll(now, self.pages),
                None => return false,
            },
        };
        self.clock.deadline.set(None);
        let ticket = match step {
            Step::Wait(delay) => {
                self.clock.deadline.set(Some(now.wrapping_add(delay)));
                return false;
            }
            Step::Idle => return false,
            Step::Fault(reason) => {
                self.clock.fault.set(Some(reason));
                return false;
            }
            Step::Progress => return true,
            Step::Erase { ticket } => {
                self.clock.erases.update(|n| n + 1);
                self.pages.fill(255);
                ticket
            }
            Step::Program {
                ticket,
                offset,
                bytes,
            } => {
                self.clock.programs.update(|n| n + 1);
                self.pages[offset..offset + bytes.len()].copy_from_slice(bytes);
                ticket
            }
            step => panic!("unexpected writer step {step:?}"),
        };
        if self.clock.hold.get() == Some(self.clock.erases.get() + self.clock.programs.get()) {
            assert!(self.clock.pending.replace(Some(ticket)).is_none());
        } else {
            assert!(self.save.complete(now, ticket, Completion::Success));
        }
        true
    }
}

fn live(clock: &Clock, test: impl FnOnce(&crate::Io, &mut dyn FnMut() -> bool)) -> Focus {
    let pages = live_pages(clock, test);
    assert_eq!(clock.fault.get(), None);
    image::restore(&pages).unwrap()
}

fn live_pages(
    clock: &Clock,
    test: impl FnOnce(&crate::Io, &mut dyn FnMut() -> bool),
) -> [u8; image::SIZE] {
    let (mut writer, mut pages) = persistence::start();
    let (focus, save) = writer.parts();
    let driver = RefCell::new(Driver {
        clock,
        save,
        pages: &mut pages,
        polled: false,
    });
    let mut saving = (focus, |input: &mut Input<'_>, cx: &mut Context<'_>| {
        let mut driver = driver.borrow_mut();
        let again = if driver.polled {
            driver.save.observe(input, clock.now.get())
        } else {
            driver.polled = true;
            driver.step(Some(input))
        };
        if again {
            cx.waker().wake_by_ref();
        }
    });
    with_focus_turns(Some(&mut saving), |io, _, turn| {
        test(io, &mut || {
            if let Some(result) = clock.completion.take() {
                let ticket = clock.pending.take().unwrap();
                let accepted = driver
                    .borrow_mut()
                    .save
                    .complete(clock.now.get(), ticket, result);
                clock.accepted.set(Some(accepted));
            }
            driver.borrow_mut().polled = false;
            let again = turn();
            let mut driver = driver.borrow_mut();
            (!driver.polled && driver.step(None)) || again
        });
    });
    pages
}

fn settle(turn: &mut dyn FnMut() -> bool) {
    assert!((0..512).any(|_| !turn()));
}

#[test]
fn edit_during_preparation_restarts_quiet_time_and_excludes_partial_uploads() {
    for finish in [false, true] {
        let clock = Clock::default();
        let mut boot = live(&clock, |io, turn| {
            request(io, &mut || settle(turn), "led.brightness 62\n");
            clock.now.set(1000);
            assert!(!turn());
            clock.now.set(1001);
            for _ in 0..35 {
                assert!(turn());
            }
            request(io, &mut || settle(turn), "led.brightness 94\n");
            io.send(1, b"macros.map 3 4");
            settle(turn);
            clock.now.set(2001);
            assert!(!turn());
            assert_eq!(clock.erases.get(), 0);
            clock.now.set(2002);
            settle(turn);
            assert_eq!(clock.erases.get(), 1);
            assert_eq!(clock.programs.get(), 33);
            assert_eq!(io.recv(0x82), None);
            if finish {
                io.send(1, b" 0\n");
                settle(turn);
                assert_eq!(io.recv(0x82).unwrap(), b"\r\n.\r\n");
            } else {
                io.event(Event::Reset);
                address_and_configure(io, &mut || settle(turn));
                assert_eq!(io.recv(0x82), None);
            }
            clock.now.set(3003);
            settle(turn);
            assert_eq!(clock.erases.get(), if finish { 2 } else { 1 });
        });
        session_with(Some(&mut boot), |io, _, poll| {
            assert_eq!(request(io, poll, "led.brightness\n"), b"94 ");
            let macros = request(io, poll, "macros.map\n");
            assert!(macros.starts_with(if finish { b"3 4 0 " } else { b"0 0 0 " }));
        });
    }
}

#[test]
fn blocked_ack_allows_two_saves_before_reset_and_discards_the_trailing_command() {
    let clock = Clock::default();
    let mut boot = live(&clock, |io, turn| {
        request(io, &mut || settle(turn), "led.brightness 62\n");
        clock.now.set(1001);
        assert!((0..160).any(|_| {
            assert!(turn());
            clock.erases.get() == 1
        }));
        io.limit_in(0x82, 0);
        io.send(1, b"led.brightness 94\nled.brightness 17\n");
        settle(turn);
        assert_eq!(io.recv(0x82), None);
        assert_eq!(clock.programs.get(), 33);
        clock.now.set(2001);
        assert!(!turn());
        assert_eq!(clock.erases.get(), 1);
        clock.now.set(2002);
        settle(turn);
        assert_eq!(clock.erases.get(), 2);
        assert_eq!(clock.programs.get(), 66);
        assert_eq!(io.recv(0x82), None);
        io.event(Event::Reset);
        io.limit_in(0x82, 16);
        address_and_configure(io, &mut || settle(turn));
        assert_eq!(io.recv(0x82), None);
        assert_eq!(
            request(io, &mut || settle(turn), "led.brightness\n"),
            b"94 "
        );
        clock.now.set(6000);
        assert!(!turn());
        clock.now.set(6001);
        settle(turn);
        assert_eq!(clock.erases.get(), 2);
        assert_eq!(clock.programs.get(), 66);
    });
    session_with(Some(&mut boot), |io, _, poll| {
        assert_eq!(request(io, poll, "led.brightness\n"), b"94 ");
    });
}

#[test]
fn completed_edit_saves_without_a_host_after_reset_suspend_or_vbus_loss() {
    for disruption in [Event::Reset, Event::Suspend, Event::PowerRemoved] {
        for blocked in [false, true] {
            let clock = Clock::default();
            let mut boot = live(&clock, |io, turn| {
                clock.now.set(50);
                if blocked {
                    io.limit_in(0x82, 0);
                    io.send(1, b"led.brightness 61\nled.brightness 45\n");
                } else {
                    request(io, &mut || settle(turn), "led.brightness 61\n");
                    io.send(1, b"led.brightness 45");
                }
                settle(turn);
                assert_eq!(clock.deadline.get(), Some(1051));
                clock.now.set(350);
                if matches!(disruption, Event::PowerRemoved) {
                    io.set_vbus(false);
                } else {
                    io.event(disruption);
                }
                settle(turn);
                let deadline = 1050;
                clock.now.set(deadline);
                assert!(!turn());
                assert_eq!(clock.erases.get(), 0);
                clock.now.set(deadline + 1);
                settle(turn);
                assert_eq!(clock.erases.get(), 1);
                assert_eq!(clock.programs.get(), 33);
                assert_eq!(io.recv(0x82), None);
                io.limit_in(0x82, 16);
                if matches!(disruption, Event::Suspend) {
                    io.event(Event::Resume);
                    settle(turn);
                    crate::released(io);
                } else {
                    if matches!(disruption, Event::PowerRemoved) {
                        io.set_vbus(true);
                        settle(turn);
                        io.event(Event::Reset);
                    }
                    address_and_configure(io, &mut || settle(turn));
                }
                assert_eq!(
                    request(io, &mut || settle(turn), "led.brightness\n"),
                    b"61 "
                );
            });
            session_with(Some(&mut boot), |io, _, poll| {
                assert_eq!(request(io, poll, "led.brightness\n"), b"61 ");
            });
        }
    }
}

#[test]
fn a_blocked_table_reply_borrows_the_parser_but_not_the_submitted_transfer() {
    let clock = Clock::default();
    let mut boot = live(&clock, |io, turn| {
        request(io, &mut || settle(turn), "led.brightness 62\n");
        clock.now.set(1001);
        assert!((0..160).any(|_| {
            assert!(turn());
            clock.erases.get() == 1
        }));
        io.limit_in(0x82, 0);
        io.send(1, b"keymap.custom\nled.brightness 17\n");
        settle(turn);
        assert_eq!(io.recv(0x82), None);
        assert_eq!(clock.programs.get(), 33);
        clock.now.set(5000);
        assert!(!turn());
        io.event(Event::Reset);
        io.limit_in(0x82, 16);
        address_and_configure(io, &mut || settle(turn));
        assert_eq!(io.recv(0x82), None);
        assert_eq!(
            request(io, &mut || settle(turn), "led.brightness\n"),
            b"62 "
        );
        assert_eq!(clock.erases.get(), 1);
    });
    session_with(Some(&mut boot), |io, _, poll| {
        assert_eq!(request(io, poll, "led.brightness\n"), b"62 ");
    });
}

#[test]
fn blocked_reads_allow_a_save_to_start_before_reset_or_resume() {
    for command in ["keymap.custom", "macros.map", "led.theme", "led.brightness"] {
        for reset in [false, true] {
            let clock = Clock::default();
            let mut boot = live(&clock, |io, turn| {
                request(io, &mut || settle(turn), "led.brightness 64\n");
                let query = format!("{command}\n");
                let mut expected = request(io, &mut || settle(turn), &query);
                expected.extend_from_slice(b"\r\n.\r\n");
                io.limit_in(0x82, 0);
                io.send(1, format!("{query}led.brightness 17\n").as_bytes());
                settle(turn);
                clock.now.set(1000);
                assert!(!turn());
                assert_eq!(clock.erases.get(), 0);
                clock.now.set(1001);
                settle(turn);
                assert_eq!(clock.erases.get(), 1);
                assert_eq!(clock.programs.get(), 33);
                assert_eq!(io.recv(0x82), None);
                if reset {
                    io.event(Event::Reset);
                    settle(turn);
                }
                io.limit_in(0x82, 256);
                if reset {
                    address_and_configure(io, &mut || settle(turn));
                    assert_eq!(io.recv(0x82), None);
                } else {
                    settle(turn);
                    expected.extend_from_slice(b"\r\n.\r\n");
                    let mut data = Vec::new();
                    while let Some(packet) = io.recv(0x82) {
                        data.extend_from_slice(&packet);
                    }
                    assert_eq!(data, expected);
                }
                let current = request(io, &mut || settle(turn), "led.brightness\n");
                assert_eq!(current, if reset { b"64 " } else { b"17 " });
            });
            session_with(Some(&mut boot), |io, _, poll| {
                assert_eq!(request(io, poll, "led.brightness\n"), b"64 ");
            });
        }
    }
}

#[test]
fn partial_table_reads_keep_the_original_reply_and_persist_the_edited_tables() {
    let keys = format!("keymap.custom {}\n", "4 5 6 7 ".repeat(200));
    let macros = format!("macros.map {}\n", "255 ".repeat(2048));
    let colours = format!("colormap.map {}\n", "15 ".repeat(1780));
    for query in ["keymap.custom\n", "macros.map\n", "colormap.map\n"] {
        let clock = Clock::default();
        let mut boot = live(&clock, |io, turn| {
            for command in [&keys, &macros, &colours] {
                assert!(request(io, &mut || settle(turn), command).is_empty());
            }
            let mut expected = request(io, &mut || settle(turn), query);
            expected.extend_from_slice(b"\r\n.\r\n");
            clock.now.set(1001);
            for _ in 0..35 {
                assert!(turn());
            }
            io.limit_in(0x82, 3);
            io.send(1, query.as_bytes());
            settle(turn);
            assert_eq!(clock.erases.get(), 1);
            assert_eq!(clock.programs.get(), 33);
            let mut data = Vec::new();
            while let Some(packet) = io.recv(0x82) {
                data.extend_from_slice(&packet);
            }
            assert_eq!(data, expected[..3 * 64]);
            io.limit_in(0x82, 256);
            settle(turn);
            while let Some(packet) = io.recv(0x82) {
                data.extend_from_slice(&packet);
            }
            assert_eq!(data, expected);
        });
        session_with(Some(&mut boot), |io, _, poll| {
            for command in [&keys, &macros, &colours] {
                let (name, values) = command.trim_end_matches('\n').split_once(' ').unwrap();
                assert_eq!(request(io, poll, &format!("{name}\n")), values.as_bytes());
            }
        });
    }
}

#[test]
fn blocked_rejection_of_a_binary_half_write_preserves_the_prior_edit() {
    let clock = Clock::default();
    let mut boot = live(&clock, |io, turn| {
        request(io, &mut || settle(turn), "led.brightness 55\n");
        io.limit_in(0x82, 0);
        let mut frame = b"upgrade.keyscanner.sendWrite ".to_vec();
        frame.extend_from_slice(&0u32.to_le_bytes());
        frame.extend_from_slice(&256u32.to_le_bytes());
        let start = frame.len();
        frame.extend_from_slice(b"\nled.brightness 99\n");
        frame.resize(start + 256 + 4, 0);
        for packet in frame.chunks(64) {
            io.send(1, packet);
            settle(turn);
        }
        clock.now.set(1001);
        settle(turn);
        assert_eq!(clock.erases.get(), 1);
        assert_eq!(clock.programs.get(), 33);
        assert_eq!(io.recv(0x82), None);
        io.limit_in(0x82, 1);
        settle(turn);
        assert_eq!(io.recv(0x82).unwrap(), b"false \r\n.\r\n");
        assert_eq!(
            request(io, &mut || settle(turn), "led.brightness\n"),
            b"55 "
        );
    });
    session_with(Some(&mut boot), |io, _, poll| {
        assert_eq!(request(io, poll, "led.brightness\n"), b"55 ");
    });
}

#[test]
fn delayed_callbacks_and_retries_preserve_a_second_edit_with_blocked_ack() {
    for ticket in 1..=34 {
        for result in [Completion::Success, Completion::Failed] {
            let clock = Clock::default();
            clock.hold.set(Some(ticket));
            let start = u32::MAX - 1200;
            let at = |elapsed: u32| start.wrapping_add(elapsed);
            let mut boot = live(&clock, |io, turn| {
                clock.now.set(start);
                request(io, &mut || settle(turn), "led.brightness 41\n");
                assert_eq!(clock.deadline.get(), Some(at(1001)));
                clock.now.set(at(1001));
                settle(turn);
                assert_eq!(clock.pending.get(), Some(ticket as u64));
                assert_eq!(clock.deadline.get(), Some(at(1501)));
                clock.now.set(at(1150));
                io.limit_in(0x82, 0);
                io.send(1, b"led.brightness 84\nled.brightness 99\n");
                settle(turn);
                assert_eq!(clock.deadline.get(), Some(at(1501)));
                clock.now.set(at(1500));
                clock.completion.set(Some(result));
                settle(turn);
                assert_eq!(clock.accepted.get(), Some(true));
                if result == Completion::Failed {
                    assert_eq!(clock.deadline.get(), Some(at(1550)));
                    clock.now.set(at(1549));
                    assert!(!turn());
                    assert_eq!(clock.erases.get(), 1);
                    clock.now.set(at(1550));
                    settle(turn);
                }
                assert_eq!(clock.deadline.get(), Some(at(2151)));
                clock.now.set(at(2151));
                settle(turn);
                assert_eq!(clock.deadline.get(), None);
                assert_eq!(
                    clock.erases.get(),
                    if result == Completion::Failed { 3 } else { 2 }
                );
                assert_eq!(io.recv(0x82), None);
            });
            session_with(Some(&mut boot), |io, _, poll| {
                assert_eq!(request(io, poll, "led.brightness\n"), b"84 ");
            });
        }
    }
}

#[test]
fn lost_callbacks_latch_a_fault_without_freezing_focus_or_reissuing_writes() {
    for ticket in 1..=34 {
        let clock = Clock::default();
        clock.hold.set(Some(ticket));
        let pages = live_pages(&clock, |io, turn| {
            request(io, &mut || settle(turn), "led.brightness 41\n");
            clock.now.set(1001);
            settle(turn);
            assert_eq!(clock.pending.get(), Some(ticket as u64));
            io.limit_in(0x82, 0);
            io.send(1, b"colormap.map\n");
            settle(turn);
            clock.now.set(1501);
            settle(turn);
            assert_eq!(clock.fault.get(), Some(Failure::Timeout));
            assert_eq!(clock.deadline.get(), None);
            clock.completion.set(Some(Completion::Success));
            settle(turn);
            assert_eq!(clock.accepted.get(), Some(false));
            io.event(Event::Reset);
            settle(turn);
            io.limit_in(0x82, 4);
            address_and_configure(io, &mut || settle(turn));
            request(io, &mut || settle(turn), "led.brightness 84\n");
            clock.now.set(5000);
            assert!(!turn());
            assert_eq!(
                request(io, &mut || settle(turn), "led.brightness\n"),
                b"84 "
            );
            assert_eq!(clock.erases.get(), 1);
            assert_eq!(clock.programs.get(), ticket - 1);
        });
        assert_eq!(image::restore(&pages).is_ok(), ticket == 34);
    }
}
