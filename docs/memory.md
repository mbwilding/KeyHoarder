# Wireless Neuron memory and erase limits

All ranges exclude their end address. Each flash page is 4096 bytes. Stock application limits, reserved flash and the tested rollback boundary are separate constraints.

## Build limits

The [tagged linker script](https://github.com/Dygmalab/NeuronWireless_defy/blob/2fa34ead601bb6f257e3a9cb644f1125f73ba323/build/init/device/nRF52833_QIAA/flash.ld) and RF host README at `983721e` specify the following reservations. The [offline release check](defy-2.6.0.md#repeat-the-release-check) confirms only the bytes from `0x27000..0x52758`.

| Range | Use |
| --- | --- |
| `0x00000..0x01000` | Nordic master boot record (MBR) |
| `0x01000..0x27000` | S140 SoftDevice |
| `0x27000..0x2E000` | RF host, including 4912 bytes of `0xFF` from `0x2CCD0` |
| `0x2E000..0x52758` | Stock 2.6.0 application, final page ends at `0x53000` |
| `0x20000000..0x20005978` | Lower RAM reserved for the system |
| `0x20005978..0x20009400` | RF host RAM |
| `0x20009400..0x20020000` | Application RAM, 91 KiB including stack |

The RF vector pair is `0x20009400`, `0x287F5`. The stock application pair is `0x20020000`, `0x4C935`. The first word is the initial descending stack pointer. The second contains the Thumb bit. These values establish image locations only. Interrupt forwarding and startup state still need verification.

The [Rust linker](../firmware/dygma/defy/neuron-wireless/memory.x) allows 244 KiB for the application. Check load bytes including initialisers copied to RAM, runtime extents including zeroed data, and worst case stack use separately.

### Bluetooth and settings pages

The [shared addresses](../crates/dygma-device/src/defy/memory.rs) apply to our firmware with the verified N2 layout. The [CLI](../tools/neuron-inspect/src/elf.rs) and [Configurator loader](../crates/neuron-loader/src/lib.rs) check the padded image against the same ceiling. An image ending exactly on the ceiling fails because the final pad word would fall outside the range.

| Flash range | Use |
| --- | --- |
| `0x2E000..0x6B000` | Application, including the final loader padding |
| `0x6B000..0x6C000` | Guard page |
| `0x6C000..0x6E000` | Two alternating Bluetooth peer records |
| `0x6E000..0x6F000` | Active Bluetooth slot log |
| `0x6F000..0x75000` | Existing layout and settings slots |
| `0x75000..0x77000` | Stock EEPROM |

## Distribution limits

The layout above describes address ownership. The [dock recovery rehearsal](../tools/xtask/src/trial.rs) uses a stricter rollback range ending at `0x5A000`. From `0x2E000` this allows 180,224 bytes. Check the sealed application, stack, and scanner package independently with `cargo xtask web-firmware`. Run `cargo xtask trial --dock-recovery-check` with the pinned local inputs when changing the controller or its update path.

The [stock map](defy-2.6.0.md#memory-and-startup) is version dependent. Dygma FDS data at `0x72000..0x75000` overlaps the second KeyHoarder settings slot. Bluetooth peers need pairing again. The N2 request page starts at `0x7F000`. Loader entry and settings backup are separate operations. Do not infer a safe erase range from an application version alone.
