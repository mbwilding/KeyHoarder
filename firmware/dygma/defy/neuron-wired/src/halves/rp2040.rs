use super::{Events, Port, WiredNeuron, dispatch, tick};
use core::{
    cell::RefCell,
    future::poll_fn,
    pin::pin,
    sync::atomic::{Ordering, compiler_fence},
    task::Poll,
};
use dygma_protocol::spi::MAX_TRANSFER;
use embassy_futures::join::join3;
use embassy_rp::{
    Peri, bind_interrupts,
    dma::{Channel, InterruptHandler},
    gpio::{Flex, Pin, Pull},
    pac::{self, dma::vals::TreqSel, spi::Spi},
    peripherals::*,
};
use embassy_time::{Duration, Instant, Ticker, Timer};

bind_interrupts!(struct DmaIrqs {
    DMA_IRQ_0 => InterruptHandler<DMA_CH0>, InterruptHandler<DMA_CH1>, InterruptHandler<DMA_CH2>, InterruptHandler<DMA_CH3>;
});

pub struct Pins<'d> {
    pub spi0: Peri<'d, SPI0>,
    pub spi1: Peri<'d, SPI1>,
    pub pin_20: Peri<'d, PIN_20>,
    pub pin_23: Peri<'d, PIN_23>,
    pub pin_18: Peri<'d, PIN_18>,
    pub pin_21: Peri<'d, PIN_21>,
    pub pin_8: Peri<'d, PIN_8>,
    pub pin_11: Peri<'d, PIN_11>,
    pub pin_14: Peri<'d, PIN_14>,
    pub pin_9: Peri<'d, PIN_9>,
    pub pin_22: Peri<'d, PIN_22>,
    pub pin_10: Peri<'d, PIN_10>,
    pub dma_ch0: Peri<'d, DMA_CH0>,
    pub dma_ch1: Peri<'d, DMA_CH1>,
    pub dma_ch2: Peri<'d, DMA_CH2>,
    pub dma_ch3: Peri<'d, DMA_CH3>,
}

fn spi_pin<'d>(pin: Peri<'d, impl Pin>, pull: Pull) -> Flex<'d> {
    let index = pin.pin() as usize;
    let mut pin = Flex::new(pin);
    pin.set_pull(pull);
    pac::IO_BANK0.gpio(index).ctrl().write(|w| w.set_funcsel(1));
    pin
}

struct Socket<'d> {
    port: Port,
    spi: Spi,
    cs: Flex<'d>,
    rx: Channel<'d>,
    tx: Channel<'d>,
}

impl Socket<'_> {
    fn reset(&self) {
        let reset = pac::RESETS;
        match self.port {
            Port::One => {
                reset.reset().modify(|w| w.set_spi0(true));
                reset.reset().modify(|w| w.set_spi0(false));
                while !reset.reset_done().read().spi0() {}
            }
            Port::Two => {
                reset.reset().modify(|w| w.set_spi1(true));
                reset.reset().modify(|w| w.set_spi1(false));
                while !reset.reset_done().read().spi1() {}
            }
        }
        self.spi.cpsr().write(|w| w.set_cpsdvsr(2));
        self.spi.cr0().write(|w| {
            w.set_dss(7);
            w.set_sph(true);
        });
        self.spi.cr1().write(|w| w.set_ms(true));
    }

    async fn exchange(&mut self, tx: &[u8], rx: &mut [u8], on_armed: impl FnOnce()) -> usize {
        self.reset();
        let (read, write) = match self.port {
            Port::One => (TreqSel::SPI0_RX, TreqSel::SPI0_TX),
            Port::Two => (TreqSel::SPI1_RX, TreqSel::SPI1_TX),
        };
        let spi = self.spi;
        let count = self.rx.regs().trans_count();
        let data = spi.dr().as_ptr().cast::<u8>();
        let len = rx.len();
        // Both buffers are pinned in the task's RAM until both DMA guards are dropped.
        let read = unsafe { self.rx.read(data, rx, read, false) };
        let write = unsafe { self.tx.write(tx, data, write, false) };
        spi.dmacr().write(|w| {
            w.set_rxdmae(true);
            w.set_txdmae(true);
        });

        let mut edge = pin!(self.cs.wait_for_rising_edge());
        let mut on_armed = Some(on_armed);
        poll_fn(|cx| {
            if edge.as_mut().poll(cx).is_ready() {
                return Poll::Ready(());
            }
            if let Some(dispatch) = on_armed.take() {
                spi.cr1().modify(|w| w.set_sse(true));
                dispatch();
            }
            Poll::Pending
        })
        .await;

        spi.cr1().modify(|w| w.set_sse(false));
        spi.dmacr().write(|_| {});
        drop((read, write));
        compiler_fence(Ordering::SeqCst);
        len - count.read() as usize
    }

    async fn run(mut self, controller: &RefCell<WiredNeuron>, events: &Events) {
        let mut tx = [0; MAX_TRANSFER];
        let mut rx = [0; MAX_TRANSFER + 1];
        loop {
            let len = {
                let controller = controller.borrow();
                let reply = controller.response(self.port);
                tx[..reply.len()].copy_from_slice(reply);
                reply.len()
            };
            let port = self.port;
            let n = self
                .exchange(&tx[..len], &mut rx, || {
                    dispatch(&mut controller.borrow_mut(), events, port);
                })
                .await;
            if (2..=MAX_TRANSFER).contains(&n) {
                let _ = controller.borrow_mut().finish_lit(
                    port,
                    now(),
                    &rx[..n],
                    &mut events.display.borrow_mut(),
                );
            }
        }
    }
}

fn now() -> u32 {
    Instant::now().as_millis() as u32
}

pub async fn run(events: &Events, pins: Pins<'_>) {
    let mut resets = [Flex::new(pins.pin_22), Flex::new(pins.pin_10)];
    for pin in &mut resets {
        pin.set_low();
        pin.set_as_output();
    }
    Timer::after_millis(10).await;
    let _signals = [
        spi_pin(pins.pin_20, Pull::None),
        spi_pin(pins.pin_23, Pull::None),
        spi_pin(pins.pin_18, Pull::None),
        spi_pin(pins.pin_8, Pull::None),
        spi_pin(pins.pin_11, Pull::None),
        spi_pin(pins.pin_14, Pull::None),
    ];
    let one = Socket {
        port: Port::One,
        spi: pac::SPI0,
        cs: spi_pin(pins.pin_21, Pull::Up),
        rx: Channel::new(pins.dma_ch0, DmaIrqs),
        tx: Channel::new(pins.dma_ch1, DmaIrqs),
    };
    let two = Socket {
        port: Port::Two,
        spi: pac::SPI1,
        cs: spi_pin(pins.pin_9, Pull::Up),
        rx: Channel::new(pins.dma_ch2, DmaIrqs),
        tx: Channel::new(pins.dma_ch3, DmaIrqs),
    };
    for pin in &mut resets {
        pin.set_as_input();
        pin.set_pull(Pull::Up);
    }
    let controller = RefCell::new(WiredNeuron::default());
    let service = async {
        let mut ticker = Ticker::every(Duration::from_millis(1));
        loop {
            tick(&mut controller.borrow_mut(), events, now());
            ticker.next().await;
        }
    };
    join3(
        one.run(&controller, events),
        two.run(&controller, events),
        service,
    )
    .await;
}
