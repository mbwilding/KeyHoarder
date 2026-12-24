use defy_half_loader::backup;
use defy_half_loader::survey::{self, Fault, Operation, ResetLines, Transport};
use embassy_nrf::{
    Peri, bind_interrupts,
    gpio::{Flex, OutputDrive, Pull},
    peripherals::{P0_04, P0_05, P0_28, P0_29, TWISPI0},
    twim::{self, Twim},
};
use embassy_time::{Duration, Timer};

bind_interrupts!(struct Irqs {
    TWISPI0 => twim::InterruptHandler<TWISPI0>;
});

const LIMIT: Duration = Duration::from_millis(12);

struct Wire<'a> {
    bus: Twim<'a>,
    rx: [u8; survey::INFO],
    #[cfg(feature = "half-recovery")]
    boundary: defy_half_loader::rescue::Boundary,
}

impl Wire<'_> {
    fn read(&mut self, addr: u8, out: &mut [u8]) -> Result<(), twim::Error> {
        let rx = &mut self.rx[..out.len()];
        self.bus.blocking_read_timeout(addr, rx, LIMIT)?;
        out.copy_from_slice(rx);
        Ok(())
    }
}

impl Transport for Wire<'_> {
    fn transact(&mut self, addr: u8, op: Operation<'_>) -> Result<(), Fault> {
        match op {
            Operation::ReadInfo(out) => self.read(addr, out),
            Operation::ReadSeal(out) => self.read(addr, out),
            _ => self
                .bus
                .blocking_write_timeout(addr, op.command().unwrap(), LIMIT),
        }
        .map_err(fault)
    }
}

fn fault(error: twim::Error) -> Fault {
    match error {
        twim::Error::AddressNack => Fault::Address,
        twim::Error::DataNack => Fault::Data,
        twim::Error::Timeout => Fault::Timeout,
        _ => Fault::Transfer,
    }
}

impl backup::Transport for Wire<'_> {
    fn read_block(
        &mut self,
        request: backup::Request,
        out: &mut [u8; backup::CHUNK],
    ) -> Result<(), Fault> {
        let addr = request.address();
        self.transact(addr, Operation::Read)?;
        self.bus
            .blocking_write_timeout(addr, &request.region(), LIMIT)
            .map_err(fault)?;
        self.bus
            .blocking_read_timeout(addr, out, Duration::from_millis(36))
            .map_err(fault)
    }
}

pub struct Lines<'a>([Flex<'a>; 2]);

#[cfg(feature = "half-recovery")]
impl<'a> Lines<'a> {
    pub fn new(one: Peri<'a, P0_28>, two: Peri<'a, P0_29>) -> Self {
        let mut lines = Self([Flex::new(one), Flex::new(two)]);
        lines.release();
        lines
    }

    pub fn levels(&self) -> [bool; 2] {
        self.0.each_ref().map(Flex::is_high)
    }
}

impl ResetLines for Lines<'_> {
    fn both_high(&self) -> bool {
        self.0.iter().all(Flex::is_high)
    }
    fn pull_low(&mut self) {
        for line in &mut self.0 {
            line.set_low();
            line.set_as_output(OutputDrive::Standard0Disconnect1);
        }
    }
    fn release(&mut self) {
        for line in &mut self.0 {
            line.set_as_input(Pull::None);
        }
    }
}

#[cfg(feature = "half-probe")]
pub async fn run<'a>(
    twi: Peri<'a, TWISPI0>,
    sda: Peri<'a, P0_04>,
    scl: Peri<'a, P0_05>,
    one: Peri<'a, P0_28>,
    two: Peri<'a, P0_29>,
) -> [u8; survey::SIZE] {
    let mut lines = Lines([Flex::new(one), Flex::new(two)]);
    lines.release();
    survey::at_boot(
        &mut lines,
        async |ms| Timer::after_millis(ms).await,
        || {
            let mut config = twim::Config::default();
            config.sda_high_drive = true;
            config.scl_high_drive = true;
            let mut tx = [0; 8];
            let mut wire = Wire {
                bus: Twim::new(twi, Irqs, sda, scl, config, &mut tx),
                rx: [0; survey::INFO],
                #[cfg(feature = "half-recovery")]
                boundary: defy_half_loader::rescue::Boundary::new(dygma_protocol::Side::Right),
            };
            survey::pair(&mut wire)
        },
    )
    .await
}

#[cfg(all(feature = "half-capture", not(feature = "half-probe")))]
pub async fn capture<'a, V: embassy_nrf::usb::vbus_detect::VbusDetect + 'a>(
    driver: embassy_nrf::usb::Driver<'a, V>,
    twi: Peri<'a, TWISPI0>,
    sda: Peri<'a, P0_04>,
    scl: Peri<'a, P0_05>,
    pins: (Peri<'a, P0_28>, Peri<'a, P0_29>),
    #[cfg(feature = "half-recovery")] target: dygma_protocol::Recovery,
    #[cfg(feature = "half-recovery")] enter_loader: impl Future<Output = ()>,
) {
    let (one, two) = pins;
    let mut lines = Lines([Flex::new(one), Flex::new(two)]);
    lines.release();
    let mut config = twim::Config::default();
    config.sda_high_drive = true;
    config.scl_high_drive = true;
    let mut tx = [0; 8];
    let mut wire = Wire {
        bus: Twim::new(twi, Irqs, sda, scl, config, &mut tx),
        rx: [0; survey::INFO],
        #[cfg(feature = "half-recovery")]
        boundary: defy_half_loader::rescue::Boundary::new(dygma_protocol::Side::Right),
    };
    #[cfg(not(feature = "half-recovery"))]
    use dygma_neuron_wireless::capture as service;
    #[cfg(feature = "half-recovery")]
    use dygma_neuron_wireless::recovery as service;
    service::run(
        &mut Default::default(),
        driver,
        &mut lines,
        &mut wire,
        #[cfg(all(feature = "keyhoarder-survey", not(feature = "half-recovery")))]
        embassy_nrf::pac::FICR.deviceaddr(0).read(),
        #[cfg(feature = "half-recovery")]
        target,
        async |ms| Timer::after_millis(ms).await,
        #[cfg(feature = "half-recovery")]
        enter_loader,
    )
    .await;
}

#[cfg(feature = "half-recovery")]
impl dygma_neuron_wireless::recovery::ScannerBus for Wire<'_> {
    fn select_side(&mut self, side: dygma_protocol::Side) {
        self.boundary = defy_half_loader::rescue::Boundary::new(side);
    }

    #[cfg(feature = "paged-recovery")]
    fn authorise(
        &mut self,
        side: dygma_protocol::Side,
        plan: &defy_half_loader::paged::Approval,
    ) -> Result<(), defy_half_loader::Error> {
        self.boundary = defy_half_loader::rescue::Boundary::rehearsal(side, plan);
        Ok(())
    }
}

#[cfg(feature = "half-recovery")]
impl defy_half_loader::Bus for Wire<'_> {
    fn write(&mut self, addr: u8, bytes: &[u8]) -> Result<(), defy_half_loader::Error> {
        use defy_half_loader::Error;
        self.boundary.check(addr, bytes)?;
        self.bus
            .blocking_write_timeout(addr, bytes, Duration::from_millis(300))
            .map_err(|_| Error::Transfer)
    }

    fn read_exact(&mut self, addr: u8, out: &mut [u8]) -> Result<(), defy_half_loader::Error> {
        use defy_half_loader::Error;
        self.boundary.check_read(addr, out.len())?;
        self.bus
            .blocking_read_timeout(addr, out, Duration::from_millis(300))
            .map_err(|_| Error::Transfer)
    }
}
