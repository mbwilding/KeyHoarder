# Foostan Corne Mini (36 keys)

**Corne Mini** is one 36 key layout for virtual use, USB and Bluetooth. KeyHoarder can edit the layout on either connection once both nice!nano v2 controllers run the matching firmware. It cannot edit ZMK directly. [KeyboardHoarders](https://keyboard-hoarders.com/blogs/news/test-1-blog-post) uses Corne Mini for the 36 key variant. The [original ZMK configuration](https://github.com/KeyboardHoarders/zmk-config-cornemini2/blob/main/config/corne.conf) calls it `CorneMini`.

## Try the layout

1. Open [KeyHoarder](https://keyhoarder.com/) and select the keyboard name if a keyboard is already open.
2. Choose **Add virtual → Foostan → Corne Mini (36 keys)**.
3. Hold the middle left thumb key for **NavNum**, the middle right for **Symbols** or both for **System**. Use the layer selector to explore all five layers. On System, the left bottom finger row selects Bluetooth slots 1 to 5.
4. [Export a backup](../../../apps/configurator/README.md#save-a-backup) to keep edits after closing the app. Virtual keyboards are temporary.

The [keyboard manifest](../../../keyboards/foostan/corne-mini-36/keyboard.toml) describes the physical layout and factory layers. The defaults are based on the [Mini ZMK keymap](https://github.com/KeyboardHoarders/zmk-config-cornemini2/blob/HEAD/config/corne.keymap).

## Hardware

Use the [Corne Mini profile](../../../keyboards/foostan/corne-mini-36/keyboard.toml) only with the standard [Corne wiring](https://github.com/zmkfirmware/zmk/tree/main/app/boards/shields/corne) and [nice!nano pinout](https://github.com/zmkfirmware/zmk/blob/main/app/module/boards/nicekeyboards/nice_nano/arduino_pro_micro_pins.dtsi). This build targets the nRF52840 with the [Adafruit UF2 bootloader](https://github.com/adafruit/Adafruit_nRF52_Bootloader) and S140 6.1.1 at application offset `0x26000`. The bootloader name alone does not confirm the PCB wiring.

The **left** half connects to the computer. The **right** half always sends keys to the left over an encrypted radio link. Its USB cable supplies power during normal use.

The current Corne firmware has no automatic power saving when idle. Each half has its own battery and power switch. Use both switches to turn the keyboard off.

The **Shut down** and **Sleep** keys send commands to the computer. KeyHoarder currently has no key to power down or restart the Corne itself.

### Optional nice!view displays

Use the [standard nice!view wiring](https://nicekeyboards.com/docs/nice-view/pinout-schematic/) on each half with a screen. Check the extra chip select connection on boards designed for an OLED.

| Signal | Pro Micro | nice!nano v2 |
| --- | --- | --- |
| Chip select | D1 | P0.06 |
| Data | D2 | P0.17 |
| Clock | D3 | P0.20 |

Add `display = "nice-view"` to both [firmware entries](../../keyboards.md#controller-profiles) to use the screen editor, even if only one display is fitted. Dark mode is the default. For a white background, add `display_mode = "light"`. Rebuild with `cargo xtask firmware foostan/corne-mini-36` after changing the manifest.

To try both screens without editing the standard manifest, build in dark mode with the command below. Replace `nice-view` with `nice-view-light` for light mode on both halves.

```sh
cargo xtask firmware foostan/corne-mini-36 --features nice-view
```

Choose the local left and right UF2 files from `target/thumbv7em-none-eabihf/release` in the installer. Use **Keep pairing** if the halves already share a key. The standard downloads omit the display driver.

![Firmware preview of the host, right half, Bluetooth slot picker and pairing prompt](../../images/nice-view.png)

Open **Screens** using the monitor icon in the top bar. The [screen editor](../../../apps/configurator/README.md#screens) reads the current layout for each half. A virtual Corne Mini shows the same editor with sample battery and signal readings.

Each display has its own battery gauge, percentage, voltage and power source. The left header shows USB or a Bluetooth slot. Up to five bars indicate the Bluetooth signal from the computer. The centre shows the active layer number and name. Layer numbers start at 1. The **Main**, **Startup** and **Pairing** pages are editable on both halves. **Bluetooth** edits the slot picker on the left. Its slot numbers, saved indicators and status labels can be positioned separately. Editing these components leaves Bluetooth pairing and key assignments unchanged.

The right header shows the signal received from the left half. The meter averages signal quality over 250 ms, doubles the percentage and caps it at 100%. The bars disappear and `NO LINK` appears after 60 ms without a valid poll. The centre shows the spinning KeyHoarder logo. Both the logo and the local battery continue to work offline.

Use the switch above each preview to turn off an unused display. The controller cuts display power and suspends drawing, animation and periodic panel transfers. The keyboard radio stays active. Screen settings survive a restart after **Save changes**.

The left half stores both layouts. The right half keeps its own saved layout and artwork. It reports checksums for the live and saved copies over the paired radio link. The left sends changed data, then asks the right to commit it once the left save succeeds. If the right half is offline, it catches up on reconnection. Wait for the sync message to clear before turning the halves off.

### Battery levels

Open **Settings → Battery** or the keyboard details to see both halves. Each [nice!nano v2](https://github.com/zmkfirmware/zmk/blob/main/app/boards/nicekeyboards/nice_nano/nice_nano_nrf52840_zmk_2_0_0.overlay) measures its supply voltage every ten seconds. KeyHoarder estimates a percentage from that voltage. Hover over the gauge for millivolts. The right half sends its reading with its keys. If the radio link drops, its gauge clears. USB power can affect the estimate. The firmware cannot confirm charging or detect a missing cell while USB supplies power.

### Pairing the halves

The web and desktop installers download the same two firmware images for everyone. **Pair both halves** generates a random shared key locally. The installer adds a separate record at `0x97000` to both copies. The [radio link](../../../crates/split-radio/src/link.rs) uses that key to encrypt and authenticate messages. Bluetooth pairing with a computer is separate.

Choose **Keep pairing** for later updates. This writes only the application and preserves the key. A controller with no valid record waits for setup. If you change controllers, move from a build with a key embedded in the application, or close the installer halfway through pairing, choose **Pair both halves** and install both again. Keep files exported during pairing private.

## Bluetooth

Pair in a trusted place. Bluetooth Just Works encrypts the connection without verifying the host with a PIN. Hosts that require a passkey may refuse to pair.

Save edits before switching connections. Switching restarts the left controller. On battery it reconnects to the last selected host. A USB connection takes priority at startup.

1. On the factory layout, hold both middle thumbs for **System** (layer 4). Tap **Z**, **X**, **C**, **V** or **B** to select **BT1** through **BT5**. Release all keys.
2. A saved slot reconnects. An empty slot advertises for one minute as **Corne Mini 1** through **Corne Mini 5**. Choose that name on the computer and confirm if prompted. Allow a few seconds for the pairing to save.
3. Tap a different slot to switch hosts. Tap the current slot again to cancel or disconnect. With the left half plugged in, this returns to USB. On battery it waits for another selection. You can still use the layer keys while offline.
4. To forget a host, hold its slot key on System. The factory layout uses **Clear BT1** through **Clear BT5** on hold with the normal hold timing. Remove that pairing on the host before pairing again.

If Android reports **Bluetooth configuration is unavailable** after a firmware update, it may still have the old list of Bluetooth services. Pair the affected slot again. For **Corne Mini 2**, unpair it in Android settings, hold both middle thumb keys and **hold X** to clear BT2. Release all keys, then hold both middle thumbs and **tap X** to advertise. Pair in Android settings and choose **Connect → Bluetooth → Corne Mini 2** in KeyHoarder. This keeps the other slots and the pairing between the halves.

Assign the ten actions independently in **Wireless** in the Configurator. The old Bluetooth binding selects BT1. The Corne Mini has no key LEDs or underglow. The optional nice!view shows connection status and the active layer.

For recovery with a layout lacking Bluetooth actions, hold all three left thumbs while resetting the left half, then release them. Tap one of the five top left keys within 30 seconds to select its slot. Hold the key below it for one second to forget that slot. A left thumb tap exits recovery when cabled.

## Build and install

1. Read the [firmware disclaimer](../../../DISCLAIMER.md) and back up the layout. Save both original ZMK images before replacing either half. Double tap reset on each controller separately and save its `CURRENT.UF2` under a distinct name outside Git. Check `INFO_UF2.TXT` for nice!nano and S140 6.1.1.
2. Open **Install firmware → Foostan → Corne Mini (36 keys)**. Choose [**Pair both halves** or **Keep pairing**](#pairing-the-halves), then **Get latest firmware**. The installer verifies both downloads. To build locally, run `cargo xtask firmware foostan/corne-mini-36` and select the two matching files in `target/thumbv7em-none-eabihf/release` instead.
3. Connect only the right half, double tap reset, choose **Copy UF2 · Right half** and select **NICENANO**. The installer checks the drive. Both controllers identify identically, so confirm the physical side yourself.
4. Wait for the drive to disappear. Repeat for the left half in the same installer session. If the browser cannot open the folder, use **Save UF2** for each half and copy each saved file manually. The public files alone have no pairing key.
5. On Linux, install the [device rules](../../linux.md). Power both halves and connect the left by USB. Test both outer top keys and check both battery gauges. With the factory layout the outer keys type Q and P. Save a temporary edit and confirm it survives a reset before testing Bluetooth.

This profile uses [USB test ID 1209:0009](https://pid.codes/1209/0009/), which is shared and reserved for private testing. Obtain an assigned ID before distributing hardware. The public catalogue contains no per-device keys.

## Return to ZMK

Connect one half at a time, double tap reset and copy its original ZMK application UF2 to NICENANO. A raw `CURRENT.UF2` dump can also include the SoftDevice. Prefer the original application files for rollback. Restore both halves before checking pairing. The KeyHoarder application ends before `0x90000` and its two settings slots occupy `0x90000` through `0x93fff`. Bluetooth records occupy `0x94000` through `0x96fff`. The next page holds the pairing record for the halves. Keep backups private because a dump can contain pairing keys.
