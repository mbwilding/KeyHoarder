use super::{Events, Port, WiredNeuron, dispatch, tick};
use core::cell::RefCell;
use dygma_protocol::spi::MAX_TRANSFER;
use embassy_futures::join::join3;
use embassy_rp::{
    Peri, bind_interrupts,
    dma::{Channel, InterruptHandler},
    gpio::{Flex, Input, Pull},
    peripherals::*,
};
use embassy_time::{Duration, Instant, Ticker, Timer};
use mcu_rp2040::spi::{Peripheral, Slave, spi_pin};

bind_interrupts!(struct DmaIrqs {
    DMA_IRQ_0 => InterruptHandler<DMA_CH0>, InterruptHandler<DMA_CH1>, InterruptHandler<DMA_CH2>, InterruptHandler<DMA_CH3>;
});

pub struct Board {
    pub usb: Peri<'static, USB>,
    pub flash: Peri<'static, FLASH>,
    pub pins: Pins<'static>,
    _power_ok: Input<'static>,
}

pub fn init() -> Board {
    let p = embassy_rp::init(Default::default());
    let power_ok = Input::new(p.PIN_1, Pull::Up);
    let pins = Pins {
        spi0: p.SPI0,
        spi1: p.SPI1,
        pin_20: p.PIN_20,
        pin_23: p.PIN_23,
        pin_18: p.PIN_18,
        pin_21: p.PIN_21,
        pin_8: p.PIN_8,
        pin_11: p.PIN_11,
        pin_14: p.PIN_14,
        pin_9: p.PIN_9,
        pin_22: p.PIN_22,
        pin_10: p.PIN_10,
        dma_ch0: p.DMA_CH0,
        dma_ch1: p.DMA_CH1,
        dma_ch2: p.DMA_CH2,
        dma_ch3: p.DMA_CH3,
    };
    Board {
        usb: p.USB,
        flash: p.FLASH,
        pins,
        _power_ok: power_ok,
    }
}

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

struct Socket<'d> {
    port: Port,
    slave: Slave<'d>,
}

impl Socket<'_> {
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
                .slave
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
        slave: Slave {
            spi: Peripheral::Spi0(pins.spi0),
            cs: spi_pin(pins.pin_21, Pull::Up),
            rx: Channel::new(pins.dma_ch0, DmaIrqs),
            tx: Channel::new(pins.dma_ch1, DmaIrqs),
        },
    };
    let two = Socket {
        port: Port::Two,
        slave: Slave {
            spi: Peripheral::Spi1(pins.spi1),
            cs: spi_pin(pins.pin_9, Pull::Up),
            rx: Channel::new(pins.dma_ch2, DmaIrqs),
            tx: Channel::new(pins.dma_ch3, DmaIrqs),
        },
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
