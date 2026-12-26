use super::super::{timeout_report, with_timeout};
use super::*;
use core::{cell::Cell, future::poll_fn, task::Poll};
use dygma_device::defy::trial::typing;
use dygma_neuron_wireless::{
    ble_host::{
        Action, Link, Session,
        pairing::{Cancel, Exchange, Keypad, PARAMETERS, Pairing, Step},
    },
    bluetooth::{Endpoint, NotifyError},
};
use embassy_futures::select::{Either, select};
use embassy_time::{Duration, Timer};
use zeroize::Zeroizing;

#[cfg(all(feature = "ble-config", feature = "first-save"))]
#[path = "configuration.rs"]
mod configuration;
#[path = "saved.rs"]
pub(crate) mod saved;

static mut ADVERT: [u8; 31] = [0; 31];

// S140 retains pointers into these buffers until authentication finishes or the chip resets.
static mut LOCAL: [u32; 16] = [0; 16];
static mut PEER: [u32; 16] = [0; 16];

fn check<const ID: u8>(stage: Stage, args: [u32; 4]) -> Result<(), Failure> {
    let [a, b, c, d] = args;
    unsafe { svc::<ID>(a, b, c, d) }.map_err(|error| (stage, error, ID.into()))
}

async fn cable_clock() -> Result<(), Failure> {
    // S140 owns POWER and CLOCK until the trial resets.
    check::<0x32>(Stage::RESOURCES, [0; 4])?;
    check::<0x42>(Stage::RESOURCES, [0; 4])?;
    for _ in 0..20 {
        let mut running = 0u32;
        check::<0x44>(Stage::RESOURCES, [output(&mut running), 0, 0, 0])?;
        if running == 1 {
            return Ok(());
        }
        Timer::after_millis(1).await;
    }
    Err((Stage::RESOURCES, 0xffff_0003, 0x44))
}

fn advertise(filter: u32, slot: Option<u8>) -> Result<u8, Failure> {
    let packet = keyboards::DYGMA_DEFY.bluetooth_advertisement(slot, filter == 0);
    unsafe { ADVERT = packet.data };
    let start = (&raw mut ADVERT) as u32;
    let offset = keyboards::Advertisement::NAME_OFFSET as u32;
    let len = packet.len as u32;
    let data = [start, len, 0, 0];
    let params = [1u32, 0, 160, 6000, 0, (1 << 8) | filter];
    let mut handle = 0xffu8;
    check::<0x7c>(
        Stage::ADVERTISING,
        [address(&0u8), start + offset, len - offset, 0],
    )?;
    check::<0x78>(Stage::ADVERTISING, [0x03c1, 0, 0, 0])?;
    check::<0x72>(
        Stage::ADVERTISING,
        [output(&mut handle), address(&data), address(&params), 0],
    )?;
    if handle == 0xff {
        return Err((Stage::ADVERTISING, 0, 0));
    }
    check::<0x73>(
        Stage::START,
        [handle.into(), startup::CONNECTION_TAG.into(), 0, 0],
    )?;
    Ok(handle)
}

async fn exchange() -> Result<Exchange, Failure> {
    let mut random = Zeroizing::new([0; 32]);
    for part in random.as_chunks_mut::<8>().0 {
        loop {
            match unsafe { svc::<0x31>(output(part), 8, 0, 0) } {
                Ok(()) => break,
                Err(0x2007) => Timer::after_millis(5).await,
                Err(e) => return Err((Stage::SECURITY, e, 0x31)),
            }
        }
    }
    Exchange::new(&random).ok_or((Stage::SECURITY, 1, 0x31))
}

trait Challenge {
    const PARAMETERS: [u8; 5];
    type Outcome;
    fn key_buffers() -> (u32, u32);
    fn step(&mut self, link: &Link, data: &[u8]) -> Step;
    fn submit(&mut self) -> bool;
    fn complete(self, link: Link) -> Option<Self::Outcome>;
}

impl Challenge for Pairing {
    const PARAMETERS: [u8; 5] = PARAMETERS;
    type Outcome = Link;
    fn key_buffers() -> (u32, u32) {
        (0, 0)
    }
    fn step(&mut self, link: &Link, data: &[u8]) -> Step {
        self.receive(link, data)
    }
    fn submit(&mut self) -> bool {
        self.submitted()
    }
    fn complete(self, link: Link) -> Option<Link> {
        self.authorise(link)
    }
}

