# Architecture

A keyboard is a manifest plus its hardware adapters. The firmware, Configurator and install catalogue use the same identifiers. Shared crates have no dependency on the Defy, its radio firmware or its bootloader. [Dependency checks](../packaging/release.py) follow normal and build dependencies across the workspace.

## From switch to host

| Responsibility | Shared component | Hardware supplies |
| --- | --- | --- |
| Layout and features | [keyboard-manifest](../crates/keyboard-manifest) and [keyboards](../crates/keyboards) | Matrix, switch positions, wiring, factory layers and capabilities |
| Input | [split-matrix](../crates/split-matrix) and [keyboard-links](../crates/keyboard-links) | Scan samples, connection transitions, radio or cable delivery |
| Behaviour | [keyboard-engine](../crates/keyboard-engine), [hid-reports](../crates/hid-reports) and [keyboard-lighting](../crates/keyboard-lighting) | Time, switches and LED outputs |
| Power | [Battery policy and filter](../crates/keyboard-links/src/battery.rs) | Sensor readings, status conversion, sample limits and refresh policy |
| Bluetooth | [keyboard-bluetooth](../crates/keyboard-bluetooth) | Slot key mapping, host stack, peer data and storage |
| Configuration | [config-protocol](../crates/config-protocol), [config-client](../crates/config-client) and [usb-composite](../crates/usb-composite) | HID reports and authenticated Bluetooth transport where available |
| Persistence | [keyboard-settings](../crates/keyboard-settings) and [settings-store](../crates/settings-store) | Flash layout, erase and write operations |

The [Defy controller](../firmware/dygma/defy/neuron-wireless) composes these components with the N2 loader, Dygma packet format, scanner sockets, RF gateway and S140 Bluetooth implementation. The [RP2040 scanner](../firmware/dygma/defy/rp2040) owns the physical matrix, LEDs, radio bridge and coprocessor. The [STM32F303 controller](../firmware/stm32f303) uses the same engine for the Moonlander and Voyager with local scanning, an I²C expander and board specific loader entry.

The [wired fixture](../fixtures/keyboards/example/wired/keyboard.toml) exercises a single matrix without radio, LEDs or battery. The [Corne Mini](../keyboards/foostan/corne-mini/keyboard.toml) exercises a split Bluetooth layout without the Defy RF path. Actual Corne firmware would still require its own scanner, controller and Bluetooth adapter.

## Live changes

The app owns a separate queue and state for each connected keyboard. It reads a checked snapshot and subscribes to changes. The same editor runs on desktop and WebAssembly. USB and Bluetooth share model validation and application of edits, with transport specific framing and restrictions. RF carries data between halves and the controller. A USB host still edits through HID while a half uses RF.

The system mixes events with timed work. Embassy tasks respond to transfers and signals. Layer, key and battery changes can reach the host without repeatedly requesting the whole state. Scanning a switch matrix, clocking SPI, maintaining a radio link, sampling batteries and waiting on host HID reads still involve timers or polling. No comparative latency, battery accuracy or energy measurements are implied.

See the [wire protocol](config-protocol.md), [settings records](settings-store.md) and [device guides](devices/README.md).

## Firmware and installers

The [builder](../tools/xtask/src/firmware.rs) reads install profiles. [firmware-manifest](../crates/firmware-manifest) stores and verifies the version, length and SHA256 of each image. [firmware-bundle](../crates/firmware-bundle) loads hosted or local packages and delegates validation to the selected [install driver](../apps/configurator/installers).

* **Defy** uses the stock Focus serial protocol for migration, sealed half images and the N2 loader. Live editing has a separate HID protocol. A stock install updates the scanners first. An update from KeyHoarder updates the controller first.
* **STM32** uses DFU, checks the flash map and installed model, preserves settings during an update and verifies pages before restart.

The build and installer both validate the supported Neuron profile. A matching checksum alone cannot establish whether an image belongs on a particular keyboard. [Add a keyboard](keyboards.md#add-a-keyboard) documents the manifest fields and loader requirements.
