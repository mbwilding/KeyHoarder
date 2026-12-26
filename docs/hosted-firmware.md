# Installing firmware

Choose **Keyboard Manager → Install firmware** before connecting a keyboard. The desktop and web apps list controllers that declare a first install profile. These installers are experimental. USB simulations have passed, but complete physical installs still need testing. Keep another input device handy and leave USB power connected throughout installation.

| Keyboard | Supported hardware | Browser access | Layout |
| --- | --- | --- | --- |
| [Dygma Defy](#defy-first-install-preview) | Wireless Neuron with both halves cabled | Web Serial, then WebHID or WebUSB | Custom layout read from the keyboard and restored automatically |
| [ZSA Voyager](#zsa-dfu) | STM32 with Ignition | WebUSB, then WebHID or WebUSB | Keep the Oryx layout separately |
| [ZSA Moonlander Mark I](#zsa-dfu) | Revision A | WebUSB, then WebHID or WebUSB | Keep the Oryx layout separately |

Close other flashing tools and connect only the keyboard being installed. On the web, use HTTPS or localhost. After a USB identity change, the browser may ask you to select the device again. The desktop app uses USB directly. Stock Defy installation on desktop requires Linux for HID restore and permission to access both serial ports and the HID device. ZSA installation needs access to the DFU device.

## Choose firmware

Select the model and revision before selecting a source.

* **Get latest firmware** downloads the current KeyHoarder release for this target. Desktop and local web builds read the published manifest over HTTPS. The [packaged web app](#building-the-web-app) pins the manifest from its own release. Neither flow contacts the keyboard until the package passes verification.
* **Choose a file** uses a local KeyHoarder build without downloading firmware. On a stock Defy, select **Choose Neuron file**, then **Choose file for both halves** for the matching sealed keyscanner image. For ZSA choose one application binary for the selected board. The installer checks the image format and target. A local file has no proof of origin. Only use trusted builds. To build matching files, run `cargo xtask web-firmware` and use `target/web-firmware/`.

Keep the installer open until verification finishes. On desktop, temporary restore data lives in memory and closing the app loses it. After a refresh at the Neuron loader the installer checks the exact pair of files used for the two halves. It can fetch the same pair again or use matching local copies. Changes to other keyboards do not affect a pending restore.

## Defy first install preview

**Experimental.** This installs the full firmware for cabled, wireless and docked use. It works on one Defy. A first install of this build from stock is untested on hardware, as are long wireless sessions and battery life. Switch both batteries off and cable both halves for the installation. Locate the [Neuron recovery button](neuron-flash.md#return-to-stock-with-bazecor) and keep desktop Bazecor available.

1. Close Bazecor. The keyboard must have a custom layout. Leave the app or browser tab open throughout installation because [stock loader entry](neuron-flash.md#software-bootloader-entry) can erase settings.
2. Select **Dygma Defy**, choose the firmware and select **Start installation**. Grant serial access if prompted. KeyHoarder reads and verifies your settings directly from the keyboard. When prompted, tap the top left key on the left half once.
3. After both scanners verify, the installer looks for the restarting Neuron and continues automatically when it finds a single matching device with access. If prompted, select **Connect Neuron** and grant the browser access to the same keyboard. Web Serial cannot prove physical continuity across this restart. Stop if the expected loader does not appear or another keyboard is connected.
4. The app looks for the restarted keyboard using the [configuration protocol](config-protocol.md#interface). If prompted, select **Connect and restore** and grant access. The installer checks the chip ID, controller, protocol and settings layout before writing. It reads the imported values back, saves once, then checks every value and the save status again. Existing saved settings are only compared. Different saved settings stop automatic restore.
5. Check typing, lighting and your layers after a power cycle.

The browser keeps the converted settings record, chip ID, target, build fingerprint and progress in this tab’s session storage. The app never uploads the settings or creates a file. Successful restore and explicit cancellation clear the temporary copy. Refreshing at a chooser can resume that step. An interrupted firmware write requires recovery. An updated package cannot silently replace the controller image between stages. If session storage is unavailable, the install stops before upgrade activation.

### Checks and limits

The [Focus driver](../crates/firmware-installer/src/dygma/focus.rs) uses the model name reported by `hardware.version`, the advertised upgrade commands and the actual replies. The stock release string and previous application checksum do not determine eligibility. The [2.6.0 evidence](defy-2.6.0.md) is the reference for the tested export format. Other releases must provide compatible commands, complete data and the same loader layout. The original Raise and Raise 2 have no matching KeyHoarder firmware profiles here.

The [converter](../crates/firmware-installer/src/dygma/backup.rs) handles all ten layers, Superkeys, chords, macros, palette, colors and supported settings. It starts in layer color mode. Pairing data, desktop labels, layer fade, the separate Qukeys hold timeout and the Superkeys wait, repeat and overlap options do not transfer. Some wireless actions remain inactive. The driver never requests RF pairing information.

Before activating the upgrade, KeyHoarder reads all 43 settings commands twice and verifies the Neuron ID again. It retries a short reply once. Incomplete, incompatible or inconsistent settings stop the install before writing. Close other keyboard apps, reconnect the keyboard and try again. The same conversion rules apply to optional Bazecor JSON imports under **Settings → Backups**.

Both scanner programs must validate before the first write. The driver checks the hardware, flash address and advertised block limit, records each original seal and checks it again before writing. It writes 256 byte blocks from offset `0x5000`, verifies the new seal and requests validation. The right half finishes before the left starts. This bridge supports block CRCs and program validation without a full flash readback.

The [N2 script](../crates/neuron-loader/src/lib.rs) checks the loader, MBR pointer, RF host, S140 stack and erase boundary before erasing the controller application. This is after scanner installation and possible settings erasure. The application CRC must pass before start. A controller refusal leaves the updated scanners in place. Stop on a write failure and use [desktop recovery](neuron-flash.md#return-to-stock-with-bazecor). Bazecor can [skip a damaged half](defy-halves.md#restoring-stock-with-bazecor) if only its seal survived. The Neuron button alone cannot repair a scanner.

### Updating a KeyHoarder Defy

**Hardware result, 26 December 2026.** The owner updated the Neuron and both halves from the website to release 0.1.34. All 2,324 settings bytes matched afterwards. Interrupted updates are only simulated.

Open **Firmware Update** with both halves cabled.

1. **Get latest firmware** downloads the Neuron and scanner images. The Neuron installs first through its loader, restarts and has its settings compared.
2. The page then offers the update for both halves. Confirm with the top left key again. The browser may ask for the keyboard's serial port. The right half updates before the left, and a half that already matches is skipped.
3. The keyboard restarts and the settings are compared once more.

**Update halves only** skips the Neuron. A local scanner `.bin` does the same. A Neuron from before this service, including `a1f14c33`, drops the request without writing, so update the Neuron first. If a half fails, keep it cabled, reconnect the keyboard and select **Update halves only**. When the left half does not connect, the top right key confirms instead.

The [update service](../crates/defy-half-loader/src/update.rs) accepts any sealed scanner image, not a fixed list. The host checks the whole image. The Neuron checks the half's loader, the seal and the start address before the first erase, never writes outside the image's own pages, reads back every byte against the SHA256 and writes the seal last. An interrupted half therefore stays in its loader and can be updated again.

### Return to stock

Follow the [Defy Wireless recovery steps](../README.md#return-to-stock) in desktop Bazecor. Hold the Neuron’s recovery button while connecting USB and flash the Neuron on its own. **Quit Bazecor, cable both halves to the Neuron and reopen Bazecor.** Run **Firmware Update** again to restore both keyscanners. Restoring your original layout in Bazecor requires a separate Bazecor backup. The automatic migration only restores settings to KeyHoarder.

## ZSA DFU

The same installer works with stock firmware and existing KeyHoarder installations. If you are already editing a connected Voyager or Moonlander, save or discard your changes and select **Firmware Update → Continue to USB update**. The editor disconnects before you enter DFU mode.

Keep your Oryx layout separately. A first install starts with the KeyHoarder factory layout. An update preserves both KeyHoarder settings slots. Neither app saves a ZSA firmware backup.

1. Choose your model and firmware. Follow the reset instructions and select **Check keyboard**.
2. Select **Install KeyHoarder** or **Update KeyHoarder**. Leave USB connected until verification finishes and the keyboard restarts.
3. Select **Connect ZSA Voyager** or **Connect ZSA Moonlander**. In the browser, choose the running keyboard in the connection prompt. The browser grants flashing access to the USB loader separately from editing access to the keyboard. If you cancel, use the same button to retry. Desktop editing requires Linux.

The [DFU driver](../crates/firmware-installer/src/dfu.rs) checks the installed model and retains only a SHA256 digest per page for comparison. It checks for changes before erasing, replaces only application pages and verifies all exposed pages before requesting a restart. The running USB IDs are `3297:1977` for Voyager and `3297:1969` for Moonlander.

On connection the installer can [clear a DFU error](https://www.st.com/resource/en/application_note/an3156-how-to-use-usb-dfu-protocol-in-bootloader-on-stm32-mcus-stmicroelectronics.pdf#page=8) once. The Moonlander revision A reported status `0x0A` in state 10 on 23 December 2026. After clearing the flag, the desktop check read all 128 pages and returned the loader to idle without erasing, programming or restarting. The installer requires idle after clearing the flag. Errors during a transfer or verification stop the operation.

The browser checks the DFU interface and memory map before reading flash. If WebUSB omits the interface name, the installer reads the USB configuration and string descriptors directly. A missing, unreadable or mismatched map stops the operation. These checks are independent of the application currently installed.

Voyager requires `3297:0791` and 124 pages of 2 KiB starting at `0x08002000`. This leaves the first 8 KiB intact. The GD32 loader is unsupported. Moonlander requires `0483:df11` and 128 pages of 2 KiB starting at `0x08000000`. This is a generic STM32 loader, so the installed image must also identify the expected keyboard revision. Both builds leave settings at `0x0801C000` and above untouched. For the desktop procedures see [Voyager](../README.md#zsa-voyager) and [Moonlander](../README.md#zsa-moonlander).

### Return to stock with Oryx

Close KeyHoarder, enter bootloader mode using the left half’s reset button and flash the matching layout in Oryx. The owner verified [this procedure on both ZSA models](../README.md#return-to-stock-with-oryx).

## Firmware versions

When a supported keyboard connects, the Configurator compares its reported version with the version of its controller image. A newer image adds an arrow to the Firmware button and the keyboard card in Keyboard Manager. Click either to see the installed and available versions. Installation always requires your choice. Virtual keyboards skip the check. A failed check leaves the editor and local file picker available.

The [Release workflow](../.github/workflows/release.yml) reads the major and minor numbers from the root [workspace version](../Cargo.toml) and uses the [GitHub Actions run number](https://docs.github.com/en/actions/reference/workflows-and-actions/variables) for the patch. With workspace version `0.1.0`, run 42 publishes release `0.1.42`. Local builds use the workspace version when `GITHUB_RUN_NUMBER` is absent.

The workflow rebuilds every target, including after changes to shared code. Within a major and minor series, it first builds each image with its previous version. An exact size and SHA256 match retains that version. A new or changed image gets the current release version. Changing the major or minor starts a new series. Compiler and linker changes can affect the bytes too.

After Pages deploys, the workflow tags the deployed commit, for example `v0.1.42`. The annotated tag contains the same manifest as the website. The next run reads it from this repository. A repeated run can reuse the tag only for the same commit and manifest. To reproduce the comparison locally, save the previous manifest outside the output directory and run `GITHUB_RUN_NUMBER=43 cargo xtask web-firmware previous-manifest.json`.

The top level `version` in `firmware/manifest.json` identifies the deployment. Each entry in `images` gives a file name, version, byte count and SHA256 digest. The Defy Neuron and keyscanner are independent images. The connected Defy reports the Neuron version. A scanner change alone does not prompt a Neuron update. Use the [coordinated updater](neuron-flash.md#coordinated-defy-update) to check both halves.

## Settings across updates

Save changes and export a TOML backup before flashing. Editing depends on the [configuration protocol](config-protocol.md) and recognised setting definitions. An older release with compatible settings remains editable. An unsupported protocol or unrecognised field definition stops loading. Use a matching Configurator to export settings before updating.

[Stored settings](settings-store.md#record) have stable field IDs. New fields start at their defaults. Normal updates keep the existing settings area. After a Neuron update the Configurator compares the reloaded settings with the saved state held in memory and warns if they differ. ZSA updates preserve and verify the settings pages. Automatic conversion and restore currently applies only to [installing from stock Defy firmware](#defy-first-install-preview).

## Building the web app

The [Release workflow](../.github/workflows/release.yml) builds the current revision before compiling WebAssembly. Install Python 3, Rust with `rust-src` and the targets `wasm32-unknown-unknown`, `thumbv7em-none-eabihf` and `thumbv6m-none-eabi`. Run these commands from the repository root.

```sh
cargo fetch --locked
cargo xtask web-firmware
export KEYHOARDER_WEB_FIRMWARE="$PWD/target/web-firmware"
cargo test --locked -p firmware-manifest -p firmware-installer -p neuron-loader
cargo web build
```

Use `cargo web serve` with the same environment for localhost. Without the environment variable the development app uses `https://keyhoarder.com/firmware/manifest.json`, just like desktop. If the service still only publishes [checksums](https://keyhoarder.com/firmware/SHA256SUMS), downloads remain available without update badges. The [firmware task](../tools/xtask/src/firmware.rs) reads the [manifests](keyboards.md#manifest), builds the selected STM32 images, uses the Neuron clock and settings build, and seals the shared RP2040 scanner image.

The [web build](../apps/configurator/xtask/src/main.rs) publishes the declared binaries, `manifest.json` and `SHA256SUMS` from `target/web-firmware/` to `target/web/firmware/`. Pages serves them under `https://keyhoarder.com/firmware/`. The [installer build](../crates/firmware-installer/build.rs) includes only the manifest in WebAssembly. Missing or altered images fail the build.

To disable update checks and hosted downloads at build time, omit the default `hosted-firmware` feature. Local file installation remains available. A fork can also remove `hosted-firmware` from the default feature list in the [Configurator manifest](../apps/configurator/Cargo.toml).

```sh
cargo build -p configurator --no-default-features
cargo web build --no-default-features
cargo web serve --no-default-features
```

Opening the app or browsing the catalogue downloads no firmware images. Selecting **Get latest firmware** downloads only the files for the selected keyboard. The [installer](../crates/firmware-installer/src/package.rs) checks the size, full digest and hardware format of every required image before offering USB access. It keeps the verified bytes in memory through the install. Resuming at the Neuron loader after a refresh requires fresh verification of the controller and scanner images. A failed download can be retried before flashing. The checksums identify the build outputs and do not attest to a hardware test or independent approval.

The Defy Wireless Neuron uses `dygma-defy-neuron-wireless.bin` and both cabled halves use `dygma-defy-neuron-wireless-keyscanner.bin`. The name identifies the controller hardware even when it is connected by cable. The wired Neuron is a separate hardware variant and has no build here.

The Corne Mini has no native firmware target. Its [ZMK build](https://github.com/KeyboardHoarders/zmk-config-cornemini2/blob/HEAD/build.yaml) produces separate UF2 files for the two nice!nano v2 controllers. Check the display variant, enter the bootloader on each side and [copy the matching UF2](https://zmk.dev/docs/user-setup) to the mounted drive.
