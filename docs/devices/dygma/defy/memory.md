# Wireless Neuron memory and erase limits

All ranges exclude their end address. Each flash page is 4096 bytes. Stock application limits, reserved flash and the tested rollback boundary are separate constraints.

## Build limits

The [Dygma linker script](https://github.com/Dygmalab/NeuronWireless_defy/blob/2fa34ead601bb6f257e3a9cb644f1125f73ba323/build/init/device/nRF52833_QIAA/flash.ld) and the RF host memory reservations apply to the [Wireless Neuron 2.6.0 layout](compatibility.md#memory-and-startup). Keep the system and radio regions intact during updates.

| Range | Use |
| --- | --- |
| `0x00000..0x01000` | Nordic master boot record (MBR) |
| `0x01000..0x27000` | S140 SoftDevice |
| `0x27000..0x2E000` | RF host and reserved padding |
| `0x2E000..0x52758` | Stock 2.6.0 application, final page ends at `0x53000` |
| `0x20000000..0x20005978` | Lower RAM reserved for the system |
| `0x20005978..0x20009400` | RF host RAM |
| `0x20009400..0x20020000` | Application RAM, 91 KiB including stack |

The [Rust linker](../../../../firmware/dygma/defy/neuron-wireless/memory.x) allows 244 KiB for the application. Check load bytes including initialisers copied to RAM, runtime extents including zeroed data, and worst case stack use separately.

### Bluetooth and settings pages

The [shared addresses](../../../../crates/dygma/device/src/defy/memory.rs) apply to our firmware with the verified N2 layout. The [CLI](../../../../tools/dygma/defy/neuron-inspect/src/elf.rs) and [Configurator loader](../../../../crates/dygma/neuron-loader/src/lib.rs) check the padded image against the same ceiling. An image ending exactly on the ceiling fails because the final pad word would fall outside the range.

| Flash range | Use |
| --- | --- |
| `0x2E000..0x6B000` | Application, including the final loader padding |
| `0x6B000..0x6C000` | Guard page |
| `0x6C000..0x6E000` | Two alternating Bluetooth peer records |
| `0x6E000..0x6F000` | Active Bluetooth slot log |
| `0x6F000..0x72000` | Layout and settings slot A, three pages |
| `0x72000..0x75000` | Layout and settings slot B, three pages |
| `0x75000..0x77000` | Stock EEPROM |
| `0x77000..0x7E000` | Reserved for the supported N2 loader |
| `0x7E000..0x7F000` | MBR parameters |
| `0x7F000..0x80000` | N2 request page |

## Saving settings

The [settings store](../../../settings-store.md) alternates between two slots. A stock update can erase slot A and stock Bluetooth storage overlaps slot B. Export a KeyHoarder backup before [returning to stock](../defy.md#return-to-stock).

The [board adapter](../../../../firmware/dygma/defy/neuron-wireless/src/nvmc/store.rs) is enabled by `first-save`. Its boot buffer fits the slot payload so a longer record with unknown sections can still be checked. Saving only reserves the current maximum record size. It accepts settings reads, writes and erases only inside `0x6F000..0x75000`. It verifies each erased page and writes only to blank words while USB power is stable and the watchdog is stopped. The store is used only when the MBR and UICR agree on the loader at `0x77000`.

The Neuron erases each page in 100 intervals of 1 ms, keeping the cumulative 100 ms erase time. See the [nRF52833 flash specification](https://docs.nordicsemi.com/r/bundle/ps_nrf52833/page/nvmc.html?section=register.ERASEPAGEPARTIALCFG). A timer gives the wired scanners 1 ms to exchange data after each interval and before each batch of up to 16 words. A single executor yield could start another erase before a scanner retried. The Bluetooth peer store uses ten 10 ms intervals. The [scanner replay](../../../../firmware/dygma/defy/rp2040/src/board/tests.rs) checks both lighting and typing during saves.

## Distribution limits

The layout above describes address ownership. The [dock recovery rehearsal](../../../../tools/xtask/src/trial.rs) uses a stricter rollback range ending at `0x5A000`. From `0x2E000` this allows 180,224 bytes. Check the sealed application, stack, and scanner package independently with `cargo xtask web-firmware`. Run `cargo xtask trial --dock-recovery-check` with the pinned local inputs when changing the controller or its update path.

The [stock map](compatibility.md#memory-and-startup) is version dependent. Check the loader layout before erasing any pages. Pair Bluetooth devices again after returning to stock.

## Image padding

The supported N2 loader programs one extra word after a page aligned application. The [image check](../../../../tools/dygma/defy/neuron-inspect/src/elf.rs) includes one erased word in that case so the requested erase covers the entire write. Count this padding when checking the [distribution limit](#distribution-limits).
