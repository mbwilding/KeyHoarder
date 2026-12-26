#[cfg(not(feature = "rf-typing-trial"))]
mod s140;

#[cfg(not(feature = "rf-typing-trial"))]
use core::sync::atomic::Ordering;
use core::{arch::asm, mem::MaybeUninit, ptr};
use cortex_m::{
    peripheral::SCB,
    register::{basepri, primask},
};
pub use dygma_device::defy::trial::Mail;
use dygma_device::{
    crc32,
    defy::trial::{Mode, Report, Stage},
};
use dygma_neuron_wireless::{rf_host::NeuronHost, rf_resources::Reservation};
use dygma_protocol::Side;
#[cfg(not(feature = "rf-typing-trial"))]
use dygma_protocol::rf::Radio;
use dygma_rf_gateway::{Api, StartError};
use embassy_nrf::{
    Peripherals,
    interrupt::{self, InterruptExt, Priority},
    pac,
};
#[cfg(not(feature = "rf-typing-trial"))]
use embassy_time::Instant;
#[cfg(all(feature = "first-save", not(feature = "rf-typing-trial")))]
use embassy_time::with_timeout;

type Failure = (Stage, u32, u32);
type Trial = Result<u32, Failure>;

#[unsafe(link_section = ".uninit.radio_trial")]
#[unsafe(export_name = "RADIO_MAILBOX")]
static mut MAILBOX: MaybeUninit<[u32; 6]> = MaybeUninit::uninit();

#[cfg(not(feature = "rf-typing-trial"))]
pub fn abort_pair(result: u32, detail: u32) {
    if s140::PAIRING.load(Ordering::Acquire) {
        restart(Mail::Result(Report {
            mode: if s140::DEVICES.load(Ordering::Acquire) {
                Mode::Devices
            } else {
                Mode::Pair
            },
            stage: Stage::FAULT,
            result,
            detail,
        }));
    }
}

#[cortex_m_rt::exception]
unsafe fn HardFault(frame: &cortex_m_rt::ExceptionFrame) -> ! {
    #[cfg(not(feature = "rf-typing-trial"))]
    abort_pair(0xffff_ff02, frame.pc());
    #[cfg(feature = "rf-typing-trial")]
    restart(Mail::Result(Report {
        mode: Mode::Rf,
        stage: Stage::FAULT,
        result: 0xffff_ff02,
        detail: frame.pc(),
    }));
    #[cfg(not(feature = "rf-typing-trial"))]
    loop {
        cortex_m::asm::wfe();
    }
}

fn store(mail: Mail) {
    let at = (&raw mut MAILBOX).cast::<u32>();
    let words = mail.encode();
    unsafe {
        at.write_volatile(0);
        for (i, word) in words.iter().enumerate().skip(1) {
            at.add(i).write_volatile(*word);
        }
        at.write_volatile(words[0]);
    }
    cortex_m::asm::dsb();
}

pub fn take() -> Option<Mail> {
    let at = (&raw mut MAILBOX).cast::<u32>();
    // On a cold boot these words have no Rust initialisation.
    let words = core::array::from_fn(|i| unsafe {
        let value: u32;
        asm!("ldr {}, [{}]", out(reg) value, in(reg) at.add(i), options(nostack, preserves_flags));
        value
    });
    unsafe { at.write_volatile(0) };
    cortex_m::asm::dsb();
    Mail::decode(words)
}

