#![no_std]
#![no_main]
#[path = "focus-replay/memory.rs"]
mod memory;

#[path = "spis-replay/frames.rs"]
mod frames;
#[cfg(feature = "settings-replay")]
#[path = "focus-replay/settings.rs"]
mod settings;
#[cfg(feature = "settings-replay")]
#[path = "common/storage.rs"]
mod storage;
#[path = "spis-replay/usb.rs"]
mod usb;

#[path = "focus-replay/lens.rs"]
mod lens;
#[path = "focus-replay/lighting.rs"]
mod lighting;
#[path = "focus-replay/typing.rs"]
mod typing;
use core::{
    future::poll_fn,
    hint::black_box,
    panic::PanicInfo,
    pin::pin,
    sync::atomic::{AtomicBool, Ordering},
    task::{Context, Poll, Waker},
};
use dygma_neuron_wireless::{
    Events, Usb,
    bridge::{Bridge, Socket},
};
#[cfg(feature = "n2-reboot")]
use embassy_executor as _;
use embassy_nrf::interrupt::{self, InterruptExt, Priority};
use usb::{DriverMock, Traffic};

static ONE: AtomicBool = AtomicBool::new(false);
static TWO: AtomicBool = AtomicBool::new(false);

#[cortex_m_rt::interrupt]
fn TWISPI1() {
    ONE.store(true, Ordering::Relaxed);
}

#[cortex_m_rt::interrupt]
fn GPIOTE() {
    TWO.store(true, Ordering::Relaxed);
}

#[inline(never)]
fn begin() {
    black_box(1);
}
#[inline(never)]
fn inject() {
    black_box(2);
}
#[inline(never)]
fn armed_two() {
    black_box(83);
}
#[inline(never)]
fn volume_late() {
    black_box(84);
}
#[inline(never)]
fn armed() {
    black_box(3);
}
#[inline(never)]
fn packet() {
    black_box(4);
}
#[inline(never)]
fn finish() {
    black_box(5);
}
#[inline(never)]
fn housekeeping_done() {
    black_box(7);
}
#[inline(never)]
fn usb_poll() {
    black_box(8);
}
#[inline(never)]
fn scan_inject() {
    black_box(9);
}
#[inline(never)]
fn read_grant() {
    black_box(10);
}
#[inline(never)]
fn read_data() {
    black_box(11);
}
#[inline(never)]
fn other() {
    black_box(12);
}
#[inline(never)]
fn success() {
    black_box(6);
}

