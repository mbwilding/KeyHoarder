use core::cell::Cell;
use embassy_nrf::{
    Peri, bind_interrupts,
    gpio::{Level, Output, OutputDrive},
    interrupt::{InterruptExt, Priority},
    peripherals, saadc,
};
use keyboard_links::pairing;

bind_interrupts!(struct Irqs {
    SAADC => saadc::InterruptHandler;
});

pub type MatrixPins = hardware_profiles::MatrixPins<Peri<'static, embassy_nrf::gpio::AnyPin>>;

pub struct Board {
    pub external_power: ExternalPower,
    pub display: DisplayPins,
    pub rng: Peri<'static, peripherals::RNG>,
    pub radio: Peri<'static, peripherals::RADIO>,
    pub usbd: Peri<'static, peripherals::USBD>,
    pub nvmc: Peri<'static, peripherals::NVMC>,
    pub saadc: Peri<'static, peripherals::SAADC>,
}

pub struct ExternalPower(Peri<'static, peripherals::P0_13>);

impl ExternalPower {
    pub async fn enable(self) -> Output<'static> {
        let enable = Output::new(self.0, Level::High, OutputDrive::Standard);
        embassy_time::Timer::after_millis(50).await;
        enable
    }
}

pub struct DisplayPins {
    pub cs: Peri<'static, peripherals::P0_06>,
    pub mosi: Peri<'static, peripherals::P0_17>,
    pub sck: Peri<'static, peripherals::P0_20>,
    pub twispi1: Peri<'static, peripherals::TWISPI1>,
}

pub fn init() -> (MatrixPins, Board) {
    let p = embassy_nrf::init(mcu_nrf52::config());
    let matrix = MatrixPins {
        d4: p.P0_22.into(),
        d5: p.P0_24.into(),
        d6: p.P1_00.into(),
        d7: p.P0_11.into(),
        d14: p.P1_11.into(),
        d15: p.P1_13.into(),
        d18: p.P1_15.into(),
        d19: p.P0_02.into(),
        d20: p.P0_29.into(),
        d21: p.P0_31.into(),
    };
    (
        matrix,
        Board {
            external_power: ExternalPower(p.P0_13),
            display: DisplayPins {
                twispi1: p.TWISPI1,
                cs: p.P0_06,
                mosi: p.P0_17,
                sck: p.P0_20,
            },
            rng: p.RNG,
            radio: p.RADIO,
            usbd: p.USBD,
            nvmc: p.NVMC,
            saadc: p.SAADC,
        },
    )
}

pub fn enter_loader() -> ! {
    embassy_nrf::pac::POWER
        .gpregret()
        .write(|w| w.set_gpregret(0x57));
    cortex_m::peripheral::SCB::sys_reset()
}

#[allow(unsafe_code)]
pub fn pairing_key() -> Option<&'static [u8; 32]> {
    // The installer owns this read-only page beyond the settings and Bluetooth bonds.
    let record = unsafe { &*(crate::PAIRING as *const [u8; pairing::SIZE]) };
    pairing::read(record)
}

pub async fn measure(adc: Peri<'static, peripherals::SAADC>, mv: &Cell<u16>) {
    let mut config = saadc::Config::default();
    config.oversample = saadc::Oversample::Over16x;
    let mut channel = saadc::ChannelConfig::single_ended(saadc::VddhDiv5Input);
    channel.time = saadc::Time::_40US;
    embassy_nrf::interrupt::SAADC.set_priority(Priority::P6);
    let mut adc = saadc::Saadc::new(adc, Irqs, config, [channel]);
    adc.calibrate().await;
    loop {
        let mut raw = [0; 1];
        adc.sample(&mut raw).await;
        mv.set(crate::millivolts(raw[0]));
        embassy_time::Timer::after_secs(10).await;
    }
}