pub fn restart(mail: Mail) -> ! {
    store(mail);
    SCB::sys_reset()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn RTC2() {
    SCB::sys_reset()
}

fn timeout_report(mode: Mode, detail: u32) {
    store(Mail::Result(Report {
        mode,
        stage: Stage::TIMEOUT,
        result: 1,
        detail,
    }));
}

#[cfg(all(feature = "first-save", not(feature = "rf-typing-trial")))]
#[cfg(feature = "ble-config")]
fn bonds_writable(at: u32, len: usize) -> bool {
    dygma_neuron_wireless::bluetooth_settings::peers_permitted(at, len)
}

#[cfg(all(feature = "first-save", not(feature = "rf-typing-trial")))]
#[cfg(feature = "ble-config")]
async fn settle() {
    embassy_time::Timer::after_secs(2).await;
}

fn deadline(mode: Mode) {
    timeout_report(mode, 0);
    let timer = pac::RTC2;
    timer.tasks_stop().write_value(1);
    timer.tasks_clear().write_value(1);
    timer.prescaler().write(|w| w.0 = 0);
    timer.events_compare(0).write_value(0);
    let seconds = mode.deadline();
    timer.cc(0).write(|w| w.set_compare(seconds * 32768));
    timer.intenset().write(|w| w.set_compare(0, true));
    interrupt::RTC2.set_priority(if mode.typing() {
        Priority::P2
    } else {
        Priority::P6
    });
    interrupt::RTC2.unpend();
    unsafe { interrupt::RTC2.enable() };
    timer.tasks_start().write_value(1);
}

pub async fn run(
    mode: Mode,
    p: Peripherals,
    #[cfg(all(
        feature = "ble-config",
        feature = "first-save",
        not(feature = "rf-typing-trial"),
        feature = "radio-trial"
    ))]
    events: &mut dygma_neuron_wireless::Events,
    #[cfg(feature = "rf-typing-trial")] events: &dygma_neuron_wireless::Events,
) -> ! {
    #[cfg(not(feature = "rf-typing-trial"))]
    {
        s140::DEVICES.store(
            matches!(mode, Mode::Devices | Mode::Bluetooth),
            Ordering::Release,
        );
        s140::CONTINUOUS.store(mode == Mode::Bluetooth, Ordering::Release);
        s140::PAIRING.store(mode.typing(), Ordering::Release);
    }
    let outcome = match preflight(
        #[cfg(feature = "dock-runtime")]
        true,
    ) {
        Err(e) => Err(e),
        Ok(mut api) => {
            deadline(mode);
            match mode {
                Mode::Rf => {
                    rf(
                        p,
                        &mut api,
                        #[cfg(feature = "rf-typing-trial")]
                        events,
                    )
                    .await
                }
                #[cfg(feature = "rf-typing-trial")]
                _ => Err((Stage::START, 10, 0)),
                #[cfg(not(feature = "rf-typing-trial"))]
                Mode::Ble => s140::test(p),
                #[cfg(not(feature = "rf-typing-trial"))]
                Mode::Pair | Mode::Devices | Mode::Bluetooth => {
                    pair(
                        p,
                        mode,
                        #[cfg(all(
                            feature = "ble-config",
                            feature = "first-save",
                            not(feature = "rf-typing-trial"),
                            feature = "radio-trial"
                        ))]
                        events,
                    )
                    .await
                }
            }
        }
    };
    let (stage, result, detail) = match outcome {
        Ok(detail) => (Stage::COMPLETE, 0, detail),
        Err(error) => error,
    };
    restart(Mail::Result(Report {
        mode,
        stage,
        result,
        detail,
    }))
}

#[cfg(not(feature = "first-save"))]
async fn pair(_: Peripherals, _: Mode) -> Trial {
    Err((Stage::SETTINGS, 1, 0))
}

