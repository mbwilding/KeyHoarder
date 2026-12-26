#[cfg(all(feature = "ble-config", feature = "first-save"))]
use super::super::super::settle;
use super::*;
use dygma_device::defy::memory::BONDS;
use dygma_neuron_wireless::ble_host::{
    bonds::{Bonds, Error},
    pairing::bonded::{self, Bonding, MAX_ATTRIBUTES, Peer, Pending},
};
use embedded_storage_async::nor_flash::NorFlash;
use zeroize::Zeroize;

#[cfg(all(feature = "ble-config", feature = "first-save"))]
type Pages = configuration::Pages<dygma_neuron_wireless::PeerPages<'static, 'static>>;

/// The saved host pages while S140 is off.
#[cfg_attr(feature = "radio-guest", expect(dead_code))]
#[cfg(feature = "ble-config")]
pub(crate) fn direct<'a, 'd>(
    pages: dygma_neuron_wireless::PeerPages<'a, 'd>,
) -> impl NorFlash + use<'a, 'd> {
    configuration::Pages::Direct(pages)
}

#[cfg(not(feature = "ble-config"))]
pub(crate) fn direct<F: NorFlash>(pages: F) -> F {
    pages
}

// S140 retains these addresses until the authentication event or stack shutdown.
static mut ENCRYPTION: [u32; 7] = [0; 7];
static mut IDENTITY: [u32; 6] = [0; 6];

fn clear_keys() {
    unsafe {
        let encryption = &raw mut ENCRYPTION;
        (*encryption).zeroize();
        let identity = &raw mut IDENTITY;
        (*identity).zeroize();
    }
}

impl Challenge for Bonding {
    const PARAMETERS: [u8; 5] = bonded::PARAMETERS;
    type Outcome = (Link, Pending);

    fn key_buffers() -> (u32, u32) {
        ((&raw mut ENCRYPTION) as u32, (&raw mut IDENTITY) as u32)
    }

    fn step(&mut self, link: &Link, data: &[u8]) -> Step {
        self.receive(link, data)
    }

    fn submit(&mut self) -> bool {
        self.submitted()
    }

    fn complete(self, link: Link) -> Option<Self::Outcome> {
        let result = unsafe {
            self.finish(
                link,
                &*(&raw const ENCRYPTION).cast::<[u8; 17]>(),
                &*(&raw const IDENTITY).cast::<[u8; 23]>(),
            )
        };
        clear_keys();
        result
    }
}

fn restrict_to(peer: &Peer<'_>) -> Result<(), Failure> {
    let identity = address(peer.identity());
    if peer.has_irk() {
        check::<0x6f>(Stage::SECURITY, [address(&identity), 0, 1, 0])?;
    }
    check::<0x6e>(Stage::SECURITY, [address(&(identity + 16)), 1, 0, 0])
}

pub(super) fn subscription(handle: u16, cccd: u16) -> Result<bool, Failure> {
    let mut value = u16::MAX;
    let mut read = [2, output(&mut value)];
    check::<0xad>(
        Stage::HID,
        [handle.into(), cccd.into(), output(&mut read), 0],
    )?;
    if read[0] != 2 || value > 1 {
        return Err((Stage::HID, 5, 0xad));
    }
    Ok(value == 1)
}

