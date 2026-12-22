# Installing firmware

Choose **Keyboard Manager → Install firmware** before connecting a keyboard. The desktop and web apps list controllers that declare a first install profile. These installers are experimental. USB simulations have passed, but complete physical installs still need testing. Keep another input device handy and leave USB power connected throughout installation.

| Keyboard | Supported hardware | Browser access | Layout |
| --- | --- | --- | --- |
| [Dygma Defy](#defy-first-install-preview) | Wireless Neuron with both halves cabled | Web Serial and WebHID | Fresh Bazecor JSON, converted and restored automatically |
| [ZSA Voyager](#zsa-dfu) | STM32 with Ignition | WebUSB and WebHID | Keep the Oryx layout separately |
| [ZSA Moonlander Mark I](#zsa-dfu) | Revision A | WebUSB and WebHID | Keep the Oryx layout separately |

Close other flashing tools and connect only the keyboard being installed. On the web, use HTTPS or localhost. After a USB identity change, the browser may ask you to select the device again. The desktop app uses USB directly. Stock Defy installation on desktop requires Linux for HID restore and permission to access both serial ports and the HID device. ZSA installation needs access to the DFU device.

## Choose firmware

Select the model and revision before selecting a source.

* **Use hosted firmware** downloads the current KeyHoarder release for this target. The desktop app reads [the published checksums](https://keyhoarder.com/firmware/SHA256SUMS) over HTTPS and checks each download. The [web build](#building-the-web-app) pins its own digests. Neither flow contacts the keyboard until the package passes verification.
* **Choose local .bin** uses a local KeyHoarder build without downloading firmware. On a stock Defy, choose the Neuron first, then the matching sealed keyscanner image for both halves. For ZSA choose one application binary for the selected board. The installer checks the image format and target. A local file has no proof of origin. Only use trusted builds. To build matching files, run `cargo xtask web-firmware` and use `target/web-firmware/`.

Keep the installer open until verification finishes. On desktop, temporary restore data lives in memory and closing the app loses it. If the browser is refreshed at the Neuron loader after using local files, reselect the same pair. The installer compares the fingerprints of both files before continuing.

## Defy first install preview

**Experimental wired use only.** Switch both batteries off and cable both halves. Wireless operation and charging are unverified. Locate the [Neuron recovery button](neuron-flash.md#return-to-stock-with-bazecor) and keep desktop Bazecor available.

1. Export a fresh Bazecor JSON backup with a custom keymap. Keep the original file and close Bazecor. [Stock loader entry](neuron-flash.md#software-bootloader-entry) can erase settings.
2. Select **Dygma Defy**, choose the backup, then select **Start installation**. Choose the stock serial port. Wait for the prompt before tapping the top left key on the left half once.
3. After both scanners verify, select **Choose N2 loader** in the browser or **Install Neuron firmware** on desktop for the same Neuron. Web Serial cannot prove physical continuity across this restart. Stop if the expected loader does not appear or another keyboard is connected.
4. The app looks for the restarted keyboard over HID. If prompted, select **Connect and restore** and grant access. The installer checks the chip ID, controller, protocol and settings layout before writing. It reads the imported values back, saves once, then checks every value and the save status again. Existing saved settings are only compared. Different saved settings stop automatic restore.
5. Check typing, lighting and your layers after a power cycle. If you need a manual import, use **Settings → Backups** and select the original JSON. Review the result and select **Save changes**.

The browser keeps the converted settings record, chip ID, target, build fingerprint and progress in this tab’s session storage. It never uploads the export or puts it in local storage. Successful restore and explicit cancellation clear the temporary copy. Refreshing at a chooser can resume that step. An interrupted firmware write requires recovery. An updated package cannot silently replace the controller image between stages. If session storage is unavailable, the install stops before upgrade activation.

### Checks and limits

The [Focus driver](../crates/firmware-installer/src/dygma/focus.rs) uses the model name reported by `hardware.version`, the advertised upgrade commands and the actual replies. The stock release string and previous application checksum do not determine eligibility. The [2.6.0 evidence](defy-2.6.0.md) is the reference for the tested export format. Other releases must provide compatible commands, complete data and the same loader layout. The original Raise and Raise 2 have no matching KeyHoarder firmware profiles here.

The [importer](../crates/firmware-installer/src/dygma/backup.rs) handles all ten layers, Superkeys, chords, macros, palette, colours and supported settings. It starts in layer colour mode. Pairing data, desktop labels, layer fade, the separate Qukeys hold timeout and the Superkeys wait, repeat and overlap options do not transfer. Some wireless actions remain inactive. The driver compares all 43 supported backup commands numerically and never requests RF pairing information. It never sends arbitrary commands from the file.

The driver reads an unexpected numeric reply a second time before starting the upgrade. If a reply is incomplete or the reads disagree, close other keyboard apps, reconnect the keyboard and try again. If the keyboard consistently reports different settings, export a fresh JSON backup in Bazecor. The installer requires a complete match.

Both scanner programs must validate before the first write. The driver checks the hardware, flash address and advertised block limit, records each original seal and checks it again before writing. It writes 256 byte blocks from offset `0x5000`, verifies the new seal and requests validation. The right half finishes before the left starts. This bridge supports block CRCs and program validation without a full flash readback.

The [N2 script](../crates/neuron-loader/src/lib.rs) checks the loader, MBR pointer, RF host, S140 stack and erase boundary before erasing the controller application. This is after scanner installation and possible settings erasure. The application CRC must pass before start. A controller refusal leaves the updated scanners in place. Stop on a write failure and use [desktop recovery](neuron-flash.md#return-to-stock-with-bazecor). Bazecor can [skip a damaged half](defy-halves.md#restoring-stock-with-bazecor) if only its seal survived. The Neuron button alone cannot repair a scanner.

For a Defy already running KeyHoarder, **Firmware Update** offers a hosted or local Neuron image. This update only writes the Neuron. The [coordinated Linux updater](neuron-flash.md#coordinated-defy-update) checks all three components.

### Return to stock

Follow the [Defy Wireless recovery steps](../README.md#return-to-stock) in desktop Bazecor. Hold the Neuron’s recovery button while connecting USB and flash the Neuron on its own. **Quit Bazecor, cable both halves to the Neuron and reopen Bazecor.** Run **Firmware Update** again to restore both keyscanners. Keep your original Bazecor JSON for restoring your layout afterwards.

## ZSA DFU

The same installer works with stock firmware and existing KeyHoarder installations. If you are already editing a connected Voyager or Moonlander, save or discard your changes and select **Firmware Update → Continue to USB update**. The editor disconnects before you enter DFU mode.

Keep your Oryx layout separately. A first install starts with the KeyHoarder factory layout. An update preserves both KeyHoarder settings slots. Neither app saves a ZSA firmware backup.

1. Choose your model and firmware. Follow the reset instructions and select **Check keyboard**.
2. Select **Install KeyHoarder** or **Update KeyHoarder**. Leave USB connected until verification finishes and the keyboard restarts.
3. Select **Connect ZSA Voyager** or **Connect ZSA Moonlander**. In the browser, choose the running keyboard in the HID prompt. The browser grants flashing access to the USB loader separately from editing access to the keyboard. If you cancel, use the same button to retry. Desktop editing requires Linux.

The [DFU driver](../crates/firmware-installer/src/dfu.rs) checks the installed model and retains only a SHA256 digest per page for comparison. It checks for changes before erasing, replaces only application pages and verifies all exposed pages before requesting a restart. The running USB IDs are `3297:1977` for Voyager and `3297:1969` for Moonlander.

The browser checks the DFU interface and memory map before reading flash. If WebUSB omits the interface name, the installer reads the USB configuration and string descriptors directly. A missing, unreadable or mismatched map stops the operation. These checks are independent of the application currently installed.

Voyager requires `3297:0791` and 124 pages of 2 KiB starting at `0x08002000`. This leaves the first 8 KiB intact. The GD32 loader is unsupported. Moonlander requires `0483:df11` and 128 pages of 2 KiB starting at `0x08000000`. This is a generic STM32 loader, so the installed image must also identify the expected keyboard revision. Both builds leave settings at `0x0801C000` and above untouched. For the desktop procedures see [Voyager](../README.md#zsa-voyager) and [Moonlander](../README.md#zsa-moonlander).

### Return to stock with Oryx

Close KeyHoarder, enter bootloader mode using the left half’s reset button and flash the matching layout in Oryx. The owner verified [this procedure on both ZSA models](../README.md#return-to-stock-with-oryx).

## Building the web app

The [Pages workflow](../.github/workflows/pages.yml) builds the current revision before compiling WebAssembly. Install Python 3, Rust with `rust-src` and the targets `wasm32-unknown-unknown`, `thumbv7em-none-eabihf` and `thumbv6m-none-eabi`. Run these commands from the repository root.

```sh
cargo fetch --locked
cargo xtask web-firmware
export KEYHOARDER_WEB_FIRMWARE="$PWD/target/web-firmware"
cargo test --locked -p firmware-installer -p neuron-loader
cargo config-web build
```

Use `cargo config-web serve` with the same environment for localhost. Without the environment variable the development app offers local files only. The [firmware task](../tools/xtask/src/firmware.rs) reads the [manifests](keyboards.md#manifest), builds the selected STM32 images, uses the Neuron clock and settings build, and seals the shared RP2040 scanner image.

The [web build](../apps/configurator/xtask/src/main.rs) publishes the declared binaries and `SHA256SUMS` from `target/web-firmware/` to `target/web/firmware/`. Pages serves them under `https://keyhoarder.com/firmware/`. The [installer build](../crates/firmware-installer/build.rs) puts filenames, lengths and SHA256 digests in WebAssembly. Missing or altered images fail the build.

Opening the app or browsing the catalogue downloads no firmware. Choosing hosted firmware downloads only the files for the selected keyboard. The [installer](../crates/firmware-installer/src/package.rs) checks the size, full digest and hardware format of every required image before offering USB access. It keeps the verified bytes in memory through the install. Resuming at the Neuron loader after a refresh requires the same build and fresh verification. A failed download can be retried before flashing. The checksums identify the build outputs and do not attest to a hardware test or independent approval.

The Defy Wireless Neuron uses `dygma-defy-neuron-wireless.bin` and both cabled halves use `dygma-defy-neuron-wireless-keyscanner.bin`. The name identifies the controller hardware even when it is connected by cable. The wired Neuron is a separate hardware variant and has no build here.

The Corne Mini has no native firmware target. Its [ZMK build](https://github.com/mbwilding/zmk-config/blob/HEAD/build.yaml) produces separate UF2 files for the two nice!nano v2 controllers. Check the display variant, enter the bootloader on each side and [copy the matching UF2](https://zmk.dev/docs/user-setup) to the mounted drive.
