use super::*;
use core::cell::{Cell, RefCell};
use defy_core::focus::image::writer::Save;
use neuron_wireless::FocusReplay;

const TYPING: bool = option_env!("DEFY_SETTINGS_TYPING").is_some();
const AUDIT: bool = option_env!("DEFY_SETTINGS_AUDIT").is_some();
const STALL: bool = option_env!("DEFY_SETTINGS_HID_STALL").is_some();
const BLOCKED_TURNS: usize = 48;
pub(super) const COMPARE_STALL: bool = AUDIT && STALL;
const TAPS: usize = 140;

#[derive(Default)]
pub(super) struct Audit {
    keyboards: heapless::Vec<[u8; 30], 16>,
    turns: heapless::Vec<[u8; 4], 2048>,
    physical: heapless::Vec<u8, 320>,
    last: Option<u8>,
    cursor: usize,
}

impl Audit {
    fn keyboard_id(&mut self, bytes: [u8; 30], mode: Mode) -> u8 {
        self.keyboards
            .iter()
            .position(|data| *data == bytes)
            .unwrap_or_else(|| {
                assert!(mode == Mode::Combined);
                self.keyboards.push(bytes).unwrap();
                self.keyboards.len() - 1
            }) as u8
    }

    fn check(&mut self, mode: Mode, index: usize, traffic: &Traffic, previous: [usize; 3]) {
        let [hid, keyboard, cdc] = previous;
        let hid = traffic.reports.get() - hid;
        let keyboard = traffic.keyboard_reports.get() - keyboard;
        let cdc = traffic.replies.get() - cdc;
        assert!(hid <= 1 && keyboard <= hid && cdc <= 1);
        if COMPARE_STALL && keyboard != 0 && matches!(mode, Mode::Combined | Mode::Unblocked) {
            let mut keys = traffic.keyboard.get();
            keys[2 + 100 / 8] &= !(1 << (100 % 8));
            let id = self.keyboard_id(keys, mode);
            if Some(id) != self.last {
                if mode == Mode::Combined {
                    self.physical.push(id).unwrap();
                } else {
                    assert_eq!(self.physical[self.cursor], id);
                    self.cursor += 1;
                }
                self.last = Some(id);
            }
        }
        if mode == Mode::Unblocked {
            let length = u16::from_le_bytes(self.turns[index][2..].try_into().unwrap());
            assert_eq!(length as usize, traffic.output_len.get());
            assert_eq!(self.turns[index][1] as usize, cdc);
            return;
        }
        let report = if keyboard == 0 {
            hid as u8
        } else {
            2 + self.keyboard_id(traffic.keyboard.get(), mode)
        };
        let [lo, hi] = u16::try_from(traffic.output_len.get())
            .unwrap()
            .to_le_bytes();
        let sample = [report, cdc as u8, lo, hi];
        if mode == Mode::Combined {
            self.turns.push(sample).unwrap();
        } else {
            assert_eq!(self.turns[index], sample);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mode {
    Combined,
    Usb,
    Storage,
    Unblocked,
}

struct Storage<'a> {
    pages: &'a mut [u8; image::SIZE],
    save: &'a mut Save,
    now: u32,
    polled: bool,
    separate: bool,
    programs: usize,
    erase: Option<u64>,
}

impl Storage<'_> {
    fn step(&mut self, focus: Option<&mut Focus>) {
        if self.polled || (self.separate && focus.is_some() && self.save.active().is_some()) {
            return;
        }
        self.polled = true;
        let step = match focus {
            Some(focus) => self.save.poll(focus, self.now, self.pages),
            None => match self.save.active() {
                Some(active) => active.poll(self.now, self.pages),
                None => return,
            },
        };
        match step {
            Step::Idle | Step::Progress | Step::Wait(_) => (),
            Step::Erase { ticket } => self.erase = Some(ticket),
            Step::Program {
                ticket,
                offset,
                bytes,
            } => {
                self.pages[offset..offset + bytes.len()].copy_from_slice(bytes);
                self.programs += 1;
                assert!(self.save.complete(self.now, ticket, ResultEvent::Success));
            }
            _ => panic!(),
        }
    }
}

struct Session<'a, 'b> {
    focus: &'a mut Focus,
    storage: &'a RefCell<Storage<'b>>,
}

impl FocusReplay for Session<'_, '_> {
    fn focus(&mut self) -> &mut Focus {
        self.focus
    }
    fn poll_storage(&mut self, _: &mut Context<'_>) {
        self.storage.borrow_mut().step(Some(self.focus));
    }
}

#[inline(never)]
pub(super) fn run(
    writer: &mut Writer,
    pages: &mut [u8; image::SIZE],
    mode: Mode,
    audit: &mut Audit,
) {
    const { assert!(!STALL || TYPING) };
    let stall = STALL && mode != Mode::Unblocked;
    if COMPARE_STALL {
        audit.last = None;
    }
    let (focus, save) = writer.parts();
    let storage = RefCell::new(Storage {
        pages,
        save,
        now: 0,
        polled: false,
        separate: mode != Mode::Combined,
        programs: 0,
        erase: None,
    });
    let mut session = Session {
        focus,
        storage: &storage,
    };
    let events = Events::new();
    events.set_configured(true);
    let bridge = Bridge::new(&events);
    frames::connect(&bridge);
    let traffic = Traffic::default();
    let mut usb = Usb::new([0; 2], &events, &Power);
    usb.set_replay_focus(&mut session);
    let mut transport = pin!(usb.run_replay(DriverMock {
        traffic: &traffic,
        next_in: 0
    }));
    let matrices = [1, 2].map(|id| {
        [0, 0x0f, 0xff].map(|bits| frames::frame(id, defy_protocol::HAS_KEYS, &[bits; 5], 1))
    });
    let left = Cell::new(&[2, 1][..]);
    let right = Cell::new(&[2, 1][..]);
    let clock = Cell::new(0);
    let mut sockets = pin!(async {
        if TYPING {
            bridge
                .run(
                    typing::Half {
                        ready: &ONE,
                        frame: &left,
                    },
                    typing::Half {
                        ready: &TWO,
                        frame: &right,
                    },
                    || clock.get(),
                )
                .await
        } else {
            bridge.run(Completion(&ONE), Completion(&TWO), || 1).await
        }
    });
    let mut cx = Context::from_waker(Waker::noop());
    assert!(sockets.as_mut().poll(&mut cx).is_pending());
    let mut polls = 0;
    let mut usb_turn = || {
        let previous = [
            traffic.reports.get(),
            traffic.keyboard_reports.get(),
            traffic.replies.get(),
        ];
        storage.borrow_mut().polled = false;
        assert!(
            transport
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        );
        if AUDIT {
            audit.check(mode, polls, &traffic, previous);
            polls += 1;
        }
    };
    for _ in 0..6 {
        usb_turn();
    }
    assert!(traffic.initial_layer.get());
    if TYPING {
        static KEYS: [u8; typing::MAP_LEN] = typing::mapping();
        static MACRO: [u8; 11 + TAPS * 6] = line(b"macros.map", b" 8 100");
        for command in [
            &KEYS[..],
            b"keymap.onlyCustom 1\n",
            &MACRO,
            b"macros.trigger 0\n",
        ] {
            traffic.input.set(command);
            traffic.output_len.set(0);
            for _ in 0..160 {
                usb_turn();
                if traffic.output_len.get() == 5 {
                    break;
                }
            }
            assert_eq!(traffic.output_len.get(), 5);
        }
    }
    let mut turn = 0usize;
    static UPLOAD: [u8; 12 + 1780 * 3 + 1] = line(b"colormap.map", b" 15");
    let cases: [(&[u8], &[u8], usize); 4] = [
        (b"led.brightness 41\n", b"", 0),
        (
            b"led.brightness 42\n",
            b"macros.map\n",
            if TYPING { 4101 + 2 * TAPS } else { 4101 },
        ),
        (b"led.brightness 43\n", b"colormap.map\n", 3565),
        (b"led.brightness 44\n", &UPLOAD, 5),
    ];
    for (index, (edit, request, length)) in cases.into_iter().enumerate() {
        traffic.input.set(edit);
        traffic.output_len.set(0);
        for _ in 0..4 {
            usb_turn();
        }
        assert_eq!(traffic.output_len.get(), 5);
        storage.borrow_mut().now += 1001;
        for _ in 0..160 {
            usb_turn();
            if storage.borrow().erase.is_some() {
                break;
            }
        }
        {
            let mut state = storage.borrow_mut();
            let ticket = state.erase.take().unwrap();
            state.pages.fill(255);
            state.programs = 0;
            let now = state.now;
            assert!(state.save.complete(now, ticket, ResultEvent::Success));
        }
        traffic.input.set(request);
        traffic.output_len.set(0);
        begin();
        for poll in 0..512 {
            if stall && index == 3 {
                traffic
                    .blocked
                    .set((10..10 + BLOCKED_TURNS).contains(&poll));
            }
            if TYPING {
                let data = turn % 2 == 1;
                let mask = 1 + (turn / 4) % 2;
                for (frame, options) in [(&left, &matrices[0]), (&right, &matrices[1])] {
                    frame.set(if data { &options[mask][..34] } else { &[2, 1] });
                }
                if data {
                    clock.set(clock.get() + 1);
                    bridge.tick(clock.get(), [true; 2]);
                }
                turn += 1;
            }
            if mode != Mode::Storage {
                arrivals();
            }
            usb_turn();
            if mode != Mode::Combined {
                assert!(sockets.as_mut().poll(&mut cx).is_pending());
                assert!(!ONE.load(Ordering::Relaxed) && !TWO.load(Ordering::Relaxed));
            }
            if mode == Mode::Storage {
                arrivals();
            }
            storage.borrow_mut().step(None);
            assert!(sockets.as_mut().poll(&mut cx).is_pending());
            assert!(!ONE.load(Ordering::Relaxed) && !TWO.load(Ordering::Relaxed));
            let mut state = storage.borrow_mut();
            if state.save.active().is_none() && traffic.output_len.get() == length {
                break;
            }
        }
        finish();
        let mut state = storage.borrow_mut();
        assert!(state.save.active().is_none());
        assert_eq!(state.programs, 33);
        assert_eq!(state.pages[1896], 41 + index as u8);
        assert_eq!(state.pages[3565], 0);
        assert_eq!(traffic.output_len.get(), length);
        assert!(traffic.input.get().is_empty());
    }
    if TYPING {
        assert_eq!(
            traffic.blocked_polls.get(),
            if stall { BLOCKED_TURNS } else { 0 }
        );
        for _ in 0..if STALL { BLOCKED_TURNS + 4 } else { 4 } {
            usb_turn();
        }
        assert_eq!(turn, 557);
        let edges = if stall { 235 } else { turn / 2 };
        assert_eq!(traffic.tap_edges.get(), edges);
        assert_eq!(traffic.reports.get(), 4 + edges + 2 * ((turn + 2) / 4));
        let end = (2 * TAPS + if STALL { BLOCKED_TURNS } else { 0 }) as u32;
        for now in clock.get() + 1..=end {
            bridge.tick(now, [true; 2]);
            usb_turn();
        }
        for (port, frames) in [defy_core::wired::Port::One, defy_core::wired::Port::Two]
            .into_iter()
            .zip(&matrices)
        {
            bridge.transfer(port, end, &frames[0][..34]).unwrap();
        }
        for _ in 0..4 {
            usb_turn();
        }
        assert_eq!(traffic.tap_edges.get(), 2 * TAPS);
        assert!(!traffic.keys_down.get());
    }
    if AUDIT {
        assert_eq!(polls, audit.turns.len());
        if mode == Mode::Unblocked {
            assert_eq!(audit.cursor, audit.physical.len());
        }
    }
}

fn arrivals() {
    inject();
    interrupt::TWISPI1.pend();
    interrupt::GPIOTE.pend();
}
