#[path = "settings_usb.rs"]
mod live;
use super::*;
use defy_core::focus::{
    Focus,
    image::{
        self,
        writer::{Completion as ResultEvent, Step, Writer},
    },
};

#[inline(never)]
pub(super) fn setup(pages: &mut [u8; image::SIZE]) {
    image::save(&mut Focus::default(), pages).unwrap();
}

fn edit(focus: &mut Focus, command: &[u8]) {
    for &byte in command {
        let _ = focus.push(byte);
    }
}

pub(super) fn run() {
    if option_env!("DEFY_SETTINGS_USB").is_some() {
        let mut audit = live::Audit::default();
        for mode in [live::Mode::Combined, live::Mode::Usb, live::Mode::Storage] {
            session(Some((mode, &mut audit)));
        }
        if live::COMPARE_STALL {
            session(Some((live::Mode::Unblocked, &mut audit)));
        }
    } else {
        session(None);
    }
}

#[inline(never)]
fn session(mode: Option<(live::Mode, &mut live::Audit)>) {
    let mut pages = [0xff; image::SIZE];
    setup(&mut pages);
    let mut session = Writer::open(&pages);
    if let Some((mode, audit)) = mode {
        live::run(session.as_mut().unwrap(), &mut pages, mode, audit);
    } else {
        replay(session.as_mut().unwrap(), &mut pages);
    }
}

#[inline(never)]
fn replay(writer: &mut Writer, pages: &mut [u8; image::SIZE]) {
    let events = Events::new();
    events.set_configured(true);
    let bridge = Bridge::new(&events);
    frames::connect(&bridge);
    let mut sockets = pin!(bridge.run(Completion(&ONE), Completion(&TWO), || 1));
    let mut cx = Context::from_waker(Waker::noop());
    assert!(sockets.as_mut().poll(&mut cx).is_pending());
    static KEYS: [u8; 13 + 6 * 800 + 1] = line(b"keymap.custom", b" 53980");
    const ROLE: &[u8] = b" 5 224 1 1 1 1";
    static DENSE: [u8; 13 + ROLE.len() * 70 + 1] = line(b"superkeys.map", ROLE);
    for case in 0..5 {
        match case {
            0 => (),
            1 => edit(&mut writer.focus, b"led.brightness 255\n"),
            2 => edit(&mut writer.focus, b"led.brightness 42\n"),
            3 => {
                edit(&mut writer.focus, &KEYS);
                edit(&mut writer.focus, b"superkeys.map 4 224 1 1 1 1\n");
            }
            _ => edit(&mut writer.focus, &DENSE),
        }
        writer.request_reset();
        let mut writes = 0;
        begin();
        for now in 0..512 {
            inject();
            interrupt::TWISPI1.pend();
            interrupt::GPIOTE.pend();
            let step = writer.poll(now, black_box(pages));
            assert!(sockets.as_mut().poll(&mut cx).is_pending());
            assert!(!ONE.load(Ordering::Relaxed) && !TWO.load(Ordering::Relaxed));
            let ticket = match step {
                Step::Progress => continue,
                Step::ResetReady => break,
                Step::Erase { ticket } => {
                    pages.fill(0xff);
                    ticket
                }
                Step::Program {
                    ticket,
                    offset,
                    bytes,
                } => {
                    pages[offset..offset + bytes.len()].copy_from_slice(bytes);
                    writes += 1;
                    ticket
                }
                _ => panic!(),
            };
            assert!(writer.complete(now, ticket, ResultEvent::Success));
        }
        finish();
        assert_eq!(writer.poll(512, pages), Step::ResetReady);
        assert_eq!(writes, if case < 2 { 0 } else { 33 });
        if case == 3 {
            assert_eq!(&pages[1901..1905], &[0xc0, 0x15, 0xc0, 0x15]);
        }
    }
    assert_eq!(&pages[1901..1905], &[0xc0, 0x16, 0xc0, 0x16]);
}
