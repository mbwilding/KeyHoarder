#[path = "support/cable.rs"]
mod cable;

use cable::Cable;
use defy_half::Half;
use dygma_neuron_wireless::{Events, bridge::Bridge};
use dygma_protocol::{Error, Side};
use dygma_split_link::{diagnostics, wired::Port};

#[test]
fn brief_idle_rejoins_count_once_per_socket_without_blanking_or_expiry() {
    let events = Events::new();
    events.set_configured(true);
    events.display.borrow_mut().state.palette[..4].copy_from_slice(&[0, 0, 255, 0]);
    let bridge = Bridge::new(&events);
    let ports = [Port::One, Port::Two];
    let mut halves = [Side::Right, Side::Left].map(Half::new);
    let mut expected = [1, 1];
    for now in 0..500 {
        bridge.tick(now, [true; 2]);
        for (i, port) in ports.into_iter().enumerate() {
            let missed = matches!((i, now), (1, 100) | (0, 200) | (_, 300));
            let mut cable = Cable((!missed).then_some(&bridge), port, now);
            let result = halves[i].scan(&mut cable, now, [0; 5]);
            if missed {
                assert_eq!(result, Err(Error::Truncated));
                assert!(!halves[i].online());
                expected[i] += 1;
            } else {
                result.unwrap();
            }
            if now >= 60 {
                let lights = halves[i].lights();
                assert_eq!(lights.rgbw(0), [0, 0, 255, 0]);
                assert_eq!(lights.rgbw(35), [0, 0, 255, 0]);
            }
            if now % 100 == 99 {
                assert!(halves[i].online());
                let trace = diagnostics::port(port).snapshot();
                assert_eq!(trace[5], 0);
                assert_eq!(trace[7], expected[i]);
                assert_eq!(trace[8], 0);
            }
        }
    }
}
