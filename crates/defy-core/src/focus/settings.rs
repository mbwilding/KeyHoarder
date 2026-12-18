use super::Reply;

struct Scalar {
    name: &'static str,
    initial: u16,
    min: u16,
    max: u16,
}

const fn scalar(name: &'static str, initial: u16, min: u16, max: u16) -> Scalar {
    Scalar {
        name,
        initial,
        min,
        max,
    }
}

const FIELDS: &[Scalar] = &[
    scalar("combos.window", 10, 5, 500),
    scalar("combos.idleTime", 100, 0, 1000),
    scalar("capsword.enabled", 1, 0, 1),
    scalar("capsword.timeout", 5000, 0, 30000),
    scalar("capsword.continuation", 7, 0, 7),
    scalar("autoshift.enabled", 1, 0, 1),
    scalar("autoshift.timeout", 175, 50, 2000),
    scalar("qukeys.holdTimeout", 250, 0, 65535),
    scalar("qukeys.overlapThreshold", 80, 0, 100),
    scalar("qukeys.minimumHoldTime", 50, 0, 255),
    scalar("qukeys.minimumPriorInterval", 75, 0, 255),
    scalar("superkeys.waitfor", 500, 0, 65535),
    scalar("superkeys.timeout", 144, 0, 65535),
    scalar("superkeys.repeat", 20, 0, 255),
    scalar("superkeys.holdstart", 236, 0, 65535),
    scalar("superkeys.overlap", 80, 0, 100),
    scalar("led.brightness", 128, 0, 255),
    scalar("led.brightnessUG", 128, 0, 255),
    scalar("led.brightness.wireless", 64, 0, 255),
    scalar("led.brightnessUG.wireless", 64, 0, 255),
    scalar("led.fade", 0, 0, 255),
    scalar("idleleds.true_sleep", 0, 0, 1),
    scalar("idleleds.true_sleep_time", 600, 0, 65535),
    scalar("idleleds.time_limit", 300, 0, 65535),
    scalar("idleleds.wireless", 60, 0, 65535),
    scalar("mouse.speed", 1, 0, 255),
    scalar("mouse.speedDelay", 1, 0, 65535),
    scalar("mouse.accelSpeed", 1, 0, 255),
    scalar("mouse.accelDelay", 64, 0, 65535),
    scalar("mouse.wheelSpeed", 1, 0, 255),
    scalar("mouse.wheelDelay", 50, 0, 65535),
    scalar("mouse.speedLimit", 127, 0, 255),
    scalar("wireless.battery.savingMode", 0, 0, 255),
    scalar("wireless.rf.power", 0, 0, 255),
    scalar("wireless.rf.channelHop", 0, 0, 255),
    scalar("led.mode", 0, 0, 255),
];

pub(super) struct Settings {
    values: [u16; FIELDS.len()],
    pub(super) combos: [u16; 289],
    pub(super) superkeys: [u16; 774],
    pub(super) macros: [u8; 2048],
    palette: [u8; 64],
    colors: [u8; 1780],
    leds: [[u8; 3]; 178],
}

impl Default for Settings {
    fn default() -> Self {
        let mut combos = [0; 289];
        for item in combos[1..].as_chunks_mut::<9>().0 {
            item[..6].fill(255);
        }
        Self {
            values: core::array::from_fn(|i| FIELDS[i].initial),
            combos,
            superkeys: [0; 774],
            macros: [0; 2048],
            palette: [0; 64],
            colors: [0; 1780],
            leds: [[0; 3]; 178],
        }
    }
}

fn bytes(dst: &mut [u8], args: &[u16], max: u16, out: &mut Reply) -> bool {
    if args.is_empty() {
        out.values(dst.iter().copied());
    } else {
        if args.len() != dst.len() || args.iter().any(|&v| v > max) {
            return false;
        }
        for (d, &v) in dst.iter_mut().zip(args) {
            *d = v as u8;
        }
    }
    true
}

impl Settings {
    pub(super) fn value(&self, name: &str) -> u16 {
        self.values[FIELDS.iter().position(|f| f.name == name).unwrap()]
    }

    pub(super) fn handles(name: &str) -> bool {
        matches!(
            name,
            "combos.map"
                | "superkeys.map"
                | "macros.map"
                | "macros.memory"
                | "palette"
                | "colormap.map"
                | "led.theme"
                | "led.at"
                | "led.setAll"
        ) || FIELDS.iter().any(|f| f.name == name)
    }

    pub(super) fn command(&mut self, name: &str, args: &[u16], out: &mut Reply) -> bool {
        match name {
            "combos.map" if args.is_empty() => out.values(self.combos.iter().copied()),
            "combos.map" if args.len() == 289 && args[0] <= 32 => {
                for c in args[1..].as_chunks::<9>().0 {
                    if c[..6].iter().any(|&p| p >= 80 && p != 255) || c[6] > 255 || c[7] > 255 {
                        return false;
                    }
                }
                self.combos.copy_from_slice(args);
            }
            "superkeys.map" if args.is_empty() => out.values(self.superkeys.iter().copied()),
            "superkeys.map" if args.len() <= self.superkeys.len() => {
                self.superkeys[..args.len()].copy_from_slice(args);
            }
            "macros.memory" if args.is_empty() => out.number(self.macros.len() as u16),
            "macros.map" if !args.is_empty() => {
                return bytes(&mut self.macros[..args.len()], args, 255, out);
            }
            "macros.map" => return bytes(&mut self.macros, args, 255, out),
            "palette" => return bytes(&mut self.palette, args, 255, out),
            "colormap.map" => return bytes(&mut self.colors, args, 15, out),
            "led.theme" => return bytes(self.leds.as_flattened_mut(), args, 255, out),
            "led.at" if !args.is_empty() && (args[0] as usize) < self.leds.len() => {
                return bytes(&mut self.leds[args[0] as usize], &args[1..], 255, out);
            }
            "led.setAll" if args.len() == 3 && args.iter().all(|&v| v <= 255) => {
                self.leds.fill(core::array::from_fn(|i| args[i] as u8))
            }
            _ => {
                let Some(i) = FIELDS.iter().position(|f| f.name == name) else {
                    return false;
                };
                let f = &FIELDS[i];
                match args {
                    [] => out.number(self.values[i]),
                    &[v] if (f.min..=f.max).contains(&v) => self.values[i] = v,
                    &[lo, hi]
                        if name.starts_with("mouse.")
                            && name.ends_with("Delay")
                            && lo <= 255
                            && hi <= 255 =>
                    {
                        self.values[i] = lo | (hi << 8)
                    }
                    _ => return false,
                }
            }
        }
        true
    }
}