fn negotiate<P: Challenge>(handle: u16) -> Result<(), Failure> {
    let local = &raw mut LOCAL;
    let peer = &raw mut PEER;
    let (encryption, identity) = P::key_buffers();
    let mut keys = [encryption, 0, 0, local as u32, 0, identity, 0, peer as u32];
    check::<0x7f>(
        Stage::SECURITY,
        [handle.into(), 0, address(&P::PARAMETERS), output(&mut keys)],
    )
}

fn shared(handle: u16, exchange: Exchange, pointer: u32) -> Result<(), Failure> {
    let peer = &raw const PEER;
    if pointer != peer as u32 {
        return Err((Stage::SECURITY, 2, 0x18));
    }
    let public = unsafe { peer.cast::<[u8; 64]>().read_volatile() };
    let key = exchange.finish(&public).ok_or((Stage::SECURITY, 3, 0x18))?;
    check::<0x81>(Stage::SECURITY, [handle.into(), address(&*key), 0, 0])
}

#[repr(align(4))]
struct Packet {
    data: [u8; 500],
    len: u16,
}
impl AsRef<[u8]> for Packet {
    fn as_ref(&self) -> &[u8] {
        &self.data[..self.len as usize]
    }
}

struct Receiver {
    ready: bool,
}

impl Receiver {
    async fn next(&mut self) -> Result<Packet, Failure> {
        loop {
            if !self.ready {
                poll_fn(|cx| {
                    WAKE.register(cx.waker());
                    if EVENT.swap(false, Ordering::AcqRel) {
                        Poll::Ready(())
                    } else {
                        Poll::Pending
                    }
                })
                .await;
                let mut system = 0u32;
                loop {
                    match unsafe { svc::<0x4b>(output(&mut system), 0, 0, 0) } {
                        Ok(()) => {
                            #[cfg(all(feature = "ble-config", feature = "first-save"))]
                            configuration::complete(system);
                        }
                        Err(5) => break,
                        Err(e) => return Err((Stage::EVENTS, e, 0x4b)),
                    }
                }
                self.ready = true;
            }
            let mut packet = Packet {
                data: [0; 500],
                len: 500,
            };
            match unsafe { svc::<0x61>(output(&mut packet.data), output(&mut packet.len), 0, 0) } {
                Err(5) => {
                    self.ready = false;
                    continue;
                }
                Err(e) => return Err((Stage::EVENTS, e, 0x61)),
                Ok(()) => (),
            }
            if !(6..=500).contains(&packet.len)
                || packet.len != u16::from_le_bytes([packet.data[2], packet.data[3]])
            {
                return Err((Stage::RECEIVE, 1, 0x61));
            }
            return Ok(packet);
        }
    }
}

fn mtu(handle: u16, size: u16) -> bool {
    check::<0xb5>(Stage::HID, [handle.into(), size.into(), 0, 0]).is_ok()
}

fn management(handle: u16, data: &[u8]) -> Result<(), Failure> {
    if data[4..6] != handle.to_le_bytes() {
        return Err((Stage::RECEIVE, 2, data[0].into()));
    }
    match data[0] {
        0x21 => check::<0x8f>(Stage::CONNECT, [handle.into(), address(&[0u8; 2]), 0, 0]),
        0x23 => check::<0x90>(Stage::CONNECT, [handle.into(), 0, 0, 0]),
        0x39 => match data.get(10..16) {
            Some([_, _, 1, ..]) => Ok(()),
            Some([lo, hi, 2, ..]) => check::<0xa4>(
                Stage::CONNECT,
                [handle.into(), u16::from_le_bytes([*lo, *hi]).into(), 0, 0],
            ),
            _ => Err((Stage::RECEIVE, 3, 0x39)),
        },
        0x52 => check::<0xb1>(Stage::CONNECT, [handle.into(), 0, 0, 0]),
        _ => Ok(()),
    }
}

