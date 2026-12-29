#[cfg(feature = "left")]
mod bluetooth;
#[cfg(feature = "left")]
mod left;

use core::cell::Cell;
use embassy_futures::join::join3;
use embassy_nrf::{
    Peri, bind_interrupts,
    gpio::{Input, Output},
    peripherals, radio,
    radio::ieee802154::{Packet, Radio},
    rng::Rng,
};
use embassy_time::{Duration, Instant, Ticker};
use split_matrix::debounce::PerKey;
use split_radio::{Rows, link::Link};

bind_interrupts!(struct Irqs {
    RADIO => radio::InterruptHandler<peripherals::RADIO>;
});

fn now() -> u32 {
    Instant::now().as_millis() as u32
}

fn radio(peripheral: Peri<'static, peripherals::RADIO>) -> Radio<'static> {
    let mut radio = Radio::new(peripheral, Irqs);
    radio.set_channel(25);
    radio.set_sfd(0x63);
    radio
}

#[derive(Default)]
struct Local {
    rows: Cell<Rows>,
    mv: Cell<u16>,
}

impl Local {
    fn power(&self, usb: bool) -> split_radio::battery::Battery {
        split_radio::battery::Battery {
            mv: self.mv.get(),
            usb,
        }
    }
}

pub async fn run<const N: usize>(
    inputs: [Input<'static>; 4],
    mut columns: [Output<'static>; N],
    rng: Peri<'static, peripherals::RNG>,
    rf: Peri<'static, peripherals::RADIO>,
    #[cfg(feature = "left")] usbd: Peri<'static, peripherals::USBD>,
    #[cfg(feature = "left")] nvmc: Peri<'static, peripherals::NVMC>,
    adc: Peri<'static, peripherals::SAADC>,
) {
    const { assert!(N == 5 || N == 6) };
    let Some(key) = nice_nano_v2::device::pairing_key() else {
        return core::future::pending().await;
    };
    let mut rng = Rng::new_blocking(rng);
    rng.set_bias_correction(true);
    let mut boot = [0; 16];
    rng.blocking_fill_bytes(&mut boot);
    drop(rng);
    let link = Link::new(key, boot);
    let local = Local::default();
    let scan = async {
        let mut keys = PerKey::<4, 5>::default();
        let mut ticker = Ticker::every(Duration::from_millis(1));
        loop {
            let mut rows = [0; 4];
            for (bit, pin) in columns.iter_mut().enumerate() {
                pin.set_high();
                cortex_m::asm::delay(640);
                for (sample, input) in rows.iter_mut().zip(&inputs) {
                    *sample |= u8::from(input.is_high()) << bit;
                }
                pin.set_low();
            }
            rows[3] &= corne::thumb_mask(N);
            keys.scan(now(), rows);
            local.rows.set(keys.stable);
            ticker.next().await;
        }
    };
    #[cfg(not(feature = "left"))]
    let run = respond(radio(rf), link, &local);
    #[cfg(feature = "left")]
    let run = left::run::<N>(rf, link, &local, usbd, nvmc);
    join3(scan, nice_nano_v2::device::measure(adc, &local.mv), run).await;
}

#[cfg(not(feature = "left"))]
async fn respond(mut radio: Radio<'static>, mut link: Link, local: &Local) {
    let mut packet = Packet::new();
    loop {
        if radio.receive(&mut packet).await.is_ok()
            && usize::from(packet.len()) == size_of::<split_radio::link::Poll>()
            && let Ok(poll) = packet[..].try_into()
            && let Some(reply) = link.reply(
                poll,
                local.rows.get(),
                local.power(mcu_nrf52::usb_powered()),
            )
        {
            packet.copy_from_slice(&reply);
            let _ = radio.try_send(&mut packet).await;
        }
    }
}
