use super::*;
use core::convert::Infallible;
use dygma_neuron_wireless::{
    bluetooth::configuration::Channel,
    bluetooth_settings::{self, Storage},
};
use embassy_sync::{
    blocking_mutex::raw::{CriticalSectionRawMutex, NoopRawMutex},
    channel,
    signal::Signal,
};
use embedded_storage_async::nor_flash::{
    ErrorType, NorFlash, NorFlashErrorKind as Error, ReadNorFlash,
};
use keyboard_settings::Configuration;

pub(super) struct Pipe<'a> {
    session: Cell<Option<Channel<'a>>>,
    handle: u16,
    input: u16,
    output: u16,
    cccd: u16,
    enabled: Cell<bool>,
    frames: channel::Channel<NoopRawMutex, [u8; 20], 36>,
    credit: Signal<NoopRawMutex, ()>,
}

impl<'a> Pipe<'a> {
    pub(super) fn new(session: &Session<'a>, service: &Service, handle: u16) -> Self {
        let (input, output) = service.config_handles();
        Self {
            session: Cell::new(
                session
                    .configuration()
                    .filter(|_| DEVICES.load(Ordering::Acquire)),
            ),
            handle,
            input: input.value,
            output,
            cccd: input.cccd,
            enabled: Cell::new(saved::subscription(handle, input.cccd).unwrap_or(false)),
            frames: channel::Channel::new(),
            credit: Signal::new(),
        }
    }
    pub(super) fn accept(&self, p: &[u8]) {
        if p[4..6] != self.handle.to_le_bytes() {
            return;
        }
        if p[..2] == [0x57, 0] {
            self.credit.signal(());
            return;
        }
        if p[..2] != [0x50, 0]
            || p.len() < 18
            || !matches!(p[12], 1 | 2)
            || p[13..16] != [0; 3]
            || usize::from(u16::from_le_bytes([p[16], p[17]])) != p.len() - 18
        {
            return;
        }
        let attr = u16::from_le_bytes([p[6], p[7]]);
        if attr == self.cccd {
            self.enabled.set(p[18..] == [1, 0]);
            self.credit.signal(());
        } else if attr == self.output
            && self.enabled.get()
            && let Ok(frame) = p[18..].try_into()
        {
            let _ = self.frames.try_send(frame);
        }
    }
    pub(super) async fn run(&self) -> Infallible {
        let Some(mut channel) = self.session.take() else {
            match core::future::pending::<Infallible>().await {}
        };
        let mut settings = Configuration::new();
        let Some(mut storage) = Storage::load_for(Flash::<false>, &mut settings, docked()).await
        else {
            match core::future::pending::<Infallible>().await {}
        };
        loop {
            let mut message = match select(self.frames.receive(), channel.next_event()).await {
                Either::First(frame) => {
                    if !self.enabled.get() {
                        continue;
                    }
                    let Ok(Some(message)) =
                        channel.receive(&frame, &mut settings, &mut storage).await
                    else {
                        continue;
                    };
                    message
                }
                Either::Second(message) => message,
            };
            loop {
                for frame in message.reports() {
                    while self.enabled.get() {
                        match notify(self.handle, self.input, &frame) {
                            Ok(()) => break,
                            Err(19) => self.credit.wait().await,
                            Err(_) => {
                                self.enabled.set(false);
                                break;
                            }
                        }
                    }
                }
                if !self.enabled.get() || !message.advance(&settings) {
                    break;
                }
            }
        }
    }
}

pub(super) async fn finish() {
    while ACTIVE.load(Ordering::Acquire) {
        let mut event = 0u32;
        match unsafe { svc::<0x4b>(output(&mut event), 0, 0, 0) } {
            Ok(()) => complete(event),
            _ => Timer::after_millis(1).await,
        }
    }
}
fn permitted<const PEERS: bool>(at: u32, len: usize) -> bool {
    if PEERS {
        return super::super::super::bonds_writable(at, len);
    }
    !docked() && bluetooth_settings::permitted(at, len)
}

/// Writes through S140 while it is running. `PEERS` selects the saved hosts instead of settings.
struct Flash<const PEERS: bool>;
static RESULT: Signal<CriticalSectionRawMutex, bool> = Signal::new();
static ACTIVE: AtomicBool = AtomicBool::new(false);
static mut BUFFER: [u32; 64] = [0; 64];

