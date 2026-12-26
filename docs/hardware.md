# Hardware references

## Defy Wireless

* [Stock 2.6.0](defy-2.6.0.md) records source revisions, USB descriptors, startup and the half protocol. Keep the stock RF host and S140 regions intact.
* [Flash map](memory.md) lists the reserved pages, rollback limit and current loader checks. The [settings store](settings-store.md) describes alternating slots, atomic commit and interrupted save tests.
* [Stock half timing](stock-half.md) covers SPI and reconnect deadlines. KeyHoarder keeps uninterrupted Neuron work well under 2 ms. See [record streaming](config-protocol.md#loading-a-keyboard).
* The [battery monitor](../firmware/dygma/defy/rp2040/src/power.rs) reads the coprocessor. Charging remains under hardware control. The sensor, status decoding and request schedule belong to the adapter. The [shared filter](../crates/keyboard-links/src/battery.rs) handles repeated samples, unavailable readings and refresh policy.
* [Scanner update](../crates/defy-half-loader/src/update.rs) checks the loader, start address and seal, verifies the transferred image and writes the seal last. The stock migration bridge uses block checks and program validation. Keep the two operations separate when testing power loss.
* The [Neuron](../firmware/dygma/defy/neuron-wireless) starts the USB and RF gateway or switches to S140 for Bluetooth. On a cabled Bluetooth session the Neuron remains powered over USB. Docked operation uses the left half to reach the other half. The [user guide](defy.md#bluetooth) covers pairing and returning to USB.

## ZSA

Both controllers share [STM32F303 firmware](../firmware/stm32f303). Their flash maps and entry points differ. See the [Voyager wiring](voyager.md#wiring) and [Moonlander revision A](moonlander.md#revision-a-firmware) references. Neither installer supports arbitrary devices sharing the DFU identifiers.

## Evidence

Use the [verification matrix](verification.md) to distinguish a simulated check from operation on a physical device. The [offline harness](harness.md) describes the pinned vendor inputs for replay.
