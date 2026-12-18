use super::bursts::with_focus_turns;
use crate::{Event, address_and_configure, persistence, request, session_with};
use defy_core::focus::{
    Focus,
    image::{
        self,
        writer::{Completion, Step, Writer},
    },
};
use neuron_wireless::FocusReplay;
use std::{cell::Cell, task::Context};

#[derive(Default)]
struct Clock {
    now: Cell<u32>,
    erases: Cell<usize>,
    programs: Cell<usize>,
}

struct Saving<'a> {
    clock: &'a Clock,
    writer: Writer,
    pages: [u8; image::SIZE],
}

impl<'a> Saving<'a> {
    fn new(clock: &'a Clock) -> Self {
        let (writer, pages) = persistence::start();
        Self {
            clock,
            writer,
            pages,
        }
    }
}

impl FocusReplay for Saving<'_> {
    fn focus(&mut self) -> &mut Focus {
        &mut self.writer.focus
    }

    fn poll_storage(&mut self, cx: &mut Context<'_>) {
        let now = self.clock.now.get();
        let ticket = match self.writer.poll(now, &self.pages) {
            Step::Wait(_) | Step::Idle => return,
            Step::Progress => None,
            Step::Erase { ticket } => {
                self.clock.erases.update(|n| n + 1);
                self.pages.fill(255);
                Some(ticket)
            }
            Step::Program {
                ticket,
                offset,
                bytes,
            } => {
                self.clock.programs.update(|n| n + 1);
                self.pages[offset..offset + bytes.len()].copy_from_slice(bytes);
                Some(ticket)
            }
            step => panic!("unexpected writer step {step:?}"),
        };
        if let Some(ticket) = ticket {
            assert!(self.writer.complete(now, ticket, Completion::Success));
        }
        cx.waker().wake_by_ref();
    }
}

fn settle(turn: &mut dyn FnMut() -> bool) {
    assert!((0..512).any(|_| !turn()));
}

#[test]
fn edit_during_preparation_restarts_quiet_time_and_excludes_partial_uploads() {
    for finish in [false, true] {
        let clock = Clock::default();
        let mut saving = Saving::new(&clock);
        with_focus_turns(Some(&mut saving), |io, _, turn| {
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
        let mut boot = image::restore(&saving.pages).unwrap();
        session_with(Some(&mut boot), |io, _, poll| {
            assert_eq!(request(io, poll, "led.brightness\n"), b"94 ");
            let macros = request(io, poll, "macros.map\n");
            assert!(macros.starts_with(if finish { b"3 4 0 " } else { b"0 0 0 " }));
        });
    }
}
