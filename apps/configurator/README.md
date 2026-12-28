# Using the Configurator

[Open KeyHoarder](https://keyhoarder.com/) · [Install or update firmware](../../docs/quick-start.md) · [Build the app](../../CONTRIBUTING.md)

> [!WARNING]
> Flashing firmware can permanently damage your keyboard or erase settings. Check your exact model, back up your layout and read the [firmware disclaimer](../../DISCLAIMER.md) before installing or updating.

## Home

The logo takes you Home. The keyboard menu switches between open layouts. Each keyboard keeps its own pending edits. Use **Details** to check its identity and connection before editing or updating it. The screenshots show a virtual Dygma Defy. The controls you see depend on your keyboard.

![Home showing a virtual Defy with a battery reading for each half](../../docs/images/home.png)

**Host** shows how the Configurator reaches the keyboard over USB or Bluetooth. On a Defy with a Wireless Neuron, both halves can show **RF** while the Neuron shows **Host · USB**. A cabled half shows **Cable**. With the Neuron docked, connected halves report **Bluetooth**.

Choose **Dygma Defy Wired** to preview the USB model without battery or wireless controls. A wired Neuron running KeyHoarder supports live editing over USB. Use the [experimental wired installation and recovery guide](../../docs/devices/dygma/defy.md#wired-neuron-installation-and-updates) for this model.

Hover over a battery on Home, in the editor header or under **Settings → Battery** to see the latest voltage when the keyboard reports it. For example, **3.972 V** is the last measurement for that half. The percentage is a smoothed estimate.

**Connected** means the half is online but its link type is unknown. **No battery reading** means there is no current percentage.

The editor updates when the keyboard reports a change. Older firmware can report battery changes without reporting a change of connection. If you see **Refresh status**, use it after moving a cable to check the latest readings.

## Edit a key

Select a key on the top keyboard and pick an action below. The lower keyboard can use QWERTY, Dvorak, Colemak or Workman. This changes the picker, leaving the connected keyboard alone. Use the action slots for **Tap**, **Hold**, **Tap then hold**, **Double tap** and **Double tap hold** where supported.

![Defy layout and action picker](../../docs/images/defy.png)

* Drag to swap a pair of keys and their colours. To swap across layers, keep dragging while pressing the physical layer key. Drop on the destination layer. Escape cancels a drag.
* Use the layer menu to rename, copy or clear a layer. The eye follows physical layer changes. Turn it off to work on a different layer.
* Expand the layout to watch held keys. Press Escape to return to editing.
* In **Chords**, choose the keys to press together and the action they should produce.

![Held keys highlighted on the active layer](../../docs/images/live.png)

## Create a macro

This example types `()` and moves the cursor between the brackets. It assumes your computer uses a US keyboard layout.

1. Select the key you want to use, then choose **Tap → Macros → New macro**.
2. Choose **Text**, enter `()` and select **Add to timeline**. The editor adds the Shift presses needed to type the brackets.
3. Choose **Keys** and click the left arrow once. The preview now reads `()[Left]`.
4. Choose **Back to keys** and select `()[Left]` under **Assign a macro**.
5. On a physical keyboard, try the key in a blank text editor. Type a letter to check it lands between the brackets, then choose **Save changes** in the Configurator.

![The macro timeline shows Shift held for 9 and 0, released before tapping Left](../../docs/images/macro-keys.png)

Drag a step along the timeline to reorder it. The other steps slide aside to show where it will land. Hold it near either edge to scroll. Press **Escape** or release outside the timeline to cancel. You can also select a step and use the arrow buttons to move it one place at a time.

## Lighting

In **Colors**, select a palette entry and edit the channels or choose **HSL**. Palette edits affect every layer using that entry. **Paint** assigns the chosen entry to keys and LEDs on the current layer.

Enter `#RRGGBB` for red, green and blue. If the keyboard has a white channel, use `#RRGGBBWW` to set it too. Six digits leave the white channel unchanged. Use `#000000ff` for white alone.

Under **Settings → Lighting**, choose brightness and idle limits. Some keyboards offer separate wired and wireless settings.

## Save a backup

Use **Settings → Backups → Save a backup** to export a TOML file, including unsaved edits. Keep it somewhere private. Macros can contain sensitive text. Use **Restore a backup** on the matching keyboard, test the result, then save the changes.

Keep the backup you made before installing KeyHoarder in case you want to restore your original firmware. See your [device guide](../../docs/devices/README.md) for supported imports and recovery steps.

![Saving and restoring layouts from Settings](../../docs/images/settings-backups.png)

## Virtual keyboards

Choose **Add virtual** on Home, then search or choose a brand. A virtual keyboard uses the same manifest and editor as the physical layout. No hardware is contacted when editing the preview.

Some layouts are available only as previews. Check the [device list](../../docs/devices/README.md) before buying or flashing a keyboard.
