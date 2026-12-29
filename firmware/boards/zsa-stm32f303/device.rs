use crate::{
    MODEL, lighting,
    scan::Left,
    wiring::{ELECTRICAL_COLUMNS, HALF_ROWS},
};
#[cfg(feature = "rom-dfu")]
use core::mem::MaybeUninit;
use embassy_stm32::{
    bind_interrupts,
    gpio::{Input, Level, Output, Pull, Speed},
    i2c::{self, I2c},
    peripherals,
    time::Hertz,
    usb,
};
use embassy_time::{Duration, Timer};
use mcu_stm32f303::{CORE_HZ, Wire};
/// Time for a driven row to reach the columns when the right half is absent.
const SETTLE_CYCLES: u32 = CORE_HZ / 1_000_000 * 30;
const I2C_TIMEOUT: Duration = Duration::from_millis(5);
/// How long D+ is held low so the host sees the loader's device leave.
const DETACH: Duration = Duration::from_millis(20);

bind_interrupts!(struct Irqs {
    USB_LP_CAN_RX0 => usb::InterruptHandler<peripherals::USB>;
});

#[cfg(feature = "rom-dfu")]
#[unsafe(link_section = ".uninit.dfu")]
static mut DFU: MaybeUninit<u32> = MaybeUninit::uninit();

#[cfg(feature = "rom-dfu")]
const REQUEST: u32 = 0x4d4f4f4e;

#[cfg(feature = "rom-dfu")]
pub fn enter_dfu() -> ! {
    cortex_m::interrupt::disable();
    // No USB tasks or interrupts run again before reset.
    unsafe {
        let _detach = Output::new(peripherals::PA12::steal(), Level::Low, Speed::Low);
        cortex_m::asm::delay(CORE_HZ / 20);
        core::ptr::addr_of_mut!(DFU).write_volatile(MaybeUninit::new(REQUEST));
        cortex_m::peripheral::SCB::sys_reset();
    }
}

#[cfg(feature = "rom-dfu")]
core::arch::global_asm!(
    ".section .text.__pre_init, \"ax\"",
    ".global __pre_init",
    ".type __pre_init,%function",
    ".thumb_func",
    "__pre_init:",
    "ldr r0, ={marker}",
    "ldr r1, [r0]",
    "movs r2, #0",
    "str r2, [r0]",
    "ldr r2, ={request}",
    "cmp r1, r2",
    "bne 2f",
    "ldr r0, =0x1fffd800",
    "ldr r1, =0xe000ed08",
    "str r0, [r1]",
    "dsb",
    "isb",
    "ldr sp, [r0]",
    "ldr r1, [r0, #4]",
    "bx r1",
    "2: b reset_peripherals",
    ".ltorg",
    marker = sym DFU,
    request = const REQUEST,
);

// The vendor loader jumps here with whatever it left running. Before memory is set up: stop
// the loader's SysTick, mask and clear
// every interrupt it may have enabled, drop pending SysTick and PendSV, then allow interrupts
// and faults again.
#[cfg(feature = "ignition")]
core::arch::global_asm!(
    ".section .text.__pre_init, \"ax\"",
    ".global __pre_init",
    ".type __pre_init,%function",
    ".thumb_func",
    "__pre_init:",
    "b reset_peripherals",
);

core::arch::global_asm!(
    ".section .text.reset_peripherals, \"ax\"",
    ".global reset_peripherals",
    ".type reset_peripherals,%function",
    ".thumb_func",
    "reset_peripherals:",
    "movs r1, #0",
    "ldr r0, =0xe000e010",
    "str r1, [r0]",
    "msr basepri, r1",
    "mvn r1, #0",
    "ldr r0, =0xe000e180",
    "ldr r2, =0xe000e280",
    "movs r3, #8",
    "1:",
    "str r1, [r0], #4",
    "str r1, [r2], #4",
    "subs r3, #1",
    "bne 1b",
    "ldr r0, =0xe000ed04",
    "ldr r1, =0x0a000000",
    "str r1, [r0]",
    "cpsie f",
    "cpsie i",
    "bx lr",
    ".ltorg",
);

pub struct Pins {
    rows: [Output<'static>; HALF_ROWS],
    columns: [Input<'static>; ELECTRICAL_COLUMNS],
}

impl Left for Pins {
    fn drive(&mut self, row: usize, high: bool) {
        self.rows[row].set_level(high.into());
    }

    fn columns(&mut self) -> u8 {
        self.columns
            .iter()
            .enumerate()
            .fold(0, |bits, (column, pin)| {
                bits | u8::from(pin.is_high()) << column
            })
    }

    fn settle(&mut self) {
        cortex_m::asm::delay(SETTLE_CYCLES);
    }
}

pub struct Board {
    pub driver: usb::Driver<'static, peripherals::USB>,
    pub flash: embassy_stm32::Peri<'static, peripherals::FLASH>,
    pub bus: Wire,
    pub pins: Pins,
    pub status: [Output<'static>; 2],
    #[cfg(feature = "ignition")]
    pub loader_pins: (
        embassy_stm32::Peri<'static, peripherals::PA9>,
        embassy_stm32::Peri<'static, peripherals::PA8>,
    ),
    #[cfg(has_audio)]
    pub dac: embassy_stm32::dac::Dac<'static, embassy_stm32::mode::Blocking>,
}

pub async fn init() -> Board {
    let mut p = mcu_stm32f303::init_hse_8mhz();

    // D+ has a fixed pull-up, so a start from the loader looks like the same device to the
    // host until the line is held low.
    let detach = Output::new(p.PA12.reborrow(), Level::Low, Speed::Low);
    let status = [
        Output::new(p.PB5, Level::Low, Speed::Low),
        Output::new(p.PB4, Level::Low, Speed::Low),
    ];
    let pins = Pins {
        rows: [
            Output::new(p.PB10, Level::Low, Speed::Low),
            Output::new(p.PB11, Level::Low, Speed::Low),
            Output::new(p.PB12, Level::Low, Speed::Low),
            Output::new(p.PB13, Level::Low, Speed::Low),
            Output::new(p.PB14, Level::Low, Speed::Low),
            Output::new(p.PB15, Level::Low, Speed::Low),
        ],
        columns: [
            Input::new(p.PA0, Pull::Down),
            Input::new(p.PA1, Pull::Down),
            Input::new(p.PA2, Pull::Down),
            Input::new(p.PA3, Pull::Down),
            Input::new(p.PA6, Pull::Down),
            Input::new(p.PA7, Pull::Down),
            Input::new(p.PB0, Pull::Down),
        ],
    };
    let mut i2c = i2c::Config::default();
    i2c.frequency = Hertz::khz(400);
    i2c.timeout = I2C_TIMEOUT;
    let mut bus = Wire(I2c::new_blocking(p.I2C1, p.PB6, p.PB7, i2c));
    if MODEL.leds != 0 {
        lighting::shut_down(&mut bus, lighting::LEFT);
        lighting::shut_down(&mut bus, lighting::RIGHT);
    }

    Timer::after(DETACH).await;
    drop(detach);
    let driver = usb::Driver::new(p.USB, Irqs, p.PA12, p.PA11);
    Board {
        driver,
        flash: p.FLASH,
        bus,
        pins,
        status,
        #[cfg(feature = "ignition")]
        loader_pins: (p.PA9, p.PA8),
        #[cfg(has_audio)]
        dac: embassy_stm32::dac::Dac::new_blocking(p.DAC1, p.PA4, p.PA5),
    }
}