#[cfg(all(feature = "first-save", not(feature = "rf-typing-trial")))]
async fn pair(
    mut p: Peripherals,
    mode: Mode,
    #[cfg(feature = "ble-config")] events: &mut dygma_neuron_wireless::Events,
) -> Trial {
    use crate::spis;
    use core::{pin::Pin, task::Context};
    use dygma_neuron_wireless::{
        Neuron,
        ble_host::{pairing::Keypad, startup::Resources},
        bluetooth::Endpoint,
        bridge::Bridge,
    };
    use embassy_futures::select::{Either, select};
    use embassy_nrf::{
        gpio::{Input, Pull},
        nvmc::Nvmc,
    };
    use embassy_time::Timer;

    #[cfg(not(feature = "ble-config"))]
    let events = &mut dygma_neuron_wireless::Events::new();
    if !Neuron::load_bluetooth(events, &mut Nvmc::new(p.NVMC.reborrow())) {
        return Err((Stage::SETTINGS, 2, 0));
    }
    let endpoint = Endpoint::new(events);
    let events = endpoint.events();
    let keypad = if mode == Mode::Bluetooth {
        Keypad::mapped()
    } else if mode == Mode::Devices {
        Keypad::default()
    } else {
        Keypad::temporary()
    };
    let bridge = Bridge::pairing(endpoint.events(), &keypad);
    let left = Input::new(p.P0_28, Pull::None);
    let right = Input::new(p.P0_29, Pull::None);
    let one = spis::one(p.TWISPI1, p.P0_03, p.P0_17, p.P0_00, p.P0_20);
    let two = spis::two(p.SPI2, p.P0_02, p.P0_01, p.P1_09, p.P0_11);
    interrupt::TWISPI1.set_priority(Priority::P5);
    interrupt::SPI2.set_priority(Priority::P5);
    let now = || Instant::now().as_millis() as u32;
    let mut timer: Option<Timer> = None;
    let split = bridge.run_with_housekeeping(one, two, now, |cx: &mut Context<'_>, service| {
        if timer
            .as_mut()
            .is_none_or(|t| Pin::new(t).poll(cx).is_ready())
        {
            bridge.tick_with_service(now(), [left.is_high(), right.is_high()], service);
            crate::led::show(keypad.connected(), events.battery_low());
            let mut next = Timer::after_millis(1);
            if Pin::new(&mut next).poll(cx).is_ready() {
                cx.waker().wake_by_ref();
            }
            timer = Some(next);
        }
    });
    let radio = async {
        let resources = s140::resources!(p);
        if matches!(mode, Mode::Devices | Mode::Bluetooth) {
            return devices(resources, endpoint, &keypad).await;
        }
        // The slot menu replaces this test. The dock build needs its space.
        #[cfg(feature = "powered-dock")]
        return Err((Stage::START, 10, 0));
        #[cfg(not(feature = "powered-dock"))]
        s140::peer::run(resources, endpoint, &keypad).await
    };
    match select(split, radio).await {
        Either::First(never) => never,
        Either::Second(outcome) => outcome,
    }
}