struct Completion(&'static AtomicBool);

impl Socket for Completion {
    async fn exchange(&mut self, tx: &[u8], rx: &mut [u8]) -> Option<usize> {
        black_box(tx);
        armed();
        poll_fn(|_| {
            if self.0.swap(false, Ordering::Relaxed) {
                rx[..2].fill(0xff);
                Poll::Ready(Some(2))
            } else {
                Poll::Pending
            }
        })
        .await
    }
}

#[path = "spis-replay/traffic.rs"]
mod traffic;
use traffic::{Power, line};

const COMBO_PREFIXES: bool = option_env!("DEFY_COMBO_PREFIXES").is_some();
const SUPERKEY_PHASES: bool = option_env!("DEFY_SUPERKEY_PHASES").is_some();

#[cortex_m_rt::entry]
fn main() -> ! {
    for irq in [interrupt::TWISPI1, interrupt::GPIOTE] {
        irq.set_priority(Priority::P6);
        // Both replay vectors only set their completion flag.
        unsafe { irq.enable() };
    }
    if option_env!("DEFY_SETTINGS_MEMORY").is_some() {
        memory::run();
    } else if cfg!(feature = "settings-replay") {
        #[cfg(feature = "settings-replay")]
        settings::run();
    } else if SUPERKEY_PHASES {
        typing::superkey_phases();
    } else {
        idle();
        if !COMBO_PREFIXES {
            typing::run();
            lighting::run();
            lens::run();
        }
    }
    success();
    cortex_m::peripheral::SCB::sys_reset()
}

#[inline(never)]
fn idle() {
    let events = Events::new();
    events.set_configured(true);
    let bridge = Bridge::new(&events);
    frames::connect(&bridge);
    let traffic = Traffic::default();
    let mut usb = Usb::new([0; 2], &events, &Power);
    let mut transport = pin!(usb.run(DriverMock {
        traffic: &traffic,
        next_in: 0
    }));
    let mut sockets = pin!(bridge.run(Completion(&ONE), Completion(&TWO), || 1));
    let mut cx = Context::from_waker(Waker::noop());
    for _ in 0..6 {
        assert!(sockets.as_mut().poll(&mut cx).is_pending());
        assert!(transport.as_mut().poll(&mut cx).is_pending());
    }
    assert!(traffic.initial_layer.get());
    assert_eq!(traffic.reports.get(), 4);
    let mut request = |input: &'static [u8], expected: usize, pause: bool| {
        traffic.input.set(input);
        traffic.pause.set(pause);
        traffic.output_len.set(0);
        traffic.replies.set(0);
        begin();
        for _ in 0..1024 {
            let before = traffic.replies.get();
            inject();
            interrupt::TWISPI1.pend();
            interrupt::GPIOTE.pend();
            assert!(transport.as_mut().poll(&mut cx).is_pending());
            assert!(sockets.as_mut().poll(&mut cx).is_pending());
            assert!(!ONE.load(Ordering::Relaxed) && !TWO.load(Ordering::Relaxed));
            if traffic.replies.get() != before {
                packet();
                assert_eq!(traffic.replies.get(), before + 1);
            }
            if traffic.replies.get() == expected / 64 + 1 {
                assert_eq!(traffic.output_len.get(), expected);
                assert!(traffic.input.get().is_empty() && !traffic.pause.get());
                finish();
                return;
            }
        }
        panic!();
    };
    if COMBO_PREFIXES {
        combo_prefixes(&mut request);
        return;
    }
    for pause in [false, true] {
        macro_rules! table {
            ($name:literal,$field:literal,$count:literal) => {{
                const NAME: &[u8] = $name.as_bytes();
                const SIZE: usize = $field.len() * $count;
                static WRITE: [u8; NAME.len() + SIZE + 1] = line(NAME, $field);
                request(&WRITE, 5, pause);
                request(concat!($name, "\n").as_bytes(), SIZE + 5, pause);
            }};
        }
        request(b"hardware.version\n", 19, pause);
        table!("macros.map", b" 255", 2048);
        table!("keymap.custom", b" 65535", 800);
        table!("colormap.map", b" 15", 1780);
        table!("superkeys.map", b" 65534", 774);
        static THEME: [u8; 10 + 534 * 4] = line(b"led.theme", b" 255");
        request(&THEME, 5, pause);
        // Legacy LED 175 reads black.
        request(b"led.theme\n", 177 * 12 + 6 + 5, pause);
        table!("combos.map", b" 0", 289);
        table!("palette", b" 255", 64);
    }
    const PREFIX: &[u8] = b"combos.map 32";
    const ROW: &[u8] = b" 10 11 12 13 14 15 0 1 4";
    const LEN: usize = ROW.len() * 32;
    static COMBOS: [u8; PREFIX.len() + LEN + 1] = line(PREFIX, ROW);
    for pause in [false, true] {
        request(&COMBOS, 5, pause);
        request(b"combos.map\n", 3 + LEN + 5, pause);
    }
}

fn combo_prefixes(request: &mut impl FnMut(&'static [u8], usize, bool)) {
    const HEAD: &[u8] = b"combos.map 32";
    const ROW: &[u8] = b" 0 1 2 3 4 5 0 1 6";
    const FIELDS: usize = 32 * 9;
    static LINES: [u8; (FIELDS + 1) * (HEAD.len() + 1 + FIELDS)] = {
        let mut bytes = [0; (FIELDS + 1) * (HEAD.len() + 1 + FIELDS)];
        let mut offset = 0;
        let mut count = 0;
        while count <= FIELDS {
            let mut i = 0;
            while i < HEAD.len() + count * 2 {
                bytes[offset] = if i < HEAD.len() {
                    HEAD[i]
                } else {
                    ROW[(i - HEAD.len()) % ROW.len()]
                };
                offset += 1;
                i += 1;
            }
            bytes[offset] = b'\n';
            offset += 1;
            count += 1;
        }
        bytes
    };
    for pause in [false, true] {
        let mut lines = &LINES[..];
        for count in 0..=FIELDS {
            let (line, rest) = lines.split_at(HEAD.len() + 1 + count * 2);
            request(line, 5, pause);
            lines = rest;
        }
        assert!(lines.is_empty());
    }
}

#[panic_handler]
fn panic(info: &PanicInfo<'_>) -> ! {
    if option_env!("DEFY_SETTINGS_MEMORY").is_some() {
        memory::print(format_args!("failed {info}"));
    }
    cortex_m::peripheral::SCB::sys_reset()
}
