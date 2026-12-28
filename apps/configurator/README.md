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

## Desktop downloads and updates

On the web, **Home** offers the desktop download for your operating system. If the browser cannot identify a supported system, **Desktop downloads** opens the release page.

The official desktop app checks for a newer app when it starts and once a day while running. An arrow on the Home logo means a download is available. Open Home to see the version and download it. KeyHoarder never installs an app update automatically.

On **Home**, choose a **Theme** and turn off **Check for app updates** if you use a package manager. Both preferences apply to all keyboards on this computer. Firmware checks are separate.

## Overlay

You can assign **Overlay** in the web or desktop Layout Editor. Select a key, then choose **Media & LED → System → Overlay**. For a key that already types a letter, select its **Hold** action first to keep the letter on tap. Save the layout to keep your change.

The key needs updated controller firmware and the desktop app running with the keyboard connected. On a Defy the controller is the Neuron. The browser cannot show Overlay over other apps.

In the desktop app, open a keyboard and choose **Settings → Overlay**. Use **Preview for 3s** to check the position, width and opacity. Overlay hides while you use KeyHoarder so you can reach the controls.

* **Always** shows the active layer and highlights held keys over other apps.
* **Other layers** shows the layout until you return to your default layer.
* **On key** is the default. Tap a dedicated Overlay key to show or hide it. Hold for a quick look and release to return to the previous state. A key with Overlay assigned only to **Hold** shows it temporarily.
* **Off** disables Overlay for this keyboard.

Switch to another app, minimise KeyHoarder or choose **Hide to tray**. Clicks pass through Overlay. If several keyboards have Overlay enabled, the most recently used keyboard with a visible layout takes priority. Quit KeyHoarder to stop it.

Settings are saved on this computer by keyboard model. You can try Overlay with a virtual keyboard for the current session. Overlay uses the keyboard’s own reports and needs no global keyboard monitoring permission. Anyone who can see your screen can see highlighted keys, so turn Overlay off before typing sensitive information.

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