#[cfg(all(feature = "first-save", not(feature = "rf-typing-trial")))]
async fn devices(
    mut resources: dygma_neuron_wireless::ble_host::startup::Resources,
    mut endpoint: dygma_neuron_wireless::bluetooth::Endpoint<'_>,
    keypad: &dygma_neuron_wireless::ble_host::pairing::Keypad,
) -> Trial {
    use dygma_device::defy::trial::typing;
    use dygma_neuron_wireless::{
        BondFlash,
        ble_host::{bonds::Bonds, pairing::bonded::Peer},
        connection::channel::Choice,
    };
    use embassy_nrf::nvmc::Nvmc;
    use embassy_time::Duration;

    let blocked = |reason| (Stage::SETTINGS, 3, reason);
    let docked = s140::docked();
    let mut store = Bonds::blank();
    BondFlash::load_into(Nvmc::new(resources.nvmc.reborrow()), &mut store, docked)
        .await
        .map_err(blocked)?
        .map_err(|_| (Stage::SETTINGS, 4, 0))?;
    for (slot, occupied) in store.occupied().into_iter().enumerate() {
        if occupied && Peer::at(&store, slot as u8).is_err() {
            return Err((Stage::SETTINGS, 4, 0));
        }
    }
    let core = cortex_m::Peripherals::take().ok_or((Stage::RESOURCES, 4, 0))?;
    loop {
        let mut removed = 0;
        let slot = loop {
            // S140 is still off during selection. Keep scanner wakeup latency low.
            pac::POWER.tasks_constlat().write_value(1);
            #[cfg(feature = "spi-diagnostics")]
            let initial = s140::peer::connections();
            let menu_seconds = if docked {
                if cfg!(feature = "dock-trace") {
                    15
                } else {
                    typing::SECONDS
                }
            } else {
                typing::MENU_SECONDS
            };
            let choice = with_timeout(
                Duration::from_secs(menu_seconds.into()),
                keypad.choose(store.occupied()),
            )
            .await;
            pac::POWER.tasks_lowpwr().write_value(1);
            #[cfg(feature = "dock-trace")]
            if docked && choice.is_err() {
                return s140::trace(resources, &core.NVIC, dock::status(keypad));
            }
            if choice.is_err() && removed != 0 {
                return Ok(removed);
            }
            let choice = choice.map_err(|_| {
                let detail = keypad.menu_detail();
                #[cfg(feature = "spi-diagnostics")]
                let detail = dygma_device::defy::trial::with_reconnects(
                    detail | dygma_device::defy::trial::entry::COUNTERS,
                    initial,
                    s140::peer::connections(),
                );
                (Stage::TIMEOUT, 7, detail)
            })?;
            match choice {
                Choice::Exit => return Ok(removed),
                Choice::Forget(slot) => {
                    require_disabled()?;
                    let mut flash =
                        BondFlash::open(Nvmc::new(resources.nvmc.reborrow())).map_err(blocked)?;
                    store
                        .clear(&mut s140::peer::saved::direct(flash.pages()), slot)
                        .await
                        .map_err(|_| (Stage::SETTINGS, 5, 0))?;
                    removed = (u32::from(slot) + 1) << 16;
                    pac::RTC2.tasks_clear().write_value(1);
                }
                Choice::Pair(slot) | Choice::Reconnect(slot) => break slot,
            };
        };
        let (complete, returned) = s140::peer::saved::run(
            resources,
            &core.NVIC,
            endpoint.reborrow(),
            keypad,
            &mut store,
            slot,
        )
        .await?;
        resources = returned;
        let Some(complete) = complete else {
            pac::RTC2.tasks_clear().write_value(1);
            continue;
        };
        let detail = complete.detail;
        if complete.unsaved() {
            let mut flash =
                BondFlash::open(Nvmc::new(resources.nvmc.reborrow())).map_err(blocked)?;
            complete
                .save(&mut store, &mut s140::peer::saved::direct(flash.pages()))
                .await
                .map_err(|_| (Stage::SETTINGS, 6, 0))?;
        }
        if !keypad.reopen() {
            return Ok(detail);
        }
        pac::RTC2.tasks_clear().write_value(1);
    }
}

include!("radio_trial/svc.rs");

#[cfg(feature = "dock-runtime")]
pub mod dock;

pub(super) fn preflight(#[cfg(feature = "dock-runtime")] usb: bool) -> Result<Api, Failure> {
    let read = |at| unsafe { ptr::read_volatile(at as *const u32) };
    if primask::read().is_inactive()
        || basepri::read() != 0
        || read(0xe000_ed08usize) != 0
        || read(0x2000_0000) != 0x1000
        || read(0x2000_0004) != 0x27000
    {
        return Err((Stage::ROUTE, 1, 0));
    }
    for (base, len, expected) in [
        (0x1000usize, 0x25634, 0xf49e_ac19),
        (0x27000, 0x7000, 0xce26_ae48),
    ] {
        let actual = crc32(unsafe { core::slice::from_raw_parts(base as *const u8, len) });
        if actual != expected {
            return Err((Stage::STACK, actual, base as u32));
        }
    }
    let api = unsafe { Api::bind() }.map_err(|_| (Stage::ROUTE, 2, 0))?;
    require_disabled()?;
    #[cfg(not(feature = "dock-runtime"))]
    let usb = true;
    if pac::POWER.usbregstatus().read().vbusdetect() != usb
        || pac::PPI.chen().read().0 != 0
        || pac::RADIO.state().read().0 != 0
        || pac::RTC2.intenset().read().0 != 0
        || pac::CLOCK.hfclkstat().read().0 & 0x10001 != 0x10001
    {
        return Err((Stage::RESOURCES, 1, 0));
    }
    Ok(api)
}

