use core::{
    future::poll_fn,
    pin::pin,
    sync::atomic::{Ordering, compiler_fence},
    task::Poll,
};
use embassy_rp::{
    Peri,
    dma::Channel,
    gpio::{Flex, Pin, Pull},
    pac::{self, dma::vals::TreqSel},
    peripherals::{SPI0, SPI1},
};

pub enum Peripheral<'d> {
    Spi0(Peri<'d, SPI0>),
    Spi1(Peri<'d, SPI1>),
}

pub fn spi_pin<'d>(pin: Peri<'d, impl Pin>, pull: Pull) -> Flex<'d> {
    let index = pin.pin() as usize;
    let mut pin = Flex::new(pin);
    pin.set_pull(pull);
    pac::IO_BANK0.gpio(index).ctrl().write(|w| w.set_funcsel(1));
    pin
}

pub struct Slave<'d> {
    pub spi: Peripheral<'d>,
    pub cs: Flex<'d>,
    pub rx: Channel<'d>,
    pub tx: Channel<'d>,
}

impl Slave<'_> {
    fn reset(&self) -> (pac::spi::Spi, TreqSel, TreqSel) {
        let reset = pac::RESETS;
        let (spi, read, write) = match self.spi {
            Peripheral::Spi0(_) => {
                reset.reset().modify(|w| w.set_spi0(true));
                reset.reset().modify(|w| w.set_spi0(false));
                while !reset.reset_done().read().spi0() {}
                (pac::SPI0, TreqSel::SPI0_RX, TreqSel::SPI0_TX)
            }
            Peripheral::Spi1(_) => {
                reset.reset().modify(|w| w.set_spi1(true));
                reset.reset().modify(|w| w.set_spi1(false));
                while !reset.reset_done().read().spi1() {}
                (pac::SPI1, TreqSel::SPI1_RX, TreqSel::SPI1_TX)
            }
        };
        spi.cpsr().write(|w| w.set_cpsdvsr(2));
        spi.cr0().write(|w| {
            w.set_dss(7);
            w.set_sph(true);
        });
        spi.cr1().write(|w| w.set_ms(true));
        (spi, read, write)
    }

    pub async fn exchange(&mut self, tx: &[u8], rx: &mut [u8], on_armed: impl FnOnce()) -> usize {
        let (spi, read, write) = self.reset();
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
}
