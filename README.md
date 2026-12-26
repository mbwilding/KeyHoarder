# KeyHoarder

[Open KeyHoarder](https://keyhoarder.com/) · [Quick start](docs/quick-start.md) · [Configurator guide](apps/configurator/README.md) · [Desktop downloads](https://github.com/mbwilding/KeyHoarder/releases)

KeyHoarder is open source keyboard firmware and a live layout editor. Try a virtual Defy in your browser without plugging anything in. On a keyboard running KeyHoarder, each edit takes effect as you make it. Choose **Discard changes** to go back or **Save changes** to keep the layout on your keyboard.

[![Editing RGBW colours and the underglow on a virtual Defy](docs/images/paint.png)](https://keyhoarder.com/)

## What you can do

* Drag a key to swap both its action and its colour. Hold a layer key during the drag to swap across layers.
* See the keys you press and follow the active layer. Set up tap and hold actions, chords, macros, mouse controls and shortcuts.
* Paint individual keys and strips. On the Defy you can control the white LED separately and choose different brightness levels for cable and battery use.
* Connect several keyboards at once. Home shows each keyboard, its connection and any battery readings it reports.
* Switch a Defy to a Bluetooth device while the Neuron stays plugged into your computer. [Hold both outer top corners](docs/devices/dygma/defy.md#return-to-usb) to return to USB.

![Two keys assigned to Escape in the chord editor](docs/images/chords.png)

## Choose your keyboard

The editor works with KeyHoarder firmware. Installing it replaces the original firmware. **Back up your layout first.** Check your model and read its recovery steps before flashing.

| Keyboard | Hardware | Install and update | Go back |
| --- | --- | --- | --- |
| Dygma Defy | Wireless Neuron, both halves cabled for installation | [Defy guide](docs/devices/dygma/defy.md) | [Bazecor](docs/devices/dygma/defy.md#return-to-stock) |
| ZSA Voyager | STM32 with Ignition | [Voyager guide](docs/devices/zsa/voyager.md) | [Oryx](docs/devices/zsa/voyager.md#return-to-stock) |
| ZSA Moonlander Mark I | Revision A | [Moonlander guide](docs/devices/zsa/moonlander.md) | [Oryx](docs/devices/zsa/moonlander.md#return-to-stock) |
| Foostan Corne Mini Choc | Virtual preview only | [Try the layout](docs/devices/foostan/corne-mini.md) | No firmware changes |

Use desktop Chrome or Edge for USB in the browser. See [Linux permissions](docs/linux.md) and [what has been tested](docs/verification.md) before installing. KeyHoarder is an independent project.

## How it works

The Rust firmware, desktop app and WebAssembly app share keyboard descriptions, settings and a configuration protocol. Live configuration uses a separate HID interface. The Defy installer uses serial when migrating from stock firmware. The Defy uses Dygma's existing radio firmware.

[Build and test](CONTRIBUTING.md) · [Add a keyboard](docs/keyboards.md#add-a-keyboard) · [Architecture](docs/architecture.md) · [Device guides](docs/devices/README.md)

## Licence

Copyright © 2026 Matthew Wilding. Licensed under the [GNU General Public License, version 3 only](COPYING) (`GPL-3.0-only`). See also the [icon credits](apps/configurator/assets/icons/README.md).
