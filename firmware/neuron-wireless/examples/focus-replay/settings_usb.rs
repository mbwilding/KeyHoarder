use super::*;
use core::cell::RefCell;
use defy_core::focus::image::writer::Save;
use neuron_wireless::FocusReplay;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mode {
    Combined,
    Usb,
    Storage,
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
pub(super) fn run(writer: &mut Writer, pages: &mut [u8; image::SIZE], mode: Mode) {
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
    let mut sockets = pin!(bridge.run(Completion(&ONE), Completion(&TWO), || 1));
    let mut cx = Context::from_waker(Waker::noop());
    assert!(sockets.as_mut().poll(&mut cx).is_pending());
    let mut usb_turn = || {
        storage.borrow_mut().polled = false;
        assert!(
            transport
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        );
    };
    for _ in 0..6 {
        usb_turn();
    }
    assert!(traffic.initial_layer.get());
    static UPLOAD: [u8; 12 + 1780 * 3 + 1] = line(b"colormap.map", b" 15");
    let cases: [(&[u8], &[u8], usize); 4] = [
        (b"led.brightness 41\n", b"", 0),
        (b"led.brightness 42\n", b"macros.map\n", 4101),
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
        for _ in 0..512 {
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
}

fn arrivals() {
    inject();
    interrupt::TWISPI1.pend();
    interrupt::GPIOTE.pend();
}
