# Device guides

> [!WARNING]
> Flashing firmware can permanently damage your keyboard or erase settings. Check your exact model, back up your layout and read the [firmware disclaimer](../../DISCLAIMER.md) before installing or updating.

Choose your model and check the hardware revision before installation. A matching USB ID alone cannot identify every supported controller. See the [compatibility matrix](../verification.md) for physical testing and known limits.

| Brand | Model | Hardware | Restore original firmware |
| --- | --- | --- | --- |
| Dygma | [Defy Wireless](dygma/defy.md) | Wireless Neuron | [Bazecor](dygma/defy.md#wireless-neuron) |
| Dygma | [Defy Wired](dygma/defy.md#wired-neuron-installation-and-updates) | Wired Neuron (experimental) | [Stock UF2 and both scanners](dygma/defy.md#wired-neuron) |
| ZSA | [Moonlander Mark I](zsa/moonlander.md) | Revision A | [Oryx](zsa/moonlander.md#return-to-stock) |
| ZSA | [Voyager Classic](zsa/voyager-classic.md) | STM32 with Ignition | [Oryx](zsa/voyager-classic.md#return-to-stock) |
| Foostan | [Corne Mini (36 keys)](foostan/corne-mini-36.md) | nice!nano v2, S140 6.1.1, USB and Bluetooth | [Original ZMK images](foostan/corne-mini-36.md#return-to-zmk) |

## Hardware references

* **Defy.** [Stock compatibility](dygma/defy/compatibility.md), [SPI timings and recovery](dygma/defy/wired-protocol.md), [flash and erase limits](dygma/defy/memory.md) and [settings storage](../settings-store.md).
* **Moonlander and Voyager Classic.** Both use [STM32F303 firmware](../../firmware/targets/zsa-wired). Their [Moonlander](zsa/moonlander.md#revision-a-firmware) and [Voyager Classic](zsa/voyager-classic.md#firmware-crate) profiles specify different flash maps and loader entry points.

For development, see the [architecture](../architecture.md), [keyboard manifest guide](../keyboards.md#add-a-keyboard) and [offline tests](../harness.md).