async fn authenticate<P: Challenge>(
    rx: &mut Receiver,
    service: &Service,
    keypad: &Keypad,
    handle: u16,
    exchange: Exchange,
    mut pairing: P,
) -> Result<P::Outcome, Failure> {
    let mut key = Some(exchange);
    let mut link = Link::new(handle, startup::MTU).ok_or((Stage::CONNECT, 1, 0))?;
    check::<0xb1>(Stage::CONNECT, [handle.into(), 0, 0, 0])?;
    check::<0x7e>(
        Stage::SECURITY,
        [handle.into(), address(&P::PARAMETERS), 0, 0],
    )?;
    loop {
        let packet = match select(rx.next(), keypad.answer()).await {
            Either::First(p) => p?,
            Either::Second(answer) => {
                let digits = answer.map_err(|reason| match reason {
                    Cancel::Escape => (Stage::PASSKEY, 3, 0),
                    Cancel::Disconnected(mask) => (Stage::PASSKEY, 4, u32::from(mask)),
                    Cancel::Invalid => (Stage::PASSKEY, 5, 0),
                })?;
                if !pairing.submit() {
                    return Err((Stage::PASSKEY, 6, 0));
                }
                check::<0x80>(Stage::PASSKEY, [handle.into(), 1, address(&*digits), 0])?;
                continue;
            }
        };
        let bytes = packet.as_ref();
        management(handle, bytes)?;
        let error = (
            Stage::SECURITY,
            if bytes[0] == 0x19 {
                u32::from(bytes.get(8).copied().unwrap_or(0xff))
            } else {
                1
            },
            u32::from(bytes[0]),
        );
        match pairing.step(&link, bytes) {
            Step::Parameters => negotiate::<P>(handle)?,
            Step::RequestDigits => keypad.request(),
            Step::Exchange(pointer) => shared(handle, key.take().ok_or(error)?, pointer)?,
            Step::Ready => return pairing.complete(link).ok_or(error),
            Step::Reject => return Err(error),
            Step::Forward if link.receive(service, bytes, mtu) == Action::Close => {
                return Err(error);
            }
            Step::Forward | Step::Waiting => (),
        }
    }
}

fn notify(handle: u16, attr: u16, data: &[u8]) -> Result<(), u32> {
    let mut len = data.len() as u16;
    let args = [
        u32::from(attr) | 1 << 16,
        0,
        output(&mut len),
        data.as_ptr() as u32,
    ];
    unsafe { svc::<0xae>(handle.into(), address(&args), 0, 0) }?;
    if usize::from(len) != data.len() {
        return Err(0xffff_0002);
    }
    Ok(())
}

#[cfg(feature = "spi-diagnostics")]
pub(crate) fn connections() -> [u16; 2] {
    use dygma_split_link::{diagnostics, wired::Port};
    [Port::One, Port::Two].map(|port| diagnostics::port(port).connections())
}

async fn type_keys(
    rx: &mut Receiver,
    handle: u16,
    session: Session<'_>,
    service: &Service,
    keypad: &Keypad,
    live: &saved::Live,
    save: impl Future<Output = ()>,
) -> Trial {
    let mut save = core::pin::pin!(save);
    let settling = !live.done.get();
    let sent = Cell::new(0u32);
    let failure = Cell::new(None);
    #[cfg(all(feature = "ble-config", feature = "first-save"))]
    let config = configuration::Pipe::new(&session, service, handle);
    let task = session.run(
        service,
        async || match rx.next().await.and_then(|p| {
            if matches!(p.data[0], 0x13..=0x1b | 0x3b | 0x52 | 0x56) {
                return Err((Stage::HID, 2, u32::from(p.data[0])));
            }
            management(handle, p.as_ref())?;
            #[cfg(all(feature = "ble-config", feature = "first-save"))]
            config.accept(p.as_ref());
            Ok(p)
        }) {
            Ok(p) => Some(p),
            Err(e) => {
                failure.set(Some(e));
                None
            }
        },
        mtu,
        |conn, attr, data| match notify(conn, attr, data) {
            Ok(()) => {
                sent.set(sent.get().saturating_add(1));
                Ok(())
            }
            Err(19) => Err(NotifyError::Busy),
            Err(e) => {
                failure.set(Some((Stage::HID, e, 0xae)));
                Err(NotifyError::Closed)
            }
        },
    );
    #[cfg(feature = "spi-diagnostics")]
    let initial = connections();
    #[cfg(all(feature = "ble-config", feature = "first-save"))]
    let task = async {
        match select(task, config.run()).await {
            Either::First(done) => done,
            Either::Second(never) => match never {},
        }
    };
    let end = {
        let finished = select(save.as_mut(), keypad.wait_for_usb());
        let mut typing_session = core::pin::pin!(select(task, finished));
        loop {
            if CONTINUOUS.load(Ordering::Acquire) {
                embassy_nrf::pac::RTC2.tasks_clear().write_value(1);
            }
            match with_timeout(
                Duration::from_secs(typing::SECONDS.into()),
                typing_session.as_mut(),
            )
            .await
            {
                Ok(Either::First(Err(_))) => break u32::MAX,
                Ok(Either::First(Ok(()))) => break 0,
                Ok(Either::Second(_)) => break typing::CORNERS,
                Err(_) if CONTINUOUS.load(Ordering::Acquire) => continue,
                Err(_) => break typing::EXPIRED,
            }
        }
    };
    while live.active.get() {
        let _ = embassy_futures::poll_once(save.as_mut());
        #[cfg(all(feature = "ble-config", feature = "first-save"))]
        configuration::finish().await;
    }
    #[cfg(all(feature = "ble-config", feature = "first-save"))]
    configuration::finish().await;
    if end == u32::MAX {
        return Err((Stage::HID, 3, 0));
    }
    if let Some(error) = failure.get() {
        return Err(error);
    }
    if sent.get() == 0 && !settling {
        return Err((Stage::HID, 4, 0));
    }
    let detail = sent.get().min(typing::REPORTS) | end;
    #[cfg(feature = "spi-diagnostics")]
    let detail = dygma_device::defy::trial::with_reconnects(detail, initial, connections());
    Ok(detail)
}

