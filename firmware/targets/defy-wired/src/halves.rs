#![cfg(any(test, target_arch = "arm"))]

#[cfg(target_arch = "arm")]
#[path = "../../../boards/neuron-wired/sockets.rs"]
mod sockets;
#[cfg(target_arch = "arm")]
pub use sockets::{init, run};

use dygma_split_link::{controller::WiredNeuron, wired::Port};
use usb_composite::Events;

fn scan(controller: &WiredNeuron, events: &Events) {
    events.scan_rows(controller.matrix().rows(), &mut || {});
}

fn tick(controller: &mut WiredNeuron, events: &Events, now: u32) {
    controller.set_both_wired(true);
    controller.set_host_connected(events.online());
    if let Some(interval) = events.keyscan.take() {
        controller.set_keyscan_interval(interval);
    }
    controller.tick(now);
    if events.online() {
        events
            .keyboard
            .borrow_mut()
            .tick_idle(now, true, |out| events.output(out));
    }
    events.tick(now);
    scan(controller, events);
}

fn dispatch(controller: &mut WiredNeuron, events: &Events, port: Port) {
    scan(controller, events);
    while controller
        .dispatch_next_with(port, |fresh, now| {
            if fresh {
                events
                    .keyboard
                    .borrow_mut()
                    .half_connected(now, |out| events.output(out));
                events.rescan.set(true);
            } else {
                events.enable_lighting();
            }
        })
        .is_some()
    {
        scan(controller, events);
    }
}

#[cfg(test)]
mod tests;