async fn rejoin(
    rx: &mut Receiver,
    service: &Service,
    handle: u16,
    peer: &Peer<'_>,
    connected: &[u8],
) -> Result<Link, Failure> {
    let error = (Stage::SECURITY, 4, 0x10);
    let mut link = Link::new(handle, startup::MTU).ok_or(error)?;
    let mut reconnect = peer.reconnect(&link, connected).ok_or(error)?;
    let attributes = peer.attributes();
    if attributes.is_empty() {
        return Err((Stage::CONNECT, 2, 0xb1));
    }
    let restored = check::<0xb1>(
        Stage::CONNECT,
        [
            handle.into(),
            attributes.as_ptr() as u32,
            attributes.len() as u32,
            0,
        ],
    );
    #[cfg(feature = "ble-config")]
    let restored = match restored {
        Err((Stage::CONNECT, 11, 0xb1)) => check::<0xb1>(Stage::CONNECT, [handle.into(), 0, 0, 0]),
        other => other,
    };
    restored?;
    check::<0x7e>(
        Stage::SECURITY,
        [handle.into(), address(&bonded::PARAMETERS), 0, 0],
    )?;
    loop {
        let packet = rx.next().await?;
        let bytes = packet.as_ref();
        let error = (Stage::SECURITY, 4, u32::from(bytes[0]));
        let mut reply = Ok(());
        let step = reconnect.receive(bytes, |conn, key| {
            reply = check::<0x86>(Stage::SECURITY, [conn.into(), address(key), 0, 0]);
            reply.is_ok()
        });
        reply?;
        match step {
            Step::Ready => return reconnect.authorise(link).ok_or(error),
            Step::Waiting => (),
            Step::Forward => {
                if link.receive(service, bytes, mtu) == Action::Close {
                    return Err(error);
                }
                management(handle, bytes)?;
            }
            _ => return Err((Stage::SECURITY, 4, reconnect.rejection_detail(bytes[0]))),
        }
    }
}

fn attributes_of(handle: u16, out: &mut [u8; MAX_ATTRIBUTES]) -> Result<u16, Failure> {
    let mut len = MAX_ATTRIBUTES as u16;
    check::<0xb2>(
        Stage::STOP,
        [handle.into(), output(out), output(&mut len), 0],
    )?;
    if len == 0 || usize::from(len) > MAX_ATTRIBUTES {
        return Err((Stage::STOP, 6, 0xb2));
    }
    Ok(len)
}

/// Saves a docked pairing while its host stays connected.
pub(super) struct Live {
    pub(super) active: Cell<bool>,
    pub(super) done: Cell<bool>,
}

impl Live {
    #[cfg(not(all(feature = "ble-config", feature = "first-save")))]
    async fn save(&self, _: &Service, _: &Keypad, _: u16, _: &mut Pending, _: &mut Bonds) {
        core::future::pending().await
    }

    #[cfg(all(feature = "ble-config", feature = "first-save"))]
    async fn save(
        &self,
        service: &Service,
        keypad: &Keypad,
        handle: u16,
        pending: &mut Pending,
        store: &mut Bonds,
    ) {
        if !self.done.get() {
            let mut ready = false;
            loop {
                settle().await;
                if ready {
                    break;
                }
                ready = service
                    .subscriptions()
                    .any(|(_, cccd)| subscription(handle, cccd) == Ok(true));
            }
            let mut attributes = Zeroizing::new([0; MAX_ATTRIBUTES]);
            if let Ok(len) = attributes_of(handle, &mut attributes) {
                self.active.set(true);
                let mut flash = Pages::Live;
                for _ in 0..3 {
                    let bytes = &attributes[..usize::from(len)];
                    if pending.save(store, &mut flash, bytes).await.is_ok() {
                        keypad.saved(pending.slot());
                        self.done.set(true);
                        break;
                    }
                }
                self.active.set(false);
            }
        }
        core::future::pending().await
    }
}

pub(crate) struct Completed {
    unsaved: bool,
    pending: Pending,
    attributes: Zeroizing<[u8; MAX_ATTRIBUTES]>,
    len: u16,
    pub detail: u32,
}

impl Completed {
    pub fn unsaved(&self) -> bool {
        self.unsaved
    }

    pub async fn save(mut self, store: &mut Bonds, flash: &mut impl NorFlash) -> Result<(), Error> {
        let attributes = &self.attributes[..usize::from(self.len)];
        self.pending.save(store, flash, attributes).await
    }
}

