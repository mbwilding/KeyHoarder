#![allow(unexpected_cfgs)]
#[path = "../../official/dygma-focus/crates/focus/src/api.rs"]
pub mod api;
#[path = "../../official/dygma-focus/crates/focus/src/color.rs"]
pub mod color;
#[path = "../../official/dygma-focus/crates/focus/src/enums.rs"]
pub mod enums;
#[path = "../../official/dygma-focus/crates/focus/src/errors.rs"]
pub mod errors;
#[path = "../../official/dygma-focus/crates/focus/src/hardware/mod.rs"]
pub mod hardware;
#[path = "../../official/dygma-focus/crates/focus/src/helpers.rs"]
pub mod helpers;
#[path = "../../official/dygma-focus/crates/focus/src/prelude.rs"]
pub mod prelude;
#[path = "../../official/dygma-focus/crates/focus/src/settings.rs"]
pub mod settings;
pub const MAX_LAYERS: u8 = 9;
pub mod platform {
    pub mod posix {
        #[derive(Default)]
        pub struct Focus {
            pub(crate) serial: crate::Loopback,
            pub(crate) response_buffer: Vec<u8>,
        }
    }
}
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
};
#[derive(Default)]
struct Loopback {
    app: defy_core::focus::Focus,
    incoming: VecDeque<u8>,
    cmd: Vec<u8>,
    calls: Vec<String>,
    mtu: usize,
}
impl Write for Loopback {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        for &b in data {
            self.cmd.push(b);
            if let Some(frame) = self.app.push(b) {
                self.incoming.extend(frame);
                let command = String::from_utf8(std::mem::take(&mut self.cmd)).unwrap();
                self.calls
                    .push(command.split_whitespace().next().unwrap_or("").to_owned());
            }
        }
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
impl Read for Loopback {
    fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
        let n = self.incoming.len().min(data.len()).min(self.mtu);
        if n == 0 {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.incoming.read(&mut data[..n])
    }
}
#[cfg(test)]
mod integration {
    use crate::prelude::*;
    fn start(mtu: usize) -> Focus {
        let mut f = Focus::default();
        f.serial.app.set_device_id([0x12345678, 0x90abcdef]);
        f.serial.mtu = mtu;
        f
    }
    #[test]
    fn queries_and_live_state() {
        let mut f = start(7);
        assert!(!f.settings_valid().unwrap());
        assert_eq!(f.macros_memory().unwrap(), 2048);
        assert_eq!(f.hardware_version_get().unwrap(), "Defy-wireless");
        f.layer_move_to(2).unwrap();
        f.layer_activate(3).unwrap();
        assert!(f.layer_is_active(3).unwrap());
        assert_eq!(&f.layer_state().unwrap()[..4], &[false, false, true, true]);
        f.layer_deactivate(Some(3)).unwrap();
        assert!(!f.layer_is_active(3).unwrap());
        assert!(f.layer_is_active(2).unwrap());
        let colour = crate::color::RGB {
            r: 5,
            g: 70,
            b: 255,
        };
        f.led_at_set(12, &colour).unwrap();
        assert_eq!(f.led_at_get(12).unwrap(), colour);
        let mut telemetry = defy_core::wired::Telemetry::default();
        telemetry.left.level = Some(47);
        telemetry.right.status = Some(2);
        f.serial.app.set_telemetry(telemetry);
        assert_eq!(f.wireless_battery_level_left_get().unwrap(), 47);
        assert_eq!(f.wireless_battery_status_right_get().unwrap(), 2);
    }

    #[test]
    fn storage_and_inactive_updater() {
        let mut client = start(1);
        assert_eq!(client.settings_crc().unwrap(), "7418/0");
        assert_eq!(client.eeprom_free().unwrap(), "-6856");
        assert!(client.eeprom_contents_get().unwrap().is_empty());
        client.eeprom_contents_set("12 34 56").unwrap();
        assert!(client.eeprom_contents_get().unwrap().is_empty());
        assert!(!client.settings_valid().unwrap());
        for side in [Side::Right, Side::Left] {
            assert!(!client.upgrade_keyscanner_is_connected(side).unwrap());
            assert!(matches!(
                client.upgrade_keyscanner_is_bootloader(side),
                Err(FocusError::EmptyResponseError)
            ));
            assert!(matches!(
                client.upgrade_keyscanner_begin(side),
                Err(FocusError::SideDisconnectedError { .. })
            ));
        }
        assert!(!client.upgrade_is_ready().unwrap());
        assert!(matches!(
            client.upgrade_keyscanner_is_ready(),
            Err(FocusError::DeviceNotReadyError)
        ));
        assert!(client.upgrade_keyscanner_get_info().unwrap().is_empty());
        assert_eq!(client.upgrade_keyscanner_finish().unwrap(), "false");
        assert!(matches!(
            client.wireless_rf_sync_pairing(),
            Err(FocusError::EmptyResponseError)
        ));
        client.upgrade_end().unwrap();
        assert_eq!(client.serial.calls.last().unwrap(), "upgrade.start");
    }

