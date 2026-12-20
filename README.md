# Build and flash keyboard firmware

Run these commands in Bash from the repository root on Linux. Use `nix develop` for Rust and Cargo, or install stable Rust and run `rustup target add thumbv7em-none-eabihf`. Run `cargo xtask keyboards` to list the boards.

| Keyboard | Update method |
| --- | --- |
| [ZSA Voyager](#zsa-voyager) | Physical reset button and `dfu-util` 0.11 for the STM32 model |
| [Dygma Defy](#dygma-defy) | Wireless Neuron running this project's HID firmware, with both halves cabled |

Before flashing, save any edits and export a settings backup from **Settings** in the [Configurator](apps/configurator/README.md) using a version compatible with the installed firmware. Keep the backup outside the repository. Have another keyboard available and keep USB connected throughout the write and verification.

## ZSA Voyager

Build the application and convert the ELF to a raw binary.

```sh
cargo xtask firmware zsa/voyager &&
  cargo xtask image bin target/thumbv7em-none-eabihf/release/zsa-voyager target/voyager.bin
```

Install `dfu-util` separately if needed (`nix shell nixpkgs#dfu-util`). Close the Configurator, press the Voyager's reset button once and run `dfu-util -l`.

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

The keyboard should return as **ZSA Voyager** (`3297:1977`). Check the saved layout in the Configurator or run the [attached keyboard test](#verify-the-install). The [Voyager firmware](docs/voyager.md#firmware-crate) does not yet drive the LEDs or support flashing from the Configurator.

## Dygma Defy

This guide covers the **Wireless Neuron** controller. The wired Neuron and the two half controllers use different firmware. If the keyboard still runs stock firmware, start with the [recovery checklist](docs/recovery.md#approval-and-rollback-checklist) and [stock trial and rollback notes](docs/neuron-flash.md#guarded-trial-and-stock-rollback). Stock software loader entry can erase settings.

### Check the build

```sh
cargo xtask firmware dygma/defy
```

This produces `target/thumbv7em-none-eabihf/release/dygma-neuron-wireless`. **Do not install this standard build on the trial keyboard.** It lacks the trial clock changes, persistent Save and key entry to the loader.

### Prepare an upgrade

**Current limitation, 20 December 2026.** The [guarded installer](tools/neuron-inspect/src/guarded.rs) still targets the previous upgrade from CRC32 `a14167c5` to `53dba730`. The owner's Defy already runs `53dba730`. Its settings protocol requires a backup client built from `81c0b15`. The next upgrade needs updated source and candidate pins and a successful rehearsal before entering the loader. Do not reuse the historical write command.

1. Close Bazecor and the Configurator. Check access to the Neuron's internal recovery button. Use the matching client to [identify the device and back up settings](docs/neuron-flash.md#settings-backup-and-restore).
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

For compatible HID builds that the Configurator can already load, [Firmware Update](docs/neuron-flash.md#installing-from-the-configurator) accepts an application binary. Set `candidate` to the directory printed above.

```sh
cargo xtask image bin "${candidate:?Set candidate to the reviewed directory}/neuron-wireless.elf" target/defy.bin
sha256sum target/defy.bin
```

Check the SHA256 against the reviewed application digest. Open the [browser Configurator](https://mbwilding.github.io/keyboard/) in Chrome or Edge, or run `(cd apps/configurator && cargo run)`. Connect to the Defy, open **Firmware Update**, choose `target/defy.bin` and confirm installation. Press the top left key when prompted. In the browser, select the Neuron loader in the serial chooser. Wait for CRC32 verification, restart and the settings comparison.

## Verify the install

Close other keyboard clients and run the test for the connected board.

```sh
(cd apps/configurator && ATTACHED="ZSA Voyager" cargo test an_attached -- --ignored --nocapture)
# For the Defy
(cd apps/configurator && ATTACHED="Dygma Defy" cargo test an_attached -- --ignored --nocapture)
```

For previously saved settings, expect `Loaded`. Check the layout against the backup before saving anything. If needed, restore a compatible record, verify the live layout, then press **Save**. Test typing and layer changes on both halves. Unplug and reconnect the keyboard and check the saved layout again.
