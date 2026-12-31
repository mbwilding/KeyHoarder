# Quick start

## Try it without a keyboard

1. Open [keyhoarder.com](https://keyhoarder.com/). Choose **Add virtual** and pick a keyboard. If a keyboard is already open, select its name to find **Add virtual**.
2. Select a key, pick a different action, then drag it onto another key. The two keys trade actions and colours.
3. If your keyboard has lighting, select **Colors** and paint a key. Use **Discard changes** to undo the session's edits.

![Keyboard setup with Install firmware and the virtual Defy shortcut](images/welcome.png)

The screenshots show a virtual Dygma Defy. Choose **Dygma Defy Wireless (virtual)** to follow along. Controls vary by model. Virtual keyboards are temporary, so use **Settings → Backups** to keep a copy before closing the app.

## Use a real keyboard

> [!WARNING]
> Flashing firmware can permanently damage your keyboard or erase settings. Check your exact model, back up your layout and read the [firmware disclaimer](../DISCLAIMER.md) before installing or updating.

On Linux, choose **Linux setup (udev)** on the welcome screen or in **App settings**. [Install the device rules](linux.md#install) before connecting a keyboard.

Open [keyhoarder.com](https://keyhoarder.com/) in desktop Chrome or Edge, or [download the desktop app](https://github.com/mbwilding/KeyHoarder/releases) for your system. Both versions download the same firmware. Choose the desktop app for the [live keyboard overlay](overlay.md) and [system tray and login options](../apps/configurator/README.md#desktop-settings). See [what has been tested](verification.md) before installing.

For a local file, open the [latest release](https://github.com/mbwilding/KeyHoarder/releases/latest). It includes firmware for every supported model. Unchanged components keep their previous version number, so a file can be current even if its version is lower than the release number.

* **Linux x86_64** requires glibc 2.35 or later. Download `KeyHoarder-<version>-linux-x86_64.AppImage`. [Make it executable and run it](linux.md#start-the-appimage).
* On **Windows x64**, open `KeyHoarder-<version>-windows-x86_64.exe` directly. It includes the Visual C++ runtime.
* On **macOS 11 or later**, open `KeyHoarder-<version>-macos-universal.dmg` on either Intel or Apple silicon. Drag **KeyHoarder.app** onto the **Applications** shortcut, eject the disk image and open **KeyHoarder** from Applications. Allow keyboard access if prompted. If the keyboard connects but reports no input, check **System Settings → Privacy & Security → Input Monitoring**.

On **Android 8.0 or later**, download `KeyHoarder-<version>-android.apk` from the most recent [GitHub release](https://github.com/mbwilding/KeyHoarder/releases) with app downloads. Open it and allow installation from your browser or file manager if prompted. The same APK covers 32 bit and 64 bit ARM and x86 devices. Use it to edit a keyboard that already runs KeyHoarder firmware. Use the web or desktop app to install firmware.

The desktop apps have no publisher signature. The Mac app has an ad hoc signature and is not notarised.

The Configurator requires you to tick **I accept the risks of flashing firmware** for a first installation or experimental firmware. For standard updates, continuing confirms that you accept the risks. Manual flashing outside the Configurator bypasses these prompts.

### First installation

If you have a Defy with the Y-shaped Wired Neuron, follow the [experimental wired guide](devices/dygma/defy.md#wired-neuron-installation-and-updates). Choose **Dygma Defy Wired** for that controller. Choose **Dygma Defy Wireless** for the Wireless Neuron, even when both halves are cabled.

If your keyboard already runs KeyHoarder, [connect and edit](#connect-and-edit) or [update the firmware](#update-keyhoarder).

1. Find your exact model and hardware revision in the [device guides](devices/README.md). Read the recovery steps and keep another keyboard handy.
2. **Back up your current layout.** Installing firmware can erase settings. Use your keyboard's existing software to export a backup or save a copy you can restore.
3. Follow the preparation steps in your guide. Close other keyboard tools and connect only the keyboard you want to install, directly over USB with a data cable.
4. Choose **Install firmware** on the setup screen or in the keyboard menu. You can also select **Firmware → Install on another keyboard** in the editor. Select your brand and model, or search for the model directly. Choose **Get latest firmware**. Follow the guide for your keyboard's buttons and permission prompts.
5. Keep the app open and USB connected until verification finishes. Reconnect when prompted and test typing and layer changes.

![Choosing the first installation package for the Defy](images/install-source.png)

### Connect and edit

With KeyHoarder firmware installed, the desktop app detects keyboards automatically. In the browser or the Android app, select **Connect**. If both connection methods are available, choose one.

* **USB** uses WebHID in desktop Chrome or Edge. In the Android app, use a data cable and approve the USB prompt.
* **Bluetooth** requires firmware with the KeyHoarder [configuration service](config-protocol.md#interface). Pair the keyboard in Android settings before selecting it in the app. In browsers with Web Bluetooth, select the keyboard while it is advertising. A paired keyboard may also appear in the WebHID picker.

If neither browser API is available, you can still use **Add virtual**.

The editor opens the first keyboard that finishes connecting. Select its name to switch keyboards, view details or add another keyboard.

Try a change and test it by typing. **Save changes** writes it to the keyboard. **Discard changes** restores the previous values. Closing the tab can leave unsaved edits active until the keyboard restarts. [Learn the editor controls](../apps/configurator/README.md).

### Update KeyHoarder

Save or discard pending edits and [export a backup](../apps/configurator/README.md#save-a-backup). Open **Firmware Update** from the connected editor. Use a USB cable, follow the prompts for your model and reconnect when asked. Check your layout after the restart.

Some keyboards have separate firmware for different parts. For example, the [Defy Wireless](devices/dygma/defy.md#update-keyhoarder) can update one half while leaving the other half and the Neuron unchanged.

![The Firmware Update dialog for a virtual Defy](images/firmware.png)

## Troubleshooting

* **Nothing appears.** Try a data cable, close other tabs and configurators, reconnect and grant access again. If **Connect** is missing in the browser, use desktop Chrome, Edge or the desktop app.
* **On Windows the keyboard stops working, will not connect or will not flash.** After the firmware changes, Windows can keep a stale serial driver entry for the keyboard that fails with error code 10. Remove it before flashing, or any time the keyboard misbehaves after a flash. With the keyboard plugged in, right click Start, open **Device Manager** and uninstall the keyboard's **USB Serial Device (COM)** entry under **Ports (COM & LPT)**. Try again.
* **The browser asks for another device.** The firmware loader can appear as a separate USB device. Check the name in your [device guide](devices/README.md) and select the same keyboard at each step. Stop if you cannot identify it.
* **A download fails verification.** Reload before starting an installation. If a write has started, keep the keyboard powered and follow the recovery instructions for its model.
* **The model or revision is wrong.** Stop. Check the model guide before trying anything else. Never select another model to get past a failed check.
