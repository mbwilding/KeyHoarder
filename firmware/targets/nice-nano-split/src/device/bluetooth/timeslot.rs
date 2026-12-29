use super::{Result, address, svc};
use core::sync::atomic::{AtomicU8, AtomicU32, Ordering, compiler_fence};
use embassy_nrf::{
    interrupt::{self, InterruptExt},
    pac::{self, radio::vals},
};

const SLOT_US: u32 = 5500;
static DURATION: AtomicU32 = AtomicU32::new(SLOT_US);
const WAIT: u8 = 0;
const TX: u8 = 1;
const RX: u8 = 2;
const RECEIVED: u8 = 3;
const MISSED: u8 = 4;

static STATE: AtomicU8 = AtomicU8::new(WAIT);
static mut PACKET: [u32; 33] = [0; 33];
static mut ACTION: [u32; 2] = [0; 2];

pub(super) fn open() -> Result<()> {
    svc::<0x48>(signal as *const () as u32, 0, 0, 0)
}

pub(super) fn request(poll: &[u8]) -> Result<()> {
    assert!(poll.len() <= 125);
    let duration = if poll.len() > 41 { 8000 } else { SLOT_US };
    DURATION.store(duration, Ordering::Release);
    let buffer = (&raw mut PACKET).cast::<u8>();
    unsafe {
        buffer.write(poll.len() as u8 + 2);
        buffer
            .add(1)
            .copy_from_nonoverlapping(poll.as_ptr(), poll.len());
    }
    STATE.store(WAIT, Ordering::Release);
    let earliest = [0u32, 0x100, duration, 30000];
    svc::<0x4a>(address(&earliest), 0, 0, 0)
}

pub(super) fn finished(event: u32) -> bool {
    matches!(event, 4 | 5)
        || (event == 7 && matches!(STATE.load(Ordering::Acquire), RECEIVED | MISSED))
}

pub(super) fn reply() -> Option<heapless::Vec<u8, 55>> {
    if STATE.load(Ordering::Acquire) != RECEIVED {
        return None;
    }
    let buffer = (&raw const PACKET).cast::<u8>();
    unsafe {
        let len = usize::from(buffer.read().checked_sub(2)?);
        if len > 55 {
            return None;
        }
        heapless::Vec::from_slice(core::slice::from_raw_parts(buffer.add(1), len)).ok()
    }
}

// S140 grants RADIO and the 1 MHz TIMER0 only inside the timeslot.
extern "C" fn signal(kind: u8) -> *mut [u32; 2] {
    let r = pac::RADIO;
    let timer = pac::TIMER0;
    let action = &raw mut ACTION;
    unsafe {
        action.write([0; 2]);
    }
    match kind {
        0 => {
            timer.events_compare(0).write_value(0);
            timer
                .cc(0)
                .write_value(DURATION.load(Ordering::Acquire) - 300);
            timer.intenset().write(|w| w.set_compare(0, true));
            r.power().write(|w| w.set_power(false));
            r.power().write(|w| w.set_power(true));
            r.mode()
                .write(|w| w.set_mode(vals::Mode::Ieee802154250kbit));
            r.crccnf().write(|w| {
                w.set_len(vals::Len::Two);
                w.set_skipaddr(vals::Skipaddr::Ieee802154);
            });
            r.crcpoly().write(|w| w.set_crcpoly(0x11021));
            r.crcinit().write(|w| w.set_crcinit(0));
            r.pcnf0().write(|w| {
                w.set_lflen(8);
                w.set_plen(vals::Plen::_32bitZero);
                w.set_crcinc(vals::Crcinc::Include);
            });
            r.pcnf1().write(|w| w.set_maxlen(127));
            r.frequency().write(|w| w.set_frequency(75));
            r.sfd().write(|w| w.set_sfd(0x63));
            r.packetptr().write_value((&raw mut PACKET) as u32);
            r.shorts().write(|w| {
                w.set_txready_start(true);
                w.set_rxready_start(true);
                w.set_phyend_disable(true);
            });
            r.events_disabled().write_value(0);
            r.intenset().write(|w| w.set_disabled(true));
            interrupt::RADIO.unpend();
            interrupt::TIMER0.unpend();
            unsafe {
                interrupt::RADIO.enable();
                interrupt::TIMER0.enable();
            }
            STATE.store(TX, Ordering::Release);
            compiler_fence(Ordering::SeqCst);
            r.tasks_txen().write_value(1);
            return action;
        }
        2 if r.events_disabled().read() != 0 => {
            r.events_disabled().write_value(0);
            if STATE.load(Ordering::Acquire) == TX && timer.events_compare(0).read() == 0 {
                STATE.store(RX, Ordering::Release);
                r.tasks_rxen().write_value(1);
                return action;
            }
            compiler_fence(Ordering::SeqCst);
            let ok = STATE.load(Ordering::Acquire) == RX
                && r.crcstatus().read().crcstatus() == vals::Crcstatus::CrcOk;
            STATE.store(if ok { RECEIVED } else { MISSED }, Ordering::Release);
        }
        2 => return action,
        _ => {
            r.shorts().write(|_| {});
            r.tasks_disable().write_value(1);
            STATE.store(MISSED, Ordering::Release);
        }
    }
    r.intenclr().write(|w| w.set_disabled(true));
    timer.intenclr().write(|w| w.set_compare(0, true));
    timer.events_compare(0).write_value(0);
    interrupt::RADIO.disable();
    interrupt::TIMER0.disable();
    r.power().write(|w| w.set_power(false));
    r.power().write(|w| w.set_power(true));
    interrupt::RADIO.unpend();
    interrupt::TIMER0.unpend();
    unsafe {
        action.write([2, 0]);
    }
    action
}