pub(super) fn complete(event: u32) {
    if let Some(success) = dygma_neuron_wireless::bluetooth_settings::flash_result(event)
        && ACTIVE.swap(false, Ordering::AcqRel)
    {
        RESULT.signal(success);
    }
}

async fn operation<const ID: u8>(at: u32, src: u32, count: u32) -> Result<(), Error> {
    RESULT.reset();
    unsafe { svc::<ID>(at, src, count, 0) }.map_err(|_| Error::Other)?;
    ACTIVE.store(true, Ordering::Release);
    RESULT.wait().await.then_some(()).ok_or(Error::Other)
}

impl<const PEERS: bool> ErrorType for Flash<PEERS> {
    type Error = Error;
}
impl<const PEERS: bool> ReadNorFlash for Flash<PEERS> {
    const READ_SIZE: usize = 1;
    fn capacity(&self) -> usize {
        512 * 1024
    }
    async fn read(&mut self, at: u32, out: &mut [u8]) -> Result<(), Error> {
        let readable = if docked() && !PEERS {
            bluetooth_settings::readable
        } else {
            permitted::<PEERS>
        };
        if !readable(at, out.len()) {
            return Err(Error::OutOfBounds);
        }
        unsafe { ptr::copy_nonoverlapping(at as *const u8, out.as_mut_ptr(), out.len()) };
        Ok(())
    }
}
impl<const PEERS: bool> NorFlash for Flash<PEERS> {
    const WRITE_SIZE: usize = 4;
    const ERASE_SIZE: usize = 4096;
    async fn erase(&mut self, from: u32, to: u32) -> Result<(), Error> {
        if from >= to
            || !(from | to).is_multiple_of(4096)
            || !permitted::<PEERS>(from, (to - from) as usize)
        {
            return Err(Error::OutOfBounds);
        }
        for page in from / 4096..to / 4096 {
            if !permitted::<PEERS>(page * 4096, 4096) || ACTIVE.load(Ordering::Acquire) {
                return Err(Error::Other);
            }
            operation::<0x28>(page, 0, 0).await?;
        }
        Ok(())
    }
    async fn write(&mut self, at: u32, bytes: &[u8]) -> Result<(), Error> {
        if !at.is_multiple_of(4)
            || !bytes.len().is_multiple_of(4)
            || bytes.len() > 256
            || !permitted::<PEERS>(at, bytes.len())
            || ACTIVE.load(Ordering::Acquire)
        {
            return Err(Error::Other);
        }
        let buffer = (&raw mut BUFFER).cast::<u8>();
        unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, bytes.len()) };
        operation::<0x29>(at, buffer as u32, bytes.len() as u32 / 4).await
    }
}

/// Keeps one copy of the pairing writer for S140 on and off.
#[cfg_attr(feature = "radio-guest", expect(dead_code))]
pub(crate) enum Pages<F> {
    Direct(F),
    Live,
}

impl<F: NorFlash<Error = Error>> ErrorType for Pages<F> {
    type Error = Error;
}
impl<F: NorFlash<Error = Error>> ReadNorFlash for Pages<F> {
    const READ_SIZE: usize = 1;
    fn capacity(&self) -> usize {
        512 * 1024
    }
    async fn read(&mut self, at: u32, out: &mut [u8]) -> Result<(), Error> {
        match self {
            Self::Direct(flash) => flash.read(at, out).await,
            Self::Live => Flash::<true>.read(at, out).await,
        }
    }
}
impl<F: NorFlash<Error = Error>> NorFlash for Pages<F> {
    const WRITE_SIZE: usize = 4;
    const ERASE_SIZE: usize = 4096;
    async fn erase(&mut self, from: u32, to: u32) -> Result<(), Error> {
        match self {
            Self::Direct(flash) => flash.erase(from, to).await,
            Self::Live => Flash::<true>.erase(from, to).await,
        }
    }
    async fn write(&mut self, at: u32, bytes: &[u8]) -> Result<(), Error> {
        match self {
            Self::Direct(flash) => flash.write(at, bytes).await,
            Self::Live => Flash::<true>.write(at, bytes).await,
        }
    }
}
