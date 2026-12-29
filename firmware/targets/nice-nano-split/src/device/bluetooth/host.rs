use super::{Bonds, Cell, Duration, Endpoint, Result, Timer, address, flash::Flash, output, svc};
use corne::controls::Passkey;
use embassy_futures::select::{Either, select};
use embassy_time::with_timeout;
use keyboard_s140::{
    Action, Link, gatt,
    pairing::{
        Exchange, Step,
        bonded::{self, Bonding, MAX_ATTRIBUTES, Peer, Pending},
    },
};
use usb_composite::bluetooth::{NotifyError, gatt::Service};
use zeroize::Zeroizing;

#[repr(C, align(4))]
struct Packet {
    bytes: [u8; 500],
    len: u16,
}

impl AsRef<[u8]> for Packet {
    fn as_ref(&self) -> &[u8] {
        &self.bytes[..self.len as usize]
    }
}

async fn next() -> Result<Packet> {
    let mut packet = Packet {
        bytes: [0; 500],
        len: 500,
    };
    loop {
        packet.len = 500;
        match svc::<0x61>(output(&mut packet.bytes), output(&mut packet.len), 0, 0) {
            Err(5) => Timer::after_millis(1).await,
            Err(e) => return Err(e),
            Ok(())
                if (6..=500).contains(&packet.len)
                    && packet.bytes[2..4] == packet.len.to_le_bytes() =>
            {
                return Ok(packet);
            }
            _ => return Err(1),
        }
    }
}

async fn receive(handle: u16) -> Result<Packet> {
    let packet = next().await?;
    let data = packet.as_ref();
    if data[4..6] != handle.to_le_bytes() {
        return Err(1);
    }
    match data[0] {
        0x21 => svc::<0x8f>(handle.into(), address(&[0u8; 2]), 0, 0)?,
        0x23 => svc::<0x90>(handle.into(), 0, 0, 0)?,
        0x52 => svc::<0xb1>(handle.into(), 0, 0, 0)?,
        0x39 => match data.get(10..16) {
            Some([_, _, 1, ..]) => (),
            Some([lo, hi, 2, ..]) => {
                svc::<0xa4>(handle.into(), u16::from_le_bytes([*lo, *hi]).into(), 0, 0)?
            }
            _ => return Err(1),
        },
        _ => (),
    }
    Ok(packet)
}

use gatt::{mtu, subscription};

fn notify(handle: u16, attr: u16, data: &[u8]) -> core::result::Result<(), NotifyError> {
    gatt::notify(handle, attr, data).map_err(|e| {
        if e == 19 {
            NotifyError::Busy
        } else {
            NotifyError::Closed
        }
    })
}

async fn secret() -> Result<Exchange> {
    let mut seed = Zeroizing::new([0; 32]);
    for chunk in seed.as_chunks_mut::<8>().0 {
        loop {
            match svc::<0x31>(output(chunk), 8, 0, 0) {
                Ok(()) => break,
                Err(0x2007) => Timer::after_millis(5).await,
                Err(e) => return Err(e),
            }
        }
    }
    Exchange::new(&seed).ok_or(1)
}

async fn answer(keys: &Cell<[u16; 4]>) -> Zeroizing<[u8; 6]> {
    let mut pad = Passkey::default();
    loop {
        if let Some(digits) = pad.sample(keys.get()) {
            return Zeroizing::new(digits);
        }
        Timer::after_millis(2).await;
    }
}

// S140 retains these aligned buffers until authentication finishes or the controller resets.
static mut LOCAL: [u32; 16] = [0; 16];
static mut PEER: [u32; 16] = [0; 16];
static mut ENCRYPTION: [u32; 7] = [0; 7];
static mut IDENTITY: [u32; 6] = [0; 6];
static mut ADVERT: [u8; 31] = [0; 31];

