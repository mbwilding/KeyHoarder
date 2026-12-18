use super::bursts::with_focus_turns;
use crate::{Event, address_and_configure, persistence, request, session_with};
use defy_core::focus::{
    Focus,
    image::{
        self,
        writer::{Completion, Save, Step},
    },
};
use neuron_wireless::FocusReplay;
use std::{
    cell::{Cell, RefCell},
    task::Context,
};

#[derive(Default)]
struct Clock {
    now: Cell<u32>,
    erases: Cell<usize>,
    programs: Cell<usize>,
}

struct Driver<'a> {
    clock: &'a Clock,
    save: &'a mut Save,
    pages: &'a mut [u8; image::SIZE],
    polled: bool,
}

impl Driver<'_> {
    fn step(&mut self, focus: Option<&mut Focus>) -> bool {
        let now = self.clock.now.get();
        let step = match focus {
            Some(focus) => self.save.poll(focus, now, self.pages),
            None => match self.save.active() {
                Some(active) => active.poll(now, self.pages),
                None => return false,
            },
        };
        let ticket = match step {
            Step::Wait(_) | Step::Idle => return false,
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
        assert!(self.save.complete(now, ticket, Completion::Success));
        true
    }
}

struct Saving<'a, 'b> {
    focus: &'a mut Focus,
    driver: &'a RefCell<Driver<'b>>,
}

impl FocusReplay for Saving<'_, '_> {
    fn focus(&mut self) -> &mut Focus {
        self.focus
    }

    fn poll_storage(&mut self, cx: &mut Context<'_>) {
        let mut driver = self.driver.borrow_mut();
        driver.polled = true;
        if driver.step(Some(self.focus)) {
            cx.waker().wake_by_ref();
        }
    }
}

fn live(clock: &Clock, test: impl FnOnce(&crate::Io, &mut dyn FnMut() -> bool)) -> Focus {
    let (mut writer, mut pages) = persistence::start();
    let (focus, save) = writer.parts();
    let driver = RefCell::new(Driver {
        clock,
        save,
        pages: &mut pages,
        polled: false,
    });
    let mut saving = Saving {
        focus,
        driver: &driver,
    };
    with_focus_turns(Some(&mut saving), |io, _, turn| {
        test(io, &mut || {
            driver.borrow_mut().polled = false;
            let again = turn();
            let mut driver = driver.borrow_mut();
            (!driver.polled && driver.step(None)) || again
        });
    });
    image::restore(&pages).unwrap()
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
