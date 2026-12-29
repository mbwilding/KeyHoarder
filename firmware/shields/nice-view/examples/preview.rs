use keyboard_links::{Host, Status, Telemetry};
use nice_view::{DisplayMode, Frame, View};

fn main() {
    let mode = if std::env::args().nth(1).as_deref() == Some("light") {
        DisplayMode::Light
    } else {
        DisplayMode::Dark
    };
    let time = std::env::args().nth(2).map(|ms| ms.parse::<u64>().unwrap());
    let mut halves = Telemetry::default();
    halves.left.level = Some(81);
    halves.left.millivolts = 4010;
    let host = Status {
        host: Host::Bluetooth {
            slot: 0,
            rssi_dbm: Some(-59),
        },
        online: true,
        layer: 3,
        layer_name: *b"System\0\0\0\0\0\0",
        locks: 0,
        halves,
    };
    let screens = [
        View::Host(host),
        View::Right {
            signal_percent: Some(78),
            level: Some(68),
            millivolts: 3910,
            usb: false,
        },
        View::Slots([true, true, false, false, false]),
        View::Unpaired,
    ]
    .map(|view| {
        let mut image = Frame::WHITE;
        view.render_at(&mut image, mode, time.unwrap_or(0));
        image
    });

    let screens = if time.is_some() {
        &screens[..2]
    } else {
        &screens[..]
    };
    println!("P1\n{} 172", 80 * screens.len());
    for y in 0..172 {
        for frame in screens {
            for x in 0..80 {
                let dark = if (6..74).contains(&x) && (6..166).contains(&y) {
                    !frame.white(165 - y, x - 6)
                } else {
                    (4..76).contains(&x) && (4..168).contains(&y)
                };
                print!("{} ", u8::from(dark));
            }
            println!();
        }
    }
}