async fn session(
    endpoint: Endpoint<'_>,
    keypad: &Keypad,
    store: &mut Bonds,
    slot: u8,
) -> Result<Completed, Failure> {
    let service = register()?;
    if slot != 0 {
        let mut base = [0u8; 7];
        check::<0x6d>(Stage::ADVERTISING, [output(&mut base), 0, 0, 0])?;
        let local = bonded::local_address(base, slot).ok_or((Stage::ADVERTISING, 1, 0x6d))?;
        check::<0x6c>(Stage::ADVERTISING, [address(&local), 0, 0, 0])?;
    }
    cable_clock().await?;
    let mut rx = Receiver { ready: false };
    let (handle, session, mut pending) = if store.occupied().get(usize::from(slot)) == Some(&true) {
        let peer = Peer::at(store, slot).map_err(|_| (Stage::SECURITY, 5, 0))?;
        restrict_to(&peer)?;
        let (handle, event) = connect(&mut rx, keypad, 2, Some(slot)).await?;
        let link = with_timeout(
            Duration::from_secs(28),
            rejoin(&mut rx, &service, handle, &peer, event.as_ref()),
        )
        .await
        .map_err(|_| (Stage::TIMEOUT, 6, 0x14))??;
        let session = link
            .bind_endpoint(endpoint)
            .ok_or((Stage::HID, 1, 0))?
            .restore_subscriptions(&service, subscription)?;
        if !keypad.resume() {
            return Err((Stage::PASSKEY, 2, 0));
        }
        (
            handle,
            session,
            Peer::refresh(store, slot).map_err(|_| (Stage::SECURITY, 5, 0))?,
        )
    } else {
        let pairing = Bonding::start(store, slot).map_err(|_| (Stage::SECURITY, 5, 0))?;
        let secret = prepare_exchange().await?;
        let (handle, event) = connect(&mut rx, keypad, 0, Some(slot)).await?;
        let pairing = pairing
            .connected(handle, event.as_ref())
            .ok_or((Stage::CONNECT, 1, 0x10))?;
        let (link, pending) = with_timeout(
            Duration::from_secs(28),
            authenticate(&mut rx, &service, keypad, handle, secret, pairing),
        )
        .await
        .map_err(|_| (Stage::TIMEOUT, 2, keypad.timeout_detail()))??;
        if !keypad.unlock() {
            return Err((Stage::PASSKEY, 2, 0));
        }
        let session = link.bind_endpoint(endpoint).ok_or((Stage::HID, 1, 0))?;
        (handle, session, pending)
    };
    let new = pending.is_new();
    let live = Live {
        active: Cell::new(false),
        done: Cell::new(!docked() || !new),
    };
    let detail = {
        let save = live.save(&service, keypad, handle, &mut pending, store);
        type_keys(&mut rx, handle, session, &service, keypad, &live, save).await?
    };
    if detail & (typing::CORNERS | typing::EXPIRED) != 0 {
        disconnect(&mut rx, handle).await?;
    }
    let unsaved = !docked() || (new && !live.done.get());
    let mut attributes = Zeroizing::new([0; MAX_ATTRIBUTES]);
    let len = if unsaved {
        attributes_of(handle, &mut attributes)?
    } else {
        0
    };
    Ok(Completed {
        unsaved,
        pending,
        attributes,
        len,
        detail,
    })
}

pub(crate) async fn run(
    resources: Resources,
    nvic: &cortex_m::peripheral::NVIC,
    endpoint: Endpoint<'_>,
    keypad: &Keypad,
    store: &mut Bonds,
    slot: u8,
) -> Result<(Option<Completed>, Resources), Failure> {
    require_disabled()?;
    clear_keys();
    let enabled = resources
        .start(Stack::default(), Storage::Pages(BONDS), nvic)
        .map_err(startup_failure)?;
    let result = match select(
        keypad.wait_for_cancel(),
        session(endpoint, keypad, store, slot),
    )
    .await
    {
        Either::First(()) => Ok(None),
        Either::Second(Err(_)) if keypad.retry_dock_menu() => Ok(None),
        Either::Second(outcome) => outcome.map(Some),
    };
    let resources = enabled.stop(|_| {
        check::<0x11>(Stage::STOP, [0; 4])?;
        require_disabled()
    })?;
    clear_keys();
    Ok((result?, resources))
}
