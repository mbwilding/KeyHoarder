# KeyHoarder

[Open KeyHoarder](https://keyhoarder.com/) · [Quick start](docs/quick-start.md) · [Desktop overlay](docs/overlay.md) · [Configurator guide](apps/configurator/README.md) · [Desktop downloads](https://github.com/mbwilding/KeyHoarder/releases)

> [!WARNING]
> Flashing firmware can permanently damage your keyboard or erase settings. Check your exact model, back up your layout and read the [firmware disclaimer](DISCLAIMER.md) before installing or updating.

KeyHoarder is open source keyboard firmware and a live layout editor. Try a virtual keyboard in your browser without plugging anything in. On a keyboard running KeyHoarder, each edit takes effect as you make it. Choose **Discard changes** to go back or **Save changes** to keep the layout on your keyboard.

[![Editing RGBW colours and the underglow on a virtual Defy](docs/images/paint.png)](https://keyhoarder.com/)

## What you can do

### Build a layout

* **Remap keys and shortcuts.** Pick a key, type a shortcut or enter a key code. Choose QWERTY, Dvorak, Colemak or Workman for the picker. Assign media, system and lighting controls, or move, click and scroll with mouse keys.
* **Organise layers.** Name, copy or clear a layer and choose the one to start on. Hold a key to visit a layer, toggle it or switch to it. Apply a layer or modifier to just the next keystroke. Drag to swap keys and their colours, even across layers.
* **Give one key up to five actions.** For example, tap a thumb key for Space and hold it for Shift. You can also assign tap then hold, double tap and double tap then hold. Adjust timing and overlap to suit your typing.
* **Create chords.** Press two or more keys together for another action, such as Q and W for Escape. Choose the layer, how close together the presses must be and how long typing must pause first.

![Two keys assigned to Escape in the chord editor](docs/images/chords.png)

### Make one key run a sequence

Record a macro or build one from text, key presses, releases and delays. For example, [make one key type `()` and leave the cursor between the brackets](apps/configurator/README.md#create-a-macro). The timeline shows when to hold Shift, tap 9 and 0, release Shift and tap Left.

![The virtual Defy macro editor showing all five steps for typing parentheses and moving the cursor left](docs/images/macro-keys.png)

### See changes as you type

* **Follow the active layer** and see held keys light up in the editor. Expand the keyboard to practise a layout or turn off layer following to edit a different layer.
* **Paint keys and underglow** individually or in groups on each layer. Edit a shared palette in RGB, HSL or hex. On RGBW hardware you can set the white channel independently.
* **Choose a lighting effect.** Use layer colours, a solid colour, a rainbow, a moving wave or a trail behind each key press. Adjust animation speed, brightness and idle timers. The Defy has separate wired and wireless settings.
* **Tune typing and mouse controls.** Turn on Auto Shift to type a shifted character by holding its key, or use Caps Word to capitalise a single word. Adjust pointer speed, acceleration and scrolling.

### Desktop overlay and system tray

The [desktop app](https://github.com/mbwilding/KeyHoarder/releases) can show your active layer and highlight held keys over other apps. Layer changes appear instantly. Clicks pass through to the app underneath.

[![Desktop overlay showing the current Defy layer and held keys](docs/images/overlay.png)](docs/overlay.md)

Overlay starts **Off**. Open **Home → Settings → Overlay** and choose **Always**, **Other layers** or **On key**. Set a delay to skip brief layer changes. Choose the display, position and background colour, then adjust the fade in and fade out independently.

Tap an Overlay key to toggle the layout or hold it for a quick look. Each keyboard can have its own key. See the [overlay guide](docs/overlay.md) for supported firmware, setup and multiple keyboards.

Choose **Hide to tray** to keep the overlay running in the background. Right click the tray icon to check its status or change modes. To start hidden at sign in, enable **Start at login** and **Start in tray** in [desktop settings](apps/configurator/README.md#desktop-settings).

### Manage your keyboards

* **Connect several keyboards at once.** One keyboard opens directly by default. In the desktop app, turn off **Open editor for one keyboard** in **Home → Settings** to stay on Home. With several, use Home to check connections and battery readings, then switch between layouts without losing pending edits.
* **Use hardware controls where available.** Switch between Bluetooth hosts, set sleep and battery saving preferences, or assign the Moonlander's speaker and music controls.
* **Keep a copy of your layout.** [Save a TOML backup](apps/configurator/README.md#save-a-backup) including pending edits, restore it on a matching keyboard or return to factory defaults. Export virtual layouts before closing the app.
* **[Install and update firmware](docs/quick-start.md#first-installation)** over USB in desktop Chrome or Edge, or use the Windows, macOS or Linux app. The [latest release](https://github.com/mbwilding/KeyHoarder/releases/latest) includes firmware for every supported model. The Defy Wireless also supports updating just the halves.

## How KeyHoarder differs from Bazecor

[Bazecor](https://dygma.com/bazecor) configures keyboards running Dygma firmware. On a Defy with the Wireless Neuron, installing KeyHoarder replaces the firmware on the Wireless Neuron and both halves. The existing radio firmware stays in place.

| On the Defy | [Bazecor 1.14.0](https://github.com/Dygmalab/Bazecor/releases/tag/v1.14.0) with Dygma firmware | KeyHoarder |
| --- | --- | --- |
| Moving keys | [Select a key](https://support.dygma.com/hc/en-us/articles/22652578889501-How-to-customize-the-layout) to change its action. Set its colour in the colour editor. | Drag one key onto another to swap their actions and colours. Hold a layer key during the drag to swap across layers. |
| Trying edits | [Save the layout](https://github.com/Dygmalab/Bazecor/blob/v1.14.0/src/renderer/views/LayoutEditor.tsx#L685-L695) to send keys and colours using Focus over USB serial. | Try edits immediately over HID, then save or discard them together. |
| Seeing the active layer | [Layer Lens](https://dygma.com/blogs/product-development/never-forget-your-keyboard-layers-again-with-layer-lens) can show the layout in a desktop overlay when you change layers. | The editor and desktop [Overlay](apps/configurator/README.md#overlay) show live layers and held keys using the keyboard's HID reports. |
| White LEDs | [Calculates white from RGB](https://github.com/Dygmalab/Bazecor/blob/v1.14.0/src/renderer/views/LayoutEditor.tsx#L298-L311) when saving the palette. | Adjust white independently, including pure white with RGB set to zero. |
| Key assignments | Uses **Superkeys** for multiple actions and **Combos** for keys pressed together. | Assign up to five actions directly on a key. Open **Chords** to combine keys. |
| Auto Shift | [Enable it on individual keys](https://dygma.com/blogs/product-development/3-new-features-for-your-dygma-keyboard). | One setting covers letters, numbers and punctuation. Assigned hold actions take priority. |
| Several keyboards | [Device Manager](https://github.com/Dygmalab/Bazecor/blob/v1.14.0/src/renderer/views/DeviceManager.tsx#L104-L108) disconnects the current keyboard when switching to another. | Keep several keyboards connected and switch between them with separate pending edits. |
| Battery and connections | [Requests](https://github.com/Dygmalab/Bazecor/blob/v1.14.0/src/renderer/views/Wireless.tsx#L63-L75) the level and charging state of each half. | Home shows the host connection and each half’s battery and link (cable, RF or docked Bluetooth). Hover over a battery to see its voltage. |
| Return to USB | Open the [Bluetooth menu](https://support.dygma.com/hc/en-us/articles/22674044372381-How-to-switch-between-wired-RF-and-Bluetooth) and press the top left key. | Use the same menu or hold both outer top corner keys for one second and release. |
| Forget a Bluetooth host | Hold the red key below the slot for [three seconds](https://github.com/Dygmalab/NeuronWirelessLibs/blob/9454a60e2a772fbad5b954f00ae107286cd791be/Ble_manager/Ble_hmi.cpp#L22). | Hold the same key for one second. |

With both halves cabled, you can [switch to one of five Bluetooth hosts](docs/devices/dygma/defy.md#bluetooth) while the Neuron stays plugged into your computer for power. Typing moves to the selected host. You can also edit over Bluetooth if the host exposes the keyboard's configuration interface.

**Keep your original Bazecor JSON backup.** KeyHoarder can import compatible layouts, colours, macros, Superkeys, combos and preferences. Pairings and some settings do not transfer. You'll need the original backup if you [return to Dygma firmware](docs/devices/dygma/defy.md#return-to-stock).

### Defy Wireless Neuron status light

| Neuron light | What it means |
| --- | --- |
| Steady green | Normal operation on USB, RF or Bluetooth, even when the keyboard lights have timed out |
| Steady orange | The Bluetooth menu is open, the Neuron is waiting for a host or you need to enter a pairing code |
| Steady red | At least one half running on battery reports 20% or less |
| Green or red fading gently every five seconds | **True sleep** on RF or docked Bluetooth. Red still means low battery |

The Bluetooth prompt takes priority. The [two idle timers](docs/devices/dygma/defy.md#battery-readings-and-connection-status) let the keyboard lights go out before True sleep starts. The first key wakes both halves and still counts as a press.

## Choose your keyboard

The screenshots show a virtual Dygma Defy. Choose **Add virtual** on Home to explore a different layout. Available controls depend on the keyboard.

Firmware is available for the [Dygma Defy Wireless](docs/devices/dygma/defy.md), [ZSA Voyager](docs/devices/zsa/voyager.md) with STM32 and Ignition, and [ZSA Moonlander Mark I](docs/devices/zsa/moonlander.md) revision A. The [Foostan Corne Mini Choc](docs/devices/foostan/corne-mini.md) is a virtual preview only.

[Dygma Defy Wired](docs/devices/dygma/defy.md#wired-neuron-installation-and-updates) is **experimental**. The Configurator installs both halves, then you copy the UF2 to the Y-shaped Neuron. Installation and recovery still need hardware testing.

**Back up your layout first.** Installing KeyHoarder replaces the original firmware. Check your exact model and read the [installation and recovery instructions](docs/devices/README.md) before flashing.

Use desktop Chrome or Edge for USB in the browser. See [Linux permissions](docs/linux.md) and [what has been tested](docs/verification.md) before installing. KeyHoarder is an independent project.

## How it works

The Rust firmware, desktop app and WebAssembly app share keyboard descriptions, settings and a configuration protocol. Live configuration uses a separate HID interface. Each keyboard's profile tells the installer which firmware to use and how to install it.

[Build and test](CONTRIBUTING.md) · [Add a keyboard](docs/keyboards.md#add-a-keyboard) · [Architecture](docs/architecture.md) · [Device guides](docs/devices/README.md)

## Licence

Copyright © 2026 Matthew Wilding. Licensed under the [GNU General Public License, version 3 only](COPYING) (`GPL-3.0-only`). See also the [icon credits](apps/configurator/assets/icons/README.md).