async fn prepare_exchange() -> Result<Exchange, Failure> {
    timeout_report(typing_mode(), 0x31);
    let secret = with_timeout(Duration::from_secs(3), exchange())
        .await
        .map_err(|_| (Stage::TIMEOUT, 3, 0x31))??;
    unsafe { (&raw mut LOCAL).cast::<[u8; 64]>().write(secret.public()) };
    Ok(secret)
}

async fn connect(
    rx: &mut Receiver,
    keypad: &Keypad,
    filter: u32,
    slot: Option<u8>,
) -> Result<(u16, Packet), Failure> {
    with_timeout(Duration::from_secs(3), keypad.wait_ready())
        .await
        .map_err(|_| (Stage::PASSKEY, 7, u32::from(keypad.missing())))?;
    let advert = advertise(filter, slot)?;
    timeout_report(typing_mode(), 0x73);
    let packet = with_timeout(Duration::from_secs(61), rx.next())
        .await
        .map_err(|_| (Stage::TIMEOUT, 4, 0x73))??;
    let data = packet.as_ref();
    if data.len() < 25 || data[..2] != [0x10, 0] || data[15] != 1 || data[24] != advert {
        return Err((Stage::CONNECT, 1, u32::from(data[0])));
    }
    let handle = u16::from_le_bytes([data[4], data[5]]);
    timeout_report(typing_mode(), 0x7e);
    Ok((handle, packet))
}

async fn disconnect(rx: &mut Receiver, handle: u16) -> Result<(), Failure> {
    check::<0x76>(Stage::STOP, [handle.into(), 0x13, 0, 0])?;
    with_timeout(Duration::from_millis(500), async {
        loop {
            let packet = rx.next().await?;
            if packet.data[..2] == [0x11, 0] && packet.data[4..6] == handle.to_le_bytes() {
                return Ok(());
            }
        }
    })
    .await
    .map_err(|_| (Stage::TIMEOUT, 5, 0x76))?
}

#[cfg(not(feature = "powered-dock"))]
pub(crate) async fn run(resources: Resources, endpoint: Endpoint<'_>, keypad: &Keypad) -> Trial {
    timeout_report(typing_mode(), 0x10);
    let core = cortex_m::Peripherals::take().ok_or((Stage::RESOURCES, 4, 0))?;
    let _enabled = resources
        .start(Stack::default(), Storage::Volatile, &core.NVIC)
        .map_err(startup_failure)?;
    let service = register()?;
    cable_clock().await?;
    let secret = prepare_exchange().await?;
    let mut rx = Receiver { ready: false };
    let (handle, _) = connect(&mut rx, keypad, 0, None).await?;
    #[cfg(feature = "spi-diagnostics")]
    let initial = connections();
    let link = with_timeout(
        Duration::from_secs(28),
        authenticate(
            &mut rx,
            &service,
            keypad,
            handle,
            secret,
            Pairing::default(),
        ),
    )
    .await
    .map_err(|_| {
        let detail = keypad.timeout_detail();
        #[cfg(feature = "spi-diagnostics")]
        let detail = {
            use dygma_device::defy::trial::{entry, with_reconnects};
            with_reconnects(detail | entry::COUNTERS, initial, connections())
        };
        (Stage::TIMEOUT, 2, detail)
    })??;
    if !keypad.unlock() {
        return Err((Stage::PASSKEY, 2, 0));
    }
    timeout_report(typing_mode(), 0xae);
    let session = link.bind_endpoint(endpoint).ok_or((Stage::HID, 1, 0))?;
    let live = saved::Live {
        active: Cell::new(false),
        done: Cell::new(true),
    };
    let idle = core::future::pending();
    let result = type_keys(&mut rx, handle, session, &service, keypad, &live, idle).await;
    let _ = disconnect(&mut rx, handle).await;
    result
}