async fn pair(
    mut pairing: Bonding,
    handle: u16,
    service: &Service,
    keys: &Cell<[u16; 4]>,
    secret: Exchange,
) -> Result<(Link, Pending)> {
    let mut link = Link::new(handle, 247).ok_or(1u32)?;
    unsafe { (&raw mut LOCAL).cast::<[u8; 64]>().write(secret.public()) };
    let mut exchange = Some(secret);
    let mut requested = false;
    let mut digits = core::pin::pin!(answer(keys));
    svc::<0xb1>(handle.into(), 0, 0, 0)?;
    svc::<0x7e>(handle.into(), address(&bonded::PARAMETERS), 0, 0)?;
    loop {
        let packet = if requested {
            match select(receive(handle), digits.as_mut()).await {
                Either::First(p) => p?,
                Either::Second(pin) => {
                    if !pairing.submitted() {
                        return Err(1);
                    }
                    svc::<0x80>(handle.into(), 1, address(&*pin), 0)?;
                    requested = false;
                    continue;
                }
            }
        } else {
            receive(handle).await?
        };
        let data = packet.as_ref();
        match pairing.receive(&link, data) {
            Step::Parameters => {
                let mut buffers = [
                    (&raw mut ENCRYPTION) as u32,
                    0,
                    0,
                    (&raw mut LOCAL) as u32,
                    0,
                    (&raw mut IDENTITY) as u32,
                    0,
                    (&raw mut PEER) as u32,
                ];
                svc::<0x7f>(
                    handle.into(),
                    0,
                    address(&bonded::PARAMETERS),
                    output(&mut buffers),
                )?;
            }
            Step::RequestDigits => requested = true,
            Step::Exchange(pointer) if pointer == (&raw const PEER) as u32 => {
                let public = unsafe { (&raw const PEER).cast::<[u8; 64]>().read_volatile() };
                let shared = exchange
                    .take()
                    .and_then(|x| x.finish(&public))
                    .ok_or(1u32)?;
                svc::<0x81>(handle.into(), address(&*shared), 0, 0)?;
            }
            Step::Ready => {
                return unsafe {
                    pairing.finish(
                        link,
                        &*(&raw const ENCRYPTION).cast(),
                        &*(&raw const IDENTITY).cast(),
                    )
                }
                .ok_or(1);
            }
            Step::Forward if link.receive(service, data, mtu) != Action::Close => (),
            Step::Waiting => (),
            _ => return Err(1),
        }
    }
}

async fn reconnect(
    peer: Peer<'_>,
    handle: u16,
    connected: &[u8],
    service: &Service,
) -> Result<Link> {
    let mut link = Link::new(handle, 247).ok_or(1u32)?;
    let mut reconnect = peer.reconnect(&link, connected).ok_or(1u32)?;
    let attrs = peer.attributes();
    match svc::<0xb1>(handle.into(), attrs.as_ptr() as u32, attrs.len() as u32, 0) {
        Err(11) => svc::<0xb1>(handle.into(), 0, 0, 0)?,
        result => result?,
    }
    svc::<0x7e>(handle.into(), address(&bonded::PARAMETERS), 0, 0)?;
    loop {
        let packet = receive(handle).await?;
        let data = packet.as_ref();
        match reconnect.receive(data, |conn, key| {
            svc::<0x86>(conn.into(), address(key), 0, 0).is_ok()
        }) {
            Step::Ready => return reconnect.authorise(link).ok_or(1),
            Step::Forward if link.receive(service, data, mtu) != Action::Close => (),
            Step::Waiting => (),
            _ => return Err(1),
        }
    }
}

fn advertise(store: &Bonds, slot: u8) -> Result<u8> {
    if slot != 0 {
        let mut base = [0u8; 7];
        svc::<0x6d>(output(&mut base), 0, 0, 0)?;
        let local = bonded::local_address(base, slot).ok_or(1u32)?;
        svc::<0x6c>(address(&local), 0, 0, 0)?;
    }
    let filter = if store.peer_at(usize::from(slot)).is_some() {
        let peer = Peer::at(store, slot).map_err(|_| 1u32)?;
        let identity = address(peer.identity());
        if peer.has_irk() {
            svc::<0x6f>(address(&identity), 0, 1, 0)?;
        }
        svc::<0x6e>(address(&(identity + 16)), 1, 0, 0)?;
        2
    } else {
        0
    };
    let packet = keyboards::BOARD.bluetooth_advertisement(Some(slot), filter == 0);
    unsafe {
        ADVERT = packet.data;
    }
    let start = (&raw mut ADVERT) as u32;
    let offset = keyboards::Advertisement::NAME_OFFSET as u32;
    let len = packet.len as u32;
    let data = [start, len, 0, 0];
    let params = [
        1u32,
        0,
        160,
        if filter == 0 { 6000 } else { 0 },
        0,
        (1 << 8) | filter,
    ];
    let mut set = 0xffu8;
    svc::<0x7c>(address(&0u8), start + offset, len - offset, 0)?;
    svc::<0x78>(0x03c1, 0, 0, 0)?;
    svc::<0x72>(output(&mut set), address(&data), address(&params), 0)?;
    if set == 0xff {
        return Err(1);
    }
    svc::<0x73>(set.into(), 1, 0, 0)?;
    Ok(set)
}

