# KeyHoarder

[Open KeyHoarder](https://keyhoarder.com/) · [Quick start](docs/quick-start.md) · [Configurator guide](apps/configurator/README.md) · [Desktop downloads](https://github.com/mbwilding/KeyHoarder/releases)

KeyHoarder is open source keyboard firmware and a live layout editor. Try a virtual keyboard in your browser without plugging anything in. On a keyboard running KeyHoarder, each edit takes effect as you make it. Choose **Discard changes** to go back or **Save changes** to keep the layout on your keyboard.

[![Editing RGBW colours and the underglow on a virtual Defy](docs/images/paint.png)](https://keyhoarder.com/)

## What you can do

### Build a layout

* **Remap keys and shortcuts.** Pick a key, type a shortcut or enter a key code. Choose QWERTY, Dvorak, Colemak or Workman for the picker. Assign media, system and lighting controls, or move, click and scroll with mouse keys.
* **Organise layers.** Name, copy or clear a layer and choose the one to start on. Hold a key to visit a layer, toggle it or switch to it. Apply a layer or modifier to just the next keystroke. Drag to swap keys and their colours, even across layers.
* **Give one key up to five actions.** For example, tap a thumb key for Space and hold it for Shift. You can also assign tap then hold, double tap and double tap then hold. Adjust timing and overlap to suit your typing.
* **Create chords.** Press two or more keys together for another action, such as Q and W for Escape. Choose the layer, how close together the presses must be and how long typing must pause first.
* **Record or build macros.** Record taps and modifiers, then add text, individual presses and releases, or delays. Reorder steps and run the macro on the keyboard to test it.

![Two keys assigned to Escape in the chord editor](docs/images/chords.png)

### See changes as you type

* **Follow the active layer** and see held keys light up in the editor. Expand the keyboard to practise a layout or turn off layer following to edit a different layer.
* **Paint keys and underglow** individually or in groups on each layer. Edit a shared palette in RGB, HSL or hex. On RGBW hardware you can set the white channel independently.
* **Choose a lighting effect.** Use layer colours, a solid colour, a rainbow, a moving wave or a trail behind each key press. Adjust animation speed, brightness and idle timers. The Defy has separate wired and wireless settings.
* **Tune typing and mouse controls.** Turn on Auto Shift to type a shifted character by holding its key, or use Caps Word to capitalise a single word. Adjust pointer speed, acceleration and scrolling.

### Manage your keyboards

* **Connect several keyboards at once.** One keyboard opens directly. With several, use Home to check connections and battery readings, then switch between layouts without losing pending edits.
* **Use hardware controls where available.** Switch between Bluetooth hosts, set sleep and battery saving preferences, or assign the Moonlander's speaker and music controls.
* **Keep a copy of your layout.** [Save a TOML backup](apps/configurator/README.md#save-a-backup) including pending edits, restore it on a matching keyboard or return to factory defaults. Export virtual layouts before closing the app.
* **[Install and update firmware](docs/quick-start.md#first-installation)** over USB in desktop Chrome or Edge, or use the Windows, macOS or Linux app. Choose the latest release or a local image for your model. The Defy also supports updating just the halves.

## How KeyHoarder differs from Bazecor

[Bazecor](https://dygma.com/bazecor) configures keyboards running Dygma firmware. On a Defy, installing KeyHoarder replaces the firmware on the Wireless Neuron and both halves. The existing radio firmware stays in place.

| On the Defy | Bazecor with Dygma firmware | KeyHoarder |
| --- | --- | --- |
| Live configuration | Sends Focus commands over USB serial. | Uses a separate HID interface. Try key and lighting edits together, then save or discard them. |
| Battery and connections | Requests the level and charging state of each half. | The keyboard sends changes to Home, including each half's battery reading and whether it uses a cable or RF. |
| Key assignments | Uses **Superkeys** for multiple actions and **Combos** for keys pressed together. | Assign up to five actions directly on a key. Open **Chords** to combine keys. |
| Forget a Bluetooth host | Hold the delete key for three seconds. | Hold the red key below the slot for one second. |

With both halves cabled, you can [switch to one of five Bluetooth hosts](docs/devices/dygma/defy.md#bluetooth) while the Neuron stays plugged into your computer for power. Typing moves to the selected host. You can also edit over Bluetooth if the host exposes the keyboard's configuration interface. To return to USB, hold both outer top corner keys together for one second, then release them.

**Keep your original Bazecor JSON backup.** KeyHoarder can import compatible layouts, colours, macros, Superkeys, combos and preferences. Pairings and some settings do not transfer. You'll need the original backup if you [return to Dygma firmware](docs/devices/dygma/defy.md#return-to-stock).

## Choose your keyboard

The screenshots show a virtual Dygma Defy. Choose **Add virtual** on Home to explore a different layout. Available controls depend on the keyboard.

Firmware is available for the [Dygma Defy](docs/devices/dygma/defy.md) with Wireless Neuron, [ZSA Voyager](docs/devices/zsa/voyager.md) with STM32 and Ignition, and [ZSA Moonlander Mark I](docs/devices/zsa/moonlander.md) revision A. The [Foostan Corne Mini Choc](docs/devices/foostan/corne-mini.md) is a virtual preview only.

**Back up your layout first.** Installing KeyHoarder replaces the original firmware. Check your exact model and read the [installation and recovery instructions](docs/devices/README.md) before flashing.

Use desktop Chrome or Edge for USB in the browser. See [Linux permissions](docs/linux.md) and [what has been tested](docs/verification.md) before installing. KeyHoarder is an independent project.

## How it works

The Rust firmware, desktop app and WebAssembly app share keyboard descriptions, settings and a configuration protocol. Live configuration uses a separate HID interface. Each keyboard's profile tells the installer which firmware to use and how to install it.

[Build and test](CONTRIBUTING.md) · [Add a keyboard](docs/keyboards.md#add-a-keyboard) · [Architecture](docs/architecture.md) · [Device guides](docs/devices/README.md)

## Licence

Copyright © 2026 Matthew Wilding. Licensed under the [GNU General Public License, version 3 only](COPYING) (`GPL-3.0-only`). See also the [icon credits](apps/configurator/assets/icons/README.md).
