# Foostan Corne Mini (36 keys)

**Corne Mini** is one 36 key layout for virtual use, USB and Bluetooth. KeyHoarder can edit the layout on either connection once both nice!nano v2 controllers run the matching firmware. It cannot edit ZMK directly. [KeyboardHoarders](https://keyboard-hoarders.com/blogs/news/test-1-blog-post) uses Corne Mini for the 36 key variant. The [original ZMK configuration](https://github.com/KeyboardHoarders/zmk-config-cornemini2/blob/main/config/corne.conf) calls it `CorneMini`.

## Try the layout

1. Open [KeyHoarder](https://keyhoarder.com/) and select the keyboard name if a keyboard is already open.
2. Choose **Add virtual → Foostan → Corne Mini (36 keys)**.
3. Hold the middle left thumb key for **NavNum**, the middle right for **Symbols** or both for **System**. Use the layer selector to explore all five layers. The first key on the bottom finger row of System opens the Bluetooth menu on hardware.
4. [Export a backup](../../../apps/configurator/README.md#save-a-backup) to keep edits after closing the app. Virtual keyboards are temporary.

The [keyboard manifest](../../../keyboards/foostan/corne-mini-36/keyboard.toml) describes the physical layout and factory layers. The defaults are based on the [Mini ZMK keymap](https://github.com/KeyboardHoarders/zmk-config-cornemini2).

## Hardware

Use the [Corne Mini profile](../../../keyboards/foostan/corne-mini-36/keyboard.toml) only with the standard [Corne wiring](https://github.com/zmkfirmware/zmk/tree/main/app/boards/shields/corne) and [nice!nano pinout](https://github.com/zmkfirmware/zmk/blob/main/app/module/boards/nicekeyboards/nice_nano/arduino_pro_micro_pins.dtsi). This build targets the nRF52840 with the [Adafruit UF2 bootloader](https://github.com/adafruit/Adafruit_nRF52_Bootloader) and S140 6.1.1 at application offset `0x26000`. The bootloader name alone does not confirm the PCB wiring.

The **left** half connects to the computer. The **right** half always sends keys to the left over an encrypted radio link. Its USB cable supplies power during normal use. Power saving is unavailable. Switch off both halves when idle.

### Optional nice!view displays

Use the [standard nice!view wiring](https://nicekeyboards.com/docs/nice-view/pinout-schematic/) on each half with a screen. Check the extra chip select connection on boards designed for an OLED.

| Signal | Pro Micro | nice!nano v2 |
| --- | --- | --- |
| Chip select | D1 | P0.06 |
| Data | D2 | P0.17 |
| Clock | D3 | P0.20 |

Uncomment `display = "nice-view"` in the [firmware entry](../../keyboards.md#controller-profiles) for each half with a screen. Dark mode is the default. For a white background, also uncomment `display_mode` and set it to `"light"`. Rebuild with `cargo xtask firmware foostan/corne-mini-36` after changing the manifest.

To try both screens without editing the standard manifest, build in dark mode with the command below. Replace `nice-view` with `nice-view-light` for light mode on both halves.

```sh
cargo xtask firmware foostan/corne-mini-36 --features nice-view
```

Choose the local left and right UF2 files from `target/thumbv7em-none-eabihf/release` in the installer. Use **Keep pairing** if the halves already share a key. The standard downloads omit the display driver.

![Firmware preview of the host, right half, Bluetooth slot picker and pairing prompt](../../images/nice-view.png)

The left screen shows the USB or Bluetooth connection, active layer and both battery estimates. Layer numbers start at 1 as in the Configurator. The layer name appears below the number and follows edits in the Configurator. When connected over Bluetooth, up to five bars beside the slot number show the signal received from the computer. The bars disappear on USB or while waiting for a reading. The Bluetooth menu marks saved slots. A controller without a pairing record prompts you to pair both halves in the installer.

The right screen shows the signal received from the left half, its own battery estimate, voltage and power source. The meter averages signal quality over 250 ms, doubles the percentage and caps it at 100%. A signal at 40% of the radio’s range shows 80% and four bars. At 50% or above it shows 100% and five bars. The bars empty and `NO LINK` appears after 60 ms without a valid poll. The left screen’s right battery reading confirms that replies are reaching the left half.

### Battery levels

Open **Settings → Battery** or the keyboard details to see both halves. Each [nice!nano v2](https://github.com/zmkfirmware/zmk/blob/main/app/boards/nicekeyboards/nice_nano/nice_nano_nrf52840_zmk_2_0_0.overlay) measures its supply voltage every ten seconds. KeyHoarder estimates a percentage from that voltage. Hover over the gauge for millivolts. The right half sends its reading with its keys. If the radio link drops, its gauge clears. USB power can affect the estimate. The firmware cannot confirm charging or detect a missing cell while USB supplies power.

### Pairing the halves

The web and desktop installers download the same two firmware images for everyone. **Pair both halves** generates a random shared key locally. The installer adds a separate record at `0x97000` to both copies. The [radio link](../../../crates/split-radio/src/link.rs) uses that key to encrypt and authenticate messages. Bluetooth pairing with a computer is separate.

Choose **Keep pairing** for later updates. This writes only the application and preserves the key. A controller with no valid record waits for setup. If you change controllers, move from a build with a key embedded in the application, or close the installer halfway through pairing, choose **Pair both halves** and install both again. Keep files exported during pairing private.

## Bluetooth

Save edits before switching connections. Switching restarts the left controller. On battery it reconnects to the last selected host. A USB connection takes priority at startup.

1. Press the **Bluetooth** key and release all keys. On the factory layout, hold both middle thumbs for **System** (layer 4) and tap **Z**. You can assign **Bluetooth** to another key or a chord in the Configurator. You can also hold all three left thumbs while resetting the left half, then release them. This works with a saved layout that has no Bluetooth key.
2. Within 30 seconds, tap one of the five top left keys. From left to right they select hosts **1** to **5**. A saved slot reconnects to its host. An empty slot advertises for one minute as **Corne Mini 1** through **Corne Mini 5**.
3. In the computer’s Bluetooth settings, choose that name. Enter the six digits shown on the computer within 30 seconds. Use the ten top row positions for **1 2 3 4 5 6 7 8 9 0**, or use the left top row for **1 2 3 4 5** and the left home row for **6 7 8 9 0**. These positions ignore your keymap. Release each key before the next digit. The sixth release submits the code.
4. Allow a few seconds for the host to finish connecting and for the bond to save. Open KeyHoarder to edit. The [verification page](../../verification.md) lists outstanding hardware checks.

To forget one host, open the menu and hold the home row key below its slot for one second. Remove that pairing on the host too. While waiting for a connection on battery, hold the three left thumbs for one second to reopen the menu. To return to USB, plug in the left half or reset it with the cable connected. A left thumb tap also exits the menu when cabled.

## Build and install

1. Read the [firmware disclaimer](../../../DISCLAIMER.md) and back up the layout. Save both original ZMK images before replacing either half. Double tap reset on each controller separately and save its `CURRENT.UF2` under a distinct name outside Git. Check `INFO_UF2.TXT` for nice!nano and S140 6.1.1.
2. Open **Install firmware → Foostan → Corne Mini (36 keys)**. Choose [**Pair both halves** or **Keep pairing**](#pairing-the-halves), then **Get latest firmware**. The installer verifies both downloads. To build locally, run `cargo xtask firmware foostan/corne-mini-36` and select the two matching files in `target/thumbv7em-none-eabihf/release` instead.
3. Connect only the right half, double tap reset, choose **Copy UF2 · Right half** and select **NICENANO**. The installer checks the drive. Both controllers identify identically, so confirm the physical side yourself.
4. Wait for the drive to disappear. Repeat for the left half in the same installer session. If the browser cannot open the folder, use **Save UF2** for each half and copy each saved file manually. The public files alone have no pairing key.
5. On Linux, install the [device rules](../../linux.md). Power both halves and connect the left by USB. Test both outer top keys and check both battery gauges. With the factory layout the outer keys type Q and P. Save a temporary edit and confirm it survives a reset before testing Bluetooth.

This profile uses [USB test ID 1209:0009](https://pid.codes/1209/0009/), which is shared and reserved for private testing. Obtain an assigned ID before distributing hardware. The public catalogue contains no per-device keys.

## Return to ZMK

Connect one half at a time, double tap reset and copy its original ZMK application UF2 to NICENANO. A raw `CURRENT.UF2` dump can also include the SoftDevice. Prefer the original application files for rollback. Restore both halves before checking pairing. The KeyHoarder application ends before `0x90000` and its two settings slots occupy `0x90000` through `0x93fff`. Bluetooth records occupy `0x94000` through `0x96fff`. The next page holds the pairing record for the halves. Keep backups private because a dump can contain pairing keys.
