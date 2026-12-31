# Using the Configurator

[Open KeyHoarder](https://keyhoarder.com/) · [Install or update firmware](../../docs/quick-start.md) · [Build the app](../../CONTRIBUTING.md)

> [!WARNING]
> Flashing firmware can permanently damage your keyboard or erase settings. Check your exact model, back up your layout and read the [firmware disclaimer](../../DISCLAIMER.md) before installing or updating.

On Linux, open **Linux setup (udev)** on the welcome screen or in **App settings**. Both versions include the [device rules and setup instructions](../../docs/linux.md).

## Connecting a keyboard

The desktop app detects keyboards automatically. In a supported browser over HTTPS, choose **Connect**. When both options appear, use **USB or paired Bluetooth** for devices exposed by WebHID or **Bluetooth** for Web Bluetooth. The browser may need the keyboard to be advertising to find it.

In the [Android build](../../CONTRIBUTING.md#build-the-android-app), choose **Connect → USB** and approve access to the keyboard. For **Connect → Bluetooth**, pair the keyboard in Android settings first, allow Nearby devices and choose its name. Use the desktop or web installer for firmware updates.

Bluetooth typing can work on older firmware that lacks the [configuration service](../../docs/config-protocol.md#interface). If Android reports that Bluetooth configuration is unavailable, try USB. On a [Corne Mini](../../docs/devices/foostan/corne-mini-36.md), connect the left half.

## Keyboard menu

The editor opens the first keyboard that finishes connecting. Select the keyboard name to see each live layout, active layer and connection. Pressed keys light up in the previews. Select a keyboard to switch to it. Each keyboard keeps its pending edits.

Use the information icon beside a keyboard to open **Details**. Check its identity, firmware, connection and battery readings, read its settings again, disconnect it or remove a virtual keyboard.

With no keyboard open, choose **Install firmware** or **Add virtual** to get started. While editing, choose **Install firmware** in the keyboard menu or **Firmware → Install on another keyboard** in the toolbar. Both open the same installer over your layout. Use the update controls in **Firmware** to update the selected keyboard.

![Keyboard menu showing a virtual Defy and both battery readings](../../docs/images/keyboard-menu.png)

**Host** shows how the Configurator reaches the keyboard over USB or Bluetooth. On a Defy with a Wireless Neuron, both halves can show **RF** while the Neuron shows **Host · USB**. A cabled half shows **Cable**. With the Neuron docked, connected halves report **Bluetooth**.

Choose **Dygma Defy Wired** to preview the USB model without battery or wireless controls. A wired Neuron running KeyHoarder supports live editing over USB. Use the [experimental wired installation and recovery guide](../../docs/devices/dygma/defy.md#wired-neuron-installation-and-updates) for this model.

Hover over a battery in **Details**, in the editor header or under **Settings → Battery** to see the latest voltage when the keyboard reports it. For example, **3.972 V** is the last measurement for that half. The percentage is a smoothed estimate.

**Connected** means the half is online but its link type is unknown. **No battery reading** means there is no current percentage.

The editor updates when the keyboard reports a change. Older firmware can report battery changes without reporting a change of connection. If you see **Refresh status**, use it after moving a cable to check the latest readings.

## Settings help

Hover over a circled **i** for a description. Tap it or activate it with the keyboard to show the same help as a notification.

## Language

Select the globe to choose a language. When editing, open **App settings** with the cog or the keyboard menu to find the globe. The change takes effect immediately. The desktop app and each browser remember their choices separately.

Choose **Automatic** to use the first [supported language](locales/locales.json) in your system or browser preferences. English is the fallback for unsupported languages and missing translations.

## Fine adjustments

Hold **Shift** while dragging a slider or colour picker to move at 1/50 of the normal speed. Start with Shift held to adjust from the current value. You can also press or release Shift during a drag. For the smallest adjustment, focus a slider and use **Shift + Arrow**. This works in keyboard settings, the lighting editor and desktop Overlay settings.

## Desktop settings

Select **App settings** before connecting, or use the cog in the keyboard editor. These preferences apply to every keyboard. **Overlay** has its own button beside the cog. In narrow editor windows, open the keyboard selector to find both commands. Press **Escape** or choose **Close** to return to your edit.

![App settings showing theme, language, updates and tray options](../../docs/images/app-settings.png)

On a fresh desktop setup the theme follows the system and **Start at login**, **Start in tray**, **Close to tray** and **Overlay** are off. Official desktop releases check for app updates by default. Local development builds leave those checks off.

Enable **Start at login** to open KeyHoarder when you sign in. Enable **Start in tray** to keep the window hidden at login. Open it from the tray icon. If no tray is available, KeyHoarder opens a window. Launching the app normally still opens a window.

Drag the title bar to move the window. The buttons on the right are **Hide to tray**, **Minimise**, **Maximise** or **Restore**, and **Close**. **Hide to tray** keeps KeyHoarder and Overlay running. Click the tray icon to bring the window back. If your desktop has no system tray, use **Minimise** instead.

**Close** quits by default. Enable **Close to tray** to hide the window when you close it. This works independently of **Start at login**. Choose **Quit KeyHoarder** from the tray menu to exit.

Keep the executable in a permanent location. After downloading a new AppImage or Windows release, open it once before removing the old file. KeyHoarder updates its login entry to use the new path.

* Linux uses XDG Autostart or a systemd user service for graphical sessions without the XDG autostart target. If your window manager runs neither, leave **Start at login** off and add the executable with `--start-in-tray` to its startup commands.
* Windows uses the current user's Run entry.
* macOS 13 and later use a login agent bundled in the app. Move KeyHoarder to Applications before enabling it and approve it in System Settings if prompted.

### MangoWM window controls

MangoWM ignores minimise and maximise requests by default. To enable these buttons for KeyHoarder, add this rule to your MangoWM configuration and reload it.

```ini
window_rule=app_id:^KeyHoarder$,ignore_minimize:0,ignore_maximize:0,allow_csd:1
```

Use your window manager's move shortcut to drag a floating window if dragging the title bar does nothing.

### Launch flags

Opening KeyHoarder again brings the running window forward. Quit the running copy before switching versions. From the repository root, run `cargo desktop` to launch the desktop app. Pass flags with `cargo desktop -- --start-in-tray` or `cargo desktop --start-in-tray`. Run `cargo desktop -- --help` to list the available flags.

| Flag | Effect |
| --- | --- |
| `--start-in-tray` | Start hidden for this launch. This leaves your login preferences unchanged. |
| `--allow-multiple` | Open another copy for testing. Both copies share preferences and can access the same keyboards. Use only one copy to edit or flash a keyboard. |

For a separate copy of the bundled macOS app, use `open -n -a KeyHoarder --args --allow-multiple`.

## Edit a key

Select a key on the top keyboard and pick an action below. The lower keyboard can use QWERTY, Dvorak, Colemak or Workman. This changes the picker, leaving the connected keyboard alone. Use the action slots for **Tap**, **Hold**, **Tap then hold**, **Double tap** and **Double tap hold** where supported.

![Defy action picker with Q selected, Left Shift on hold and Escape on double tap](../../docs/images/defy.png)

* Drag to swap a pair of keys and their colours. To swap across layers, keep dragging while pressing the physical layer key. Drop on the destination layer. Escape cancels a drag.
* Use the layer menu to rename, copy or clear a layer. The eye follows physical layer changes. Turn it off to work on a different layer.
* Expand the layout to watch held keys. Press Escape to return to editing.
* In **Wireless**, tap **BT1** through **BT5** to assign a slot. Press the assigned key to connect or disconnect. Assign **Clear BT1** through **Clear BT5** separately to forget a pairing. On a Defy with **Bluetooth key colours** enabled, the tap action determines the colour. A clear action on hold uses the normal hold time.
* In **Chords**, choose the keys to press together and the action they should produce. The default chord window allows 100 ms between the first and last key presses. Saved layouts keep their own timing.

![Expanded Defy layout showing Q, D and a thumb key held](../../docs/images/live.png)

## Desktop downloads and updates

On the web, select **Desktop** on the setup screen or in **App settings** to get the app for your operating system. Hover over it to see the platform, version and file type. If KeyHoarder can’t find a matching build, the link opens GitHub Releases so you can choose one.

The official desktop app checks for a newer app when it starts and once a day while running. An arrow on the **App settings** button means a download is available. Select the button to see the version and download it. KeyHoarder never installs an app update automatically.

In **App settings**, choose a **Theme** and turn off **Check for app updates** if you use a package manager. Both preferences apply to all keyboards on this computer. Firmware checks are separate.

## Overlay

In the desktop app, open **Overlay** from the setup screen or editor. Select **Layer view**, **Typing speed** or **Keystrokes** and choose when each should appear. All three start off. Drag a view to move it or drag a corner to resize it. Select **Preview for 3s** to see the result on your desktop.

With **Follow Cursor**, use **Layout for** to set a different position and width on each screen. Use **Monitor** to pin a view to one screen. **Reset position** affects the current screen. **Restore defaults** resets the selected view across all screens.

Use **Enable overlays** in the tray menu to hide and restore all views together. You can also assign the **Overlay** action to a key in the desktop or web editor. The desktop app must be running to show the views.

**All keys** can show passwords and stays selected after a restart. See the [overlay guide](../../docs/overlay.md) for privacy, speed calculations, multiple displays and firmware support.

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

## Screens

Select the monitor icon in the top bar to open **Screens** on a keyboard with compatible display firmware. Try **Add virtual → Foostan → Corne Mini (36 keys)** for a preview with sample readings. See the [Corne display build instructions](../../docs/devices/foostan/corne-mini-36.md#optional-niceview-displays) for physical hardware.

![The Screens editor with two nice!view previews and the layer number selected](../../docs/images/screens.png)

Choose **Main**, **Bluetooth**, **Startup** or **Pairing**. Each half has its own layouts. The Bluetooth picker runs on the left half. The right preview continues to show its main layout while editing the picker. The Bluetooth preview uses sample slot states. On the keyboard, each saved indicator and status label follows its selected slot.

On **Main**, choose **Preview → Bluetooth** to see BT 1 and position the signal bars while connected over USB. Choose **USB** to check the layout without the bars, or **Live** to follow the keyboard again. The preview only changes how the editor shows the left connection. It leaves the keyboard connected and the right link reading unchanged. Edits made in any preview apply to the same layout.

Select a side and drag components onto the preview. The strip at the top is three independent components. Remove the rectangle to leave just the connection label and signal bars. A rectangle inverts the pixels underneath, so the label remains readable when you move the rectangle. Use **Outline** for a border. Select a component listed under **Also here** to edit a component underneath another one.

Drag a graphic’s corner handle or use the pixel sliders to resize it. The spinning logo keeps its proportions. Move components with the mouse or arrow keys. Hold Shift during a drag to bypass snapping. Select **Text** to add up to 11 printable ASCII characters in the display font. Font sizes depend on what fits. **Move back** and **Move forward** change the drawing order. **Dark** and **Light** set the background for the whole display. Its power switch retains all layouts.

Choose **Import image** or drop a PNG, JPEG or GIF on a preview. KeyHoarder fits the image to the panel, converts it to black and white and samples up to ten animation frames. The size limit is 16 MiB. Very large decoded images and long animations may need resizing or trimming. Each half stores one image or animation shared by its pages. Importing replaces that half’s artwork and places it over the spinning logo if present.

Each page holds up to 20 components. The pages and artwork share 505 bytes per half. A square picture can use up to 58 × 58 pixels, or 18 × 18 pixels per frame for a ten frame animation. The editor fits new artwork into the remaining space. The preview shows the converted result.

**Clear screen** removes the selected page’s components. **Reset screen** restores the selected page. Edits apply live when the keyboard displays that page. Close the editor and choose **Save changes** to keep edits after restart. Backups include all pages and converted artwork. Earlier firmware supports only the main page and combined connection bar. Update both halves to use the full editor.

## Save a backup

Use **Settings → Backups → Save a backup** to export a TOML file, including unsaved edits. Keep it somewhere private. Macros can contain sensitive text. Use **Restore a backup** on the matching keyboard, test the result, then save the changes.

Keep the backup you made before installing KeyHoarder in case you want to restore your original firmware. See your [device guide](../../docs/devices/README.md) for supported imports and recovery steps.

![Saving and restoring layouts from Settings](../../docs/images/settings-backups.png)

## Virtual keyboards

Choose **Add virtual** on the setup screen or in the keyboard menu, then search or choose a brand. A virtual keyboard uses the same manifest and editor as the physical layout. No hardware is contacted when editing the preview.

Some layouts are available only as previews. Check the [device list](../../docs/devices/README.md) before buying or flashing a keyboard.