async fn save(
    service: &Service,
    handle: u16,
    mut pending: Pending,
    store: &mut Bonds,
) -> Result<()> {
    loop {
        Timer::after_millis(500).await;
        if service
            .subscriptions()
            .any(|(_, cccd)| subscription(handle, cccd) == Ok(true))
        {
            break;
        }
    }
    Timer::after_millis(1000).await;
    let mut attrs = Zeroizing::new([0; MAX_ATTRIBUTES]);
    let mut len = MAX_ATTRIBUTES as u16;
    svc::<0xb2>(handle.into(), output(&mut *attrs), output(&mut len), 0)?;
    let data = attrs.get(..usize::from(len)).ok_or(1u32)?;
    with_timeout(
        Duration::from_secs(10),
        pending.save(store, &mut Flash::bonds(), data),
    )
    .await
    .map_err(|_| 1u32)?
    .map_err(|_| 1u32)
}

#[cfg(feature = "nice-view")]
async fn monitor_rssi(handle: u16, rssi: &Cell<Option<i8>>) -> ! {
    const RSSI_START: u8 = 0x88;
    const RSSI_GET: u8 = 0x8e;
    if svc::<RSSI_START>(handle.into(), 0xff, 0, 0).is_err() {
        core::future::pending::<()>().await;
    }
    let mut average = None;
    loop {
        Timer::after_millis(250).await;
        let mut dbm = 0i8;
        let mut channel = 0u8;
        if svc::<RSSI_GET>(handle.into(), output(&mut dbm), output(&mut channel), 0).is_ok()
            && dbm != 127
        {
            let sample = i16::from(dbm) * 16;
            let filtered = (3 * average.unwrap_or(sample) + sample) / 4;
            average = Some(filtered);
            rssi.set(Some(((filtered + 8) >> 4) as i8));
        } else {
            average = None;
            rssi.set(None);
        }
    }
}

pub(super) async fn serve(
    endpoint: Endpoint<'_>,
    keys: &Cell<[u16; 4]>,
    store: &mut Bonds,
    slot: u8,
    settings: &mut keyboard_settings::Configuration,
    storage: &mut impl usb_composite::Platform,
    #[cfg(feature = "nice-view")] rssi: &Cell<Option<i8>>,
) -> Result<()> {
    let service = gatt::register().map_err(|(_, e, _)| e)?;
    let exchange = if store.peer_at(usize::from(slot)).is_none() {
        Some(
            with_timeout(Duration::from_secs(3), secret())
                .await
                .map_err(|_| 1u32)??,
        )
    } else {
        None
    };
    let advert = advertise(store, slot)?;
    let packet = next().await?;
    let data = packet.as_ref();
    if data.len() < 25 || data[..2] != [0x10, 0] || data[15] != 1 || data[24] != advert {
        return Err(1);
    }
    let handle = u16::from_le_bytes([data[4], data[5]]);
    let timeout = Duration::from_secs(30);
    let (link, pending) = if let Some(secret) = exchange {
        let pairing = Bonding::start(store, slot)
            .map_err(|_| 1u32)?
            .connected(handle, data)
            .ok_or(1u32)?;
        with_timeout(timeout, pair(pairing, handle, &service, keys, secret))
            .await
            .map_err(|_| 1u32)??
    } else {
        let peer = Peer::at(store, slot).map_err(|_| 1u32)?;
        let link = with_timeout(timeout, reconnect(peer, handle, data, &service))
            .await
            .map_err(|_| 1u32)??;
        (link, Peer::refresh(store, slot).map_err(|_| 1u32)?)
    };
    let session = link.bind_endpoint(endpoint).ok_or(1u32)?;
    let session = if pending.is_new() {
        session
    } else {
        session.restore_subscriptions(&service, subscription)?
    };
    let config = keyboard_s140::configuration::Pipe::new(session.configuration(), &service, handle);
    let task = session.run(
        &service,
        async || {
            let p = receive(handle).await.ok()?;
            if matches!(p.bytes[0], 0x13..=0x1b | 0x52) {
                return None;
            }
            config.accept(p.as_ref());
            Some(p)
        },
        mtu,
        notify,
    );
    #[cfg(feature = "nice-view")]
    let task = async {
        match select(task, monitor_rssi(handle, rssi)).await {
            Either::First(result) => result,
            Either::Second(never) => match never {},
        }
    };
    let mut typing = core::pin::pin!(async {
        match select(task, config.run(settings, storage)).await {
            Either::First(result) => result,
            Either::Second(never) => match never {},
        }
    });
    match select(typing.as_mut(), save(&service, handle, pending, store)).await {
        Either::First(_) => return Err(1),
        Either::Second(result) => result?,
    }
    typing.await.map_err(|_| 1u32)
}
