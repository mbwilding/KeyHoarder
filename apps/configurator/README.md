# Using the Configurator

[Open KeyHoarder](https://keyhoarder.com/) · [Install or update firmware](../../docs/quick-start.md) · [Build the app](../../CONTRIBUTING.md)

## Home

The logo takes you Home. The keyboard menu switches between open layouts. Each keyboard keeps its own pending edits. Use **Details** to check its identity and connection before editing or updating it. A virtual keyboard has a **Virtual** label.

![Home showing a virtual Defy with a battery reading for each half](../../docs/images/home.png)

The host connection and the links to each half can differ. For example, a Defy Neuron can be plugged into USB while one half uses RF and the other is cabled. Missing battery data means the device has no current reading. The editor updates when the firmware reports a change.

## Edit a key

Select a key on the top keyboard and pick an action below. The lower keyboard can use QWERTY, Dvorak, Colemak or Workman. This changes the picker, leaving the connected keyboard alone. Use the action slots for **Tap**, **Hold**, **Tap then hold**, **Double tap** and **Double tap hold** where supported.

![Defy layout and action picker](../../docs/images/defy.png)

* Drag to swap a pair of keys and their colours. To swap across layers, keep dragging while pressing the physical layer key. Drop on the destination layer. Escape cancels a drag.
* Use the layer menu to rename, copy or clear a layer. The eye follows physical layer changes. Turn it off to work on a different layer.
* Expand the layout to watch held keys. Press Escape to return to editing.
* In **Chords**, choose the keys to press together and the action they should produce. In **Macros**, build a sequence of keys, text and delays. Test in a blank editor before saving.

![Held keys highlighted on the active layer](../../docs/images/live.png)

## Lighting

In **Colors**, select a palette entry and edit the channels or choose **HSL**. Palette edits affect every layer using that entry. **Paint** assigns the chosen entry to keys and LEDs on the current layer.

Voyager and Moonlander use `#RRGGBB`. Defy uses `#RRGGBBWW`. A six digit value leaves the white channel alone. Use `#000000ff` for white alone. Under **Settings → Lighting**, choose brightness and idle limits for the current hardware. Defy has separate wired and wireless levels. [Bluetooth and battery controls](../../docs/defy.md#bluetooth) are specific to supported hardware.

## Save a backup

Use **Settings → Backups → Save a backup** to export a TOML file, including unsaved edits. Keep it somewhere private. Macros can contain sensitive text. Use **Restore a backup** on the matching keyboard, test the result, then save the changes. A Defy can also import a compatible Bazecor JSON backup. Keep the original file for returning to Bazecor.

![Saving and restoring layouts from Settings](../../docs/images/settings-backups.png)

## Virtual keyboards

Choose **Add virtual** on Home, then search or choose a brand. A virtual keyboard uses the same manifest and editor as the physical layout. No hardware is contacted when editing the preview.

Try **Foostan → Corne Mini Choc** for a 36 key example based on the [Mini ZMK keymap](https://github.com/KeyboardHoarders/zmk-config-cornemini2). Hold the middle left thumb for NavNum, the middle right for Symbols or both for System. Bluetooth profile labels are previews. KeyHoarder has no Corne firmware or installer.