    #[test]
    fn defaults() {
        for mtu in [1, 64, 1024] {
            let mut f = start(mtu);
            let data = f.settings_get().unwrap();
            assert_eq!(f.serial.calls.len(), 37);
            assert_eq!(data.palette_rgb, None);
            assert_eq!(data.palette_rgbw.as_ref().unwrap().len(), 16);
            assert_eq!(data.led_theme.len(), 178);
            assert_eq!(data.keymap_custom.len(), 800);
            assert_eq!(data.keymap_default.len(), 160);
            assert_eq!(data.color_map.len(), 1780);
            assert_eq!(data.superkeys_map.len(), 774);
            assert_eq!(data.macros_map.len(), 2048);
            f.serial.calls.clear();
            f.settings_set(&data).unwrap();
            assert_eq!(f.serial.calls.len(), 36);
            assert!(data == f.settings_get().unwrap());
            assert!(!f.upgrade_is_ready().unwrap());
            let help = f.help().unwrap();
            assert!(help.contains(&"keymap.custom".to_string()));
            assert!(help.contains(&"led.theme".to_string()));
        }
    }
    #[test]
    fn nondefault() {
        let mut f = start(64);
        let mut data = f.settings_get().unwrap();
        f.serial.calls.clear();
        data.keymap_custom.fill(17);
        data.keymap_only_custom = !data.keymap_only_custom;
        data.settings_default_layer = 3;
        data.superkeys_map[4] = 7;
        data.superkeys_wait_for = 510;
        data.superkeys_timeout = 150;
        data.superkeys_repeat = 25;
        data.superkeys_hold_start = 245;
        data.superkeys_overlap = 68;
        data.led_mode = crate::enums::LedMode::Cycle;
        data.led_brightness_keys_wired = 123;
        data.led_brightness_underglow_wired = Some(115);
        data.led_brightness_keys_wireless = Some(45);
        data.led_brightness_underglow_wireless = Some(48);
        data.led_fade = Some(10);
        data.led_theme[177].b = 143;
        data.palette_rgbw.as_mut().unwrap()[15].w = 34;
        data.color_map.fill(12);
        data.led_idle_true_sleep = Some(true);
        data.led_idle_true_sleep_time = Some(450);
        data.led_idle_time_limit_wired = 240;
        data.led_idle_time_limit_wireless = Some(40);
        data.qukeys_hold_timeout = 235;
        data.qukeys_overlap_threshold = 70;
        data.macros_map[1] = 9;
        data.mouse_speed = 2;
        data.mouse_delay = 3;
        data.mouse_acceleration_speed = 4;
        data.mouse_acceleration_delay = 5;
        data.mouse_wheel_speed = 6;
        data.mouse_wheel_delay = 7;
        data.mouse_speed_limit = 103;
        data.wireless_battery_saving_mode = Some(true);
        data.wireless_rf_power_level = Some(crate::enums::WirelessPowerMode::Medium);
        data.wireless_rf_channel_hop = Some(true);
        f.settings_set(&data).unwrap();
        assert_eq!(f.serial.calls.len(), 37);
        let got = f.settings_get().unwrap();
        // The client's palette and map writes follow led.theme and refresh the effect.
        assert_eq!(got.led_theme[177].b, 0);
        data.led_theme[177].b = 0;
        assert!(got == data);
    }
    #[test]
    fn lighting_prefixes_and_led_aliases() {
        use crate::color::{RGB, RGBW};
        let mut f = start(7);
        let first = RGB { r: 12, g: 2, b: 43 };
        let second = RGB { r: 1, g: 0, b: 3 };
        f.led_at_set(69, &second).unwrap();
        f.led_theme_set(&[first]).unwrap();
        let theme = f.led_theme_get().unwrap();
        for i in [0, 176, 177] {
            assert_eq!(theme[i], first);
        }
        assert_eq!(theme[35], second);
        let white = RGBW {
            r: 4,
            g: 3,
            b: 2,
            w: 255,
        };
        f.palette_rgbw_set(&[white, white]).unwrap();
        f.palette_rgbw_set(&[RGBW { w: 0, ..white }]).unwrap();
        let palette = f.palette_rgbw_get().unwrap();
        assert_eq!(palette[0].w, 0);
        assert_eq!(palette[1], white);
        f.color_map_set(&[1, 2, 3, 4]).unwrap();
        f.color_map_set(&[8, 9]).unwrap();
        assert_eq!(f.color_map_get().unwrap()[..4], [8, 9, 3, 4]);
    }

    #[test]
    fn readonly_default() {
        let mut f = start(64);
        let mut data = f.settings_get().unwrap();
        let initial = data.keymap_default.clone();
        data.keymap_default[1] ^= 1;
        f.settings_set(&data).unwrap();
        assert_eq!(initial, f.settings_get().unwrap().keymap_default);
    }
    #[test]
    fn out_of_bounds_ack() {
        let mut f = start(64);
        let mut data = f.settings_get().unwrap();
        let original = data.clone();
        data.led_fade = Some(256);
        data.superkeys_repeat = 256;
        data.mouse_delay = 57;
        f.settings_set(&data).unwrap();
        let got = f.settings_get().unwrap();
        assert_eq!(got.led_fade, original.led_fade);
        assert_eq!(got.superkeys_repeat, original.superkeys_repeat);
        assert_eq!(got.mouse_delay, 57);
    }
}
