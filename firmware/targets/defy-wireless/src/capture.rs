use dygma_half_loader::{
    backup::{CHUNK, SIZE, StockReader, Transport, protocol::*},
    survey::ResetLines,
};
use dygma_protocol::Side;
use embassy_futures::select::{Either, select};
use embassy_usb::{
    Builder, Config,
    class::cdc_acm::{CdcAcmClass, State},
    driver::Driver,
};

pub(crate) async fn bounded<T>(
    delay: &impl AsyncFn(u64),
    ms: u64,
    task: impl Future<Output = Result<T, ()>>,
) -> Result<T, ()> {
    match select(delay(ms), task).await {
        Either::First(()) => Err(()),
        Either::Second(result) => result,
    }
}

pub(crate) async fn expect<'d>(
    port: &mut CdcAcmClass<'d, impl Driver<'d>>,
    command: [u8; 8],
) -> Result<(), ()> {
    let mut buf = [0; 64];
    let n = port.read_packet(&mut buf).await.map_err(|_| ())?;
    if buf[..n] == command { Ok(()) } else { Err(()) }
}

pub(crate) async fn reset(
    lines: &mut impl ResetLines,
    delay: &impl AsyncFn(u64),
) -> Result<(), ()> {
    lines.pull_low();
    delay(10).await;
    lines.release();
    delay(50).await;
    lines.both_high().then_some(()).ok_or(())
}

async fn session<'d>(
    port: &mut CdcAcmClass<'d, impl Driver<'d>>,
    lines: &mut impl ResetLines,
    transport: &mut impl Transport,
    #[cfg(feature = "keyhoarder-survey")] device_addr: u32,
    delay: &impl AsyncFn(u64),
) -> Result<(), ()> {
    bounded(delay, 10000, async {
        port.wait_connection().await;
        expect(port, HELLO).await?;
        port.write_packet(&READY).await.map_err(|_| ())
    })
    .await?;
    let mut command = [0; 64];
    let n = bounded(delay, 2000, async {
        port.read_packet(&mut command).await.map_err(|_| ())
    })
    .await?;
    if command[..n] == SURVEY {
        let pair = inspect_pairing(lines, transport, delay)
            .await
            .map_err(|_| ())?;
        #[cfg(not(feature = "keyhoarder-survey"))]
        let report = dygma_half_loader::backup::pairing::Report::encode(pair);
        #[cfg(feature = "keyhoarder-survey")]
        let report =
            dygma_half_loader::backup::pairing::Report::with_gateway(pair, device_addr).ok_or(())?;
        return bounded(delay, 2000, async {
            port.write_packet(&report).await.map_err(|_| ())?;
            expect(port, STOP).await
        })
        .await;
    }
    if command[..n] != START[0] {
        return Err(());
    }
    for (i, side) in [Side::Left, Side::Right].into_iter().enumerate() {
        if i != 0 {
            bounded(delay, 2000, expect(port, START[i])).await?;
        }
        if !lines.both_high() {
            return Err(());
        }
        reset(lines, delay).await?;
        let transfer = async {
            let mut reader = StockReader::open(transport, side).map_err(|_| ())?;
            port.write_packet(&START[i]).await.map_err(|_| ())?;
            let mut out = [0; CHUNK];
            for index in 0..SIZE / CHUNK {
                bounded(delay, 2000, async {
                    let command = block(i, index);
                    expect(port, command).await?;
                    reader.read_next(&mut out).map_err(|_| ())?.ok_or(())?;
                    for packet in out.chunks(64) {
                        port.write_packet(packet).await.map_err(|_| ())?;
                    }
                    port.write_packet(&command).await.map_err(|_| ())
                })
                .await?;
            }
            Ok(())
        };
        let result = bounded(delay, 90000, transfer).await;
        reset(lines, delay).await?;
        result?;
    }
    bounded(delay, 2000, async {
        port.write_packet(&END).await.map_err(|_| ())?;
        expect(port, STOP).await
    })
    .await
}

pub struct Buffers<'d> {
    desc: [u8; 128],
    bos: [u8; 64],
    control: [u8; 64],
    state: State<'d>,
}

impl Default for Buffers<'_> {
    fn default() -> Self {
        Self {
            desc: [0; 128],
            bos: [0; 64],
            control: [0; 64],
            state: State::new(),
        }
    }
}

pub async fn run<'d, D: Driver<'d>>(
    buffers: &'d mut Buffers<'d>,
    driver: D,
    lines: &mut impl ResetLines,
    transport: &mut impl Transport,
    #[cfg(feature = "keyhoarder-survey")] device_addr: u32,
    delay: impl AsyncFn(u64),
) {
    let (mut device, mut port) = interface(buffers, driver, PRODUCT);
    let _ = select(
        device.run(),
        session(
            &mut port,
            lines,
            transport,
            #[cfg(feature = "keyhoarder-survey")]
            device_addr,
            &delay,
        ),
    )
    .await;
    device.disable().await;
}

pub(crate) fn interface<'d, D: Driver<'d>>(
    buffers: &'d mut Buffers<'d>,
    driver: D,
    name: &'static str,
) -> (embassy_usb::UsbDevice<'d, D>, CdcAcmClass<'d, D>) {
    let board = keyboards::DYGMA_DEFY;
    let mut config = Config::new(board.usb_vendor, board.usb_product);
    config.manufacturer = Some(board.usb_manufacturer);
    config.product = Some(name);
    config.self_powered = true;
    config.max_power = 500;
    let mut builder = Builder::new(
        driver,
        config,
        &mut buffers.desc,
        &mut buffers.bos,
        &mut [],
        &mut buffers.control,
    );
    let port = CdcAcmClass::new(&mut builder, &mut buffers.state, 64);
    (builder.build(), port)
}

pub async fn inspect_pairing(
    lines: &mut impl ResetLines,
    transport: &mut impl Transport,
    delay: &impl AsyncFn(u64),
) -> Result<[dygma_half_loader::backup::pairing::Pairing; 2], dygma_half_loader::survey::Fault> {
    use dygma_half_loader::{backup::pairing, survey::Fault};
    let mut inspect = async |side| {
        if !lines.both_high() {
            return Err(Fault::ResetLow);
        }
        reset(lines, delay).await.map_err(|_| Fault::ResetLow)?;
        let result = pairing::inspect(transport, side);
        reset(lines, delay).await.map_err(|_| Fault::ResetLow)?;
        result
    };
    Ok([inspect(Side::Left).await?, inspect(Side::Right).await?])
}
