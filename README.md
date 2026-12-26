# KeyHoarder

KeyHoarder combines keyboard firmware with a live configurator for desktop and browser. Remap keys, edit layers, create macros and customise lighting. Try a virtual keyboard without connecting a device.

[Open KeyHoarder](https://keyhoarder.com/) · [Desktop and browser guide](apps/configurator/README.md) · [Linux permissions](docs/linux.md) · [Add a keyboard](docs/keyboards.md#add-a-keyboard)

## Build and flash keyboard firmware

On desktop and web, **Keyboard Manager → Install firmware** offers [hosted and local firmware](docs/hosted-firmware.md#choose-firmware). It supports the Wireless Neuron Defy with cabled halves, the STM32 Voyager and the revision A Moonlander. After flashing a ZSA keyboard, use **Connect** on the verification screen to grant keyboard access. The apps verify the write without creating a ZSA firmware backup. The manual command line procedures below include separate recovery steps.

Run these commands in Bash from the repository root on Linux. Use `nix develop` for the pinned Rust toolchain. With rustup, install stable Rust, then run `rustup component add rust-src` and `rustup target add thumbv7em-none-eabihf`. Controller builds [rebuild Rust’s core library](docs/neuron-flash.md#firmware-size-checks) to save flash. Run `cargo xtask keyboards` to list the boards.

| Keyboard | Update method |
| --- | --- |
| [ZSA Moonlander](#zsa-moonlander) | STM32 DFU on Mark I revision A only. [Return to stock with Oryx](#return-to-stock-with-oryx). |
| [ZSA Voyager](#zsa-voyager) | Physical reset button and `dfu-util` 0.11 for the STM32 model. [Return to stock with Oryx](#return-to-stock-with-oryx). |
| [Dygma Defy](#dygma-defy) | Wireless Neuron with both halves cabled. [Return to stock with Bazecor](#return-to-stock). |

Before a manual update of an existing KeyHoarder installation, save any edits and export a settings backup from **Settings** in [KeyHoarder](apps/configurator/README.md) using a version compatible with the installed firmware. Keep the backup outside the repository. Have another keyboard available and keep USB connected throughout the write and verification.

## Return to stock with Oryx

The owner restored both the **STM32 Voyager** and **Moonlander Mark I revision A** using [Oryx](https://configure.zsa.io/) on 23 December 2026.

1. Keep a KeyHoarder backup if you want to return to this layout later. Close KeyHoarder and connect only the keyboard you want to restore.
2. Open the matching layout in Oryx. Put the keyboard into bootloader mode using the reset button on the left half. On the Voyager, press the button on top once. On the Moonlander, press the recessed reset button.
3. Flash the layout in Oryx. Select the bootloader when prompted and keep USB connected until the keyboard restarts. Check typing on both halves.

## ZSA Moonlander

Use the [revision A firmware](docs/moonlander.md) only for the Moonlander Mark I with application ID `3297:1969`. Leave revision B and the Voyager on their own loaders. Install Python 3 and `dfu-util` 0.11. Close KeyHoarder, press the recessed button on the left half and check `dfu-util -l`. Continue only with one `0483:df11` device showing `@Internal Flash  /0x08000000/128*0002Kg`.

Build the image and back up the full internal flash. Keep the Oryx layout separately. The external EEPROM is outside the backup.

```bash
cargo xtask firmware zsa/moonlander &&
  cargo xtask image bin target/thumbv7em-none-eabihf/release/zsa-moonlander target/moonlander.bin
backup=$(mktemp -d "$HOME/moonlander.XXXXXX")/original.bin
dfu-util -d ,0483:df11 -a 0 -s 0x08000000:262144 -U "$backup" &&
  python3 tools/flash-moonlander.py "$backup"
```

The check reads the device again. To install, use the printed image SHA256 in place of `DIGEST`. The installer checks the backup again, writes whole application pages, compares the full flash and exits DFU only on a match.

```bash
python3 tools/flash-moonlander.py "$backup" --install DIGEST
ATTACHED="ZSA Moonlander" cargo test --locked -p configurator an_attached -- --ignored --nocapture
```

## ZSA Voyager

Build the application and convert the ELF to a raw binary.

```sh
cargo xtask firmware zsa/voyager &&
  cargo xtask image bin target/thumbv7em-none-eabihf/release/zsa-voyager target/voyager.bin
```

Install `dfu-util` separately if needed (`nix shell nixpkgs#dfu-util`). Close KeyHoarder, press the Voyager's reset button once and run `dfu-util -l`.

**Stop unless you see exactly one Voyager loader with ID `3297:0791` and memory map `@Internal Flash   /0x08002000/124*0002Kg`.** The GD32 model uses a different loader. If access is denied, check USB permissions before continuing.

Run the following block after a successful build. It limits the image to the 104 KiB application area, reads back the same number of bytes and starts the keyboard only if they match. The first 8 KiB contain the loader. Settings start at `0x0801C000`.

```bash
(
  set -e
  image=target/voyager.bin
  size=$(stat -c %s "$image")
  (( size > 0 && size <= 106496 ))
  readback=$(mktemp -d)
  trap 'rm -f "$readback/app.bin"; rmdir "$readback"' EXIT
  dfu=(dfu-util -d 3297:0791 -a 0)
  "${dfu[@]}" -s 0x08002000 -D "$image"
  "${dfu[@]}" -s "0x08002000:$size" -U "$readback/app.bin"
  cmp "$image" "$readback/app.bin"
  "${dfu[@]}" -s 0x08002000:leave
)
```

A raw binary can trigger a DFU suffix warning in 0.11. Check that the transfer succeeds and `cmp` reports no differences. If verification fails, stay in the loader, check the file and USB connection and repeat the block with a known good build. The reset button can re-enter the loader.

The keyboard should return as **ZSA Voyager** (`3297:1977`). Check the saved layout in KeyHoarder or run the [attached keyboard test](#verify-the-install). The [Voyager firmware](docs/voyager.md#firmware-crate) drives the LEDs. The [browser installer](docs/hosted-firmware.md#zsa-dfu) uses the same application bounds.

## Dygma Defy

This guide covers the **Wireless Neuron** controller. The wired Neuron and the two half controllers use different firmware. If the keyboard still runs stock firmware, start with the [recovery checklist](docs/recovery.md#approval-and-rollback-checklist) and [stock trial and rollback notes](docs/neuron-flash.md#guarded-trial-and-stock-rollback). Stock software loader entry can erase settings.

The [right scanner trial](docs/neuron-flash.md#revised-right-trial) demonstrated cabled typing and a forced return to stock through the Neuron. The [key LED trial](docs/neuron-flash.md#key-led-trial) also demonstrated layer colours. These builds require both halves cabled and battery switches off. The [underglow trial on both halves](docs/neuron-flash.md#both-strips-on-hardware) limits each strip channel to 4 of 255. Radio remains disabled.

The [Linux updater](docs/neuron-flash.md#coordinated-defy-update) uses one tap of the top left key on a supported KeyHoarder build. It updates the right scanner, then the left. Matching firmware skips the write. Desktop and web [update the Neuron and both halves](docs/hosted-firmware.md#updating-a-keyhoarder-defy) from hosted or local images. The [first install preview](docs/hosted-firmware.md#defy-first-install-preview) reads the custom layout directly over Focus, updates both scanners and the Neuron, then automatically restores and verifies supported settings. No backup file is required.

The [individual recovery service](docs/neuron-flash.md#guarded-scanner-recovery) uses the opposite half’s outermost top key and a separate host request before writing. The [restart commands](docs/neuron-flash.md#restarting-over-hid) let you restart the Neuron or both scanners without unplugging USB.

### Return to stock

For the **Dygma Defy with a Wireless Neuron**, use desktop Bazecor twice. The recovery flash restores the Neuron. **Restart Bazecor and flash again** to restore the keyscanners in both halves.

Recovery can erase your settings. Keep your original Bazecor JSON backup if you want to restore your layout. Bazecor cannot import a KeyHoarder backup.

1. Close KeyHoarder and Bazecor. Unplug the Neuron from the computer, switch both halves off and disconnect them from the Neuron. Disconnect any other Dygma keyboards.
2. Hold down the Neuron’s recovery button using either method.
   * If the button lines up with the **small hole in the side of the case**, gently press it with a pin. Do not force it.
   * Alternatively, **remove the cover** while the Neuron is unplugged and press the button aligned with the side opening. [Dygma’s guide](https://support.dygma.com/hc/en-us/articles/22654356564893-How-can-I-reset-my-Dygma-Keyboard) shows the button under **Bootloader mode for the standard neuron**.
3. **Keep the button held while plugging the Neuron directly into the computer.** Release it once connected.
4. Open desktop Bazecor, select the Neuron in bootloader mode and choose **Update Firmware**. Wait for recovery to finish. Leave both halves disconnected during this first flash.
5. **Quit Bazecor completely.** Connect both halves to the Neuron with their short cables, then reopen Bazecor.
6. Select the Defy, open **Firmware Update** and run the update again, even if the Neuron is already up to date. Follow the prompts and keep everything connected until it finishes.
7. Test typing on both halves. To restore your old layout, open **Preferences → Backups → Load Backup** in Bazecor and select your original JSON file.

This procedure [restored a physical Defy to stock](docs/physical-recovery.md#return-to-stock-with-desktop-bazecor). If a half still fails to start, see the [scanner recovery notes](docs/defy-halves.md#restoring-stock-with-bazecor).

### Check the build

```sh
cargo xtask firmware dygma/defy
```

This produces `target/thumbv7em-none-eabihf/release/dygma-defy-neuron-wireless`. **Do not install this standard build on the trial keyboard.** It lacks the trial clock changes, persistent Save and key entry to the loader.

The [Neuron radio trial](docs/neuron-flash.md#neuron-radio-trial) checks RF startup and Bluetooth advertising with both halves cabled. The wired build remains the default.

### Prepare an upgrade

**Verified upgrade, 20 December 2026.** The [guarded installer](tools/neuron-inspect/src/guarded.rs) pinned CRC32 `0019b822` to `d54abd9a`. For the later recovery builds use the [matching source and target](docs/neuron-flash.md#guarded-scanner-recovery) and rehearse again before entering the loader.

1. Close Bazecor and KeyHoarder. Check access to the Neuron's internal recovery button. Use the matching client to [identify the device and back up settings](docs/neuron-flash.md#settings-backup-and-restore).
2. Prepare the [offline harness](docs/harness.md) with `qemu-system-arm`, cached Cargo dependencies, the pinned local `official/` inputs and the installed ELF archived as `target/trial-candidate/<installed-application-sha256>/neuron-wireless.elf`. The [trial code](tools/xtask/src/trial.rs) checks the application digest. Set `DYGMA_BACKUP` to the private Bazecor JSON export, separate from the HID settings record.
3. Once the pins match the intended upgrade, build and rehearse it offline.

```sh
export DYGMA_BACKUP=/absolute/path/to/bazecor-export.json
cargo xtask trial --historical --candidate --rc-trial --n2-reboot --spi-diagnostics \
  --settings-diagnostics --first-save --upgrade
```

Stop on any failed check. Use the candidate directory printed by the successful rehearsal. Check its `manifest.txt` against the reviewed application digest and features.

### Install the reviewed candidate

For a change in settings protocol, follow the [guarded HID upgrade](docs/neuron-flash.md#guarded-hid-upgrade) using the updated pins and candidate ELF. Confirm loader entry with the top left key when prompted. Identify the new loader port in `/dev/serial/by-id` before the write. Require a successful CRC32 check and restart, then identify the keyboard with the new client.

For compatible HID builds that KeyHoarder can already load, [Firmware Update](docs/neuron-flash.md#installing-from-the-configurator) accepts an application binary. Set `candidate` to the directory printed above.

```sh
cargo xtask image bin "${candidate:?Set candidate to the reviewed directory}/neuron-wireless.elf" target/defy.bin
sha256sum target/defy.bin
```

Check the SHA256 against the reviewed application digest. Open [KeyHoarder](https://keyhoarder.com/) in Chrome or Edge, or run ``cargo config-desktop``. Connect to the Defy, open **Firmware Update**, choose `target/defy.bin` and confirm installation. Press the top left key when prompted. In the browser, select the Neuron loader in the serial chooser. Wait for CRC32 verification, restart and the settings comparison.

## Verify the install

Close other keyboard clients and run the test for the connected board.

```sh
ATTACHED="ZSA Voyager" cargo test -p configurator an_attached -- --ignored --nocapture
# For the Defy
ATTACHED="Dygma Defy" cargo test -p configurator an_attached -- --ignored --nocapture
```

For previously saved settings, expect `Loaded`. Check the layout against the backup before saving anything. If needed, restore a compatible record, verify the live layout, then press **Save**. Test typing and layer changes on both halves. Unplug and reconnect the keyboard and check the saved layout again.

## Sharing code across keyboards

Start with a [keyboard manifest](keyboards/zsa/voyager/keyboard.toml) for the matrix, key positions, LED indices, factory layers, USB identity and features. A compatible keyboard needs only this file. See [STM32F303 wiring and loader selection](docs/keyboards.md#stm32f303-wiring). The controller under `firmware/` owns pin assignments, electrical scanning, buses, startup, flash layout and loader entry.

* Feed the logical rows through [matrix debounce](crates/split-matrix/src/debounce.rs). Use `Whole` for one timer across a stable scan or `PerKey` for independent timers on eight bit rows. Both accept a debounce interval in milliseconds.
* To align a label with an angled key face, set its shape name in `[legend_angles]` to the clockwise rotation in degrees relative to the key. KeyHoarder centres the label on the face and reverses the angle for flipped shapes. This leaves key positions and hit areas unchanged.
* For a controller driving its own LEDs, build [KeyLeds](crates/keyboard-engine/src/lighting.rs) from the manifest and a wave step per column. Number key LEDs consecutively from zero, followed by any strips. The Voyager uses this table for both [switch positions](firmware/stm32f303/src/wiring.rs) and lighting. Call `Lighting::render_keys` with the current rows and a callback that writes each colour to the driver buffer. The board sets the PWM limit and handles shutdown and bus retries.
* To draw a closed strip in KeyHoarder, list each LED centre in wiring order as an `[x, y]` pair in `leds.strips.outline`, in key units. For a mirrored strip, give it its own LED range and set `mirror = { first = 70, axis = 8.105 }` as in the [Defy manifest](keyboards/dygma/defy/keyboard.toml). Here `70` identifies the source strip by its first LED and `8.105` is the horizontal coordinate of the vertical mirror line. Optional `bends` entries use `[preceding LED offset, x, y]` in path order to shape the line between LEDs. Repeat an offset for more guide points along the same curve. Only the geometry is mirrored.
* For a separate LED processor, use [keyboard-lighting](crates/keyboard-lighting/src/lib.rs) directly. It needs no USB or board dependencies. Pass the effect, time, pressed keys, wave offsets and palette lookup. The [Defy halves](firmware/dygma/defy/rp2040/src/lights.rs) unpack their own packets and apply temporary status displays locally.

KeyHoarder reads the nine effect names from the same crate. Battery and pairing displays remain specific to the Defy. A new transport still needs its own integration and recovery tests.

## Licence

Copyright © 2026 Matthew Wilding.

KeyHoarder is licensed under the [GNU General Public License, version 3 only](COPYING) (`GPL-3.0-only`).