#[inline(always)]
pub(super) fn start_rf(
    api: &mut Api,
    reservation: Option<Reservation>,
) -> Result<dygma_rf_gateway::Radio<'_>, Failure> {
    if [interrupt::RADIO, interrupt::TIMER3, interrupt::EGU5_SWI5]
        .iter()
        .any(|irq| irq.is_enabled() || irq.is_pending())
    {
        return Err((Stage::RESOURCES, 2, 0));
    }
    if !reservation.is_some_and(NeuronHost::reserve) {
        return Err((Stage::RESOURCES, 3, 0));
    }
    unsafe { api.start::<NeuronHost>(Some(0)) }.map_err(|e| {
        (
            Stage::START,
            match e {
                StartError::Config => 1,
                StartError::Host => 2,
                StartError::Channels => 3,
                StartError::Address => 4,
                StartError::Power => 5,
                StartError::Enable => 6,
                StartError::Open(Side::Left) => 7,
                StartError::Open(Side::Right) => 8,
            },
            0,
        )
    })
}

async fn rf(
    p: Peripherals,
    api: &mut Api,
    #[cfg(feature = "rf-typing-trial")] events: &dygma_neuron_wireless::Events,
) -> Trial {
    let reservation = Reservation::reserve(
        p.RADIO,
        p.TIMER3,
        p.EGU5,
        [p.PPI_CH0.into(), p.PPI_CH1.into(), p.PPI_CH2.into()],
    );
    let radio = start_rf(api, reservation)?;
    #[cfg(not(feature = "rf-typing-trial"))]
    {
        listen(radio)
    }
    #[cfg(feature = "rf-typing-trial")]
    {
        use crate::spis;
        use embassy_nrf::gpio::{Input, Pull};
        let left = Input::new(p.P0_28, Pull::None);
        let right = Input::new(p.P0_29, Pull::None);
        let one = spis::one(p.TWISPI1, p.P0_03, p.P0_17, p.P0_00, p.P0_20);
        let two = spis::two(p.SPI2, p.P0_02, p.P0_01, p.P1_09, p.P0_11);
        typing::run(events, radio, p.USBD, p.NVMC, one, two, || {
            [left.is_high(), right.is_high()]
        })
        .await
    }
}

#[cfg(feature = "rf-typing-trial")]
mod typing;

#[cfg(not(feature = "rf-typing-trial"))]
fn listen(mut radio: dygma_rf_gateway::Radio<'_>) -> Trial {
    let start = Instant::now();
    let mut turns = 0u32;
    let mut states = 0u32;
    let mut failure = None;
    let mut buffer = [0; dygma_protocol::MAX_RF_SIZE];
    'trial: while start.elapsed().as_millis() < 2000 {
        radio.poll();
        states |= 1 << pac::RADIO.state().read().state() as u8;
        for (index, side) in [Side::Left, Side::Right].into_iter().enumerate() {
            if NeuronHost::online(side)
                && let Err(e) = radio.read(side, &mut buffer)
            {
                failure = Some((Stage::RECEIVE, e, index as u32));
                break 'trial;
            }
        }
        turns += 1;
        cortex_m::asm::delay(64_000);
    }
    let mut stopping = radio.stop().map_err(|e| (Stage::STOP, e, turns))?;
    let end = Instant::now();
    while end.elapsed().as_millis() < 50 {
        stopping.poll();
        cortex_m::asm::delay(64_000);
    }
    if let Some(error) = failure {
        return Err(error);
    }
    use pac::radio::vals::State;
    if states & ((1 << State::Rx as u8) | (1 << State::Tx as u8)) == 0 {
        return Err((Stage::START, 9, states));
    }
    Ok(states << 16 | turns)
}
