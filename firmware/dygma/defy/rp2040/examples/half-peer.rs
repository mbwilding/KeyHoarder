use dygma_split_link::{controller::Controller, wired::Port};
use keyboard_engine::{
    delivery::Display,
    geometry::KEYS,
    keyboard::Keyboard,
    layout::{Action, Layer},
};
use std::io::{self, Read, Write};

fn main() -> io::Result<()> {
    let mut controller = Controller::default();
    let mut keyboard = Keyboard::default();
    let mut display = Display::default();
    controller.set_host_connected(true);
    controller.set_both_wired(true);
    controller.set_battery_saving(0);
    let mut keys = [0; KEYS];
    keys[0] = Action::MomentaryLayer(Layer::Numpad).code();
    keys[15] = keys[0];
    keyboard.configure_keymap(&keys);
    display.state.palette[4..12].copy_from_slice(&[255, 0, 0, 0, 0, 255, 0, 0]);
    display.state.colors.write(0, &[1; 178]).unwrap();
    display.state.colors.write(178, &[2; 178]).unwrap();
    display.state.brightness = [255; 2];
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut last = 0;
    loop {
        let mut header = [0; 6];
        if input.read(&mut header[..1])? == 0 {
            return Ok(());
        }
        input.read_exact(&mut header[1..])?;
        let now = u32::from_le_bytes(header[..4].try_into().unwrap());
        assert!(now >= last);
        last = now;
        let port = [Port::One, Port::Two][usize::from(header[4])];
        let mut request = [0; 34];
        let bytes = &mut request[..usize::from(header[5])];
        input.read_exact(bytes)?;
        controller
            .finish_lit(port, now, bytes, &mut display)
            .unwrap();
        loop {
            keyboard.tick(now);
            keyboard.scan_rows(controller.matrix().rows(), || {}, |_| {});
            display.set_layer(keyboard.top_layer());
            match controller.dispatch_next(port) {
                Some(result) => result.unwrap(),
                None => break,
            }
        }
        let response = controller.response(port);
        output.write_all(&[keyboard.top_layer(), response.len() as u8])?;
        output.write_all(&controller.matrix().rows()[0].to_le_bytes())?;
        output.write_all(response)?;
        output.flush()?;
    }
}
