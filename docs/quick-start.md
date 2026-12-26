# Quick start

## Try it without a keyboard

1. Open [keyhoarder.com](https://keyhoarder.com/) and select **Try a virtual Defy**. If the editor opens straight away, select the logo to return to Home and choose **Add virtual**.
2. Select a key, pick a different action, then drag it onto another key. The two keys trade actions and colours.
3. Select **Colors**, choose a colour and paint a key or an underglow LED. Use **Discard changes** to undo the session's edits.

![Home with the virtual Defy shortcut](images/welcome.png)

Virtual keyboards are temporary. Use **Settings → Backups** to keep a copy before closing the app.

## Use a real keyboard

Use desktop Chrome or Edge over HTTPS, or unpack a [desktop archive](https://github.com/mbwilding/KeyHoarder/releases) for your system when available. On Windows open `KeyHoarder.exe`, on macOS open `KeyHoarder.app` and on Linux run `./KeyHoarder` from the extracted KeyHoarder folder. The desktop app downloads firmware from the same site. See the [verification matrix](verification.md) for the limits of testing.

* The Linux archive is for x86_64 with glibc 2.35 or later. [Install the device rules](linux.md) and reconnect the keyboard.
* The Windows x64 app includes the Visual C++ runtime. The STM32 loader needs a compatible [WinUSB driver](https://docs.rs/nusb/latest/nusb/). This applies to the loader only. Leave the keyboard HID driver alone.
* The Mac app targets macOS 11 or later on Intel and Apple silicon. Allow keyboard access if prompted. Check **System Settings → Privacy & Security → Input Monitoring** if the device opens but reports no input.

The desktop archives have no publisher signature or notarisation. The Mac app has an ad hoc signature.

### First installation

If your keyboard still runs its original firmware, save a backup in Bazecor or keep your Oryx layout. Have another keyboard available. Close any other keyboard tools and connect only the device you want to flash, directly over USB.

Choose **Install firmware** on Home, select your exact model and choose **Get latest firmware**. Check the [model guide](devices/README.md) before starting. A firmware write can erase settings. Leave the app open and the USB cable connected until verification finishes.

| Model | Before starting | Recovery |
| --- | --- | --- |
| [Defy with Wireless Neuron](devices/dygma/defy.md) | Custom layout, both halves cabled and battery switches off | [Restore both halves and Neuron](devices/dygma/defy.md#return-to-stock) |
| [Voyager](devices/zsa/voyager.md) | STM32 only, left reset button | [Restore with Oryx](devices/zsa/voyager.md#return-to-stock) |
| [Moonlander Mark I](devices/zsa/moonlander.md) | Revision A only, left recessed reset button | [Restore with Oryx](devices/zsa/moonlander.md#return-to-stock) |

![Choosing the first installation package for the Defy](images/install-source.png)

### Connect and edit

With KeyHoarder firmware installed, select **Connect USB** in the browser and approve the keyboard. Desktop scans automatically and has **Rescan** on Home. With one available keyboard the editor opens directly. With several, select **Edit** on the keyboard you want. Use the keyboard name to switch or the logo to go Home.

Try a change and test it by typing. **Save changes** writes it to the keyboard. **Discard changes** restores the previous values. Closing the tab can leave unsaved edits active until the keyboard restarts. [Learn the editor controls](../apps/configurator/README.md).

### Update KeyHoarder

Save or discard pending edits and export a backup. Open **Firmware Update** from the connected editor. Use a cable, follow the prompts for your model and reconnect when asked. A browser may request separate permissions for the loader and the running keyboard. Check typing on both halves, your layout and lighting after the restart.

![The Firmware Update dialog for a virtual Defy](images/firmware.png)

## Troubleshooting

* **Nothing appears.** Try a data cable, close other tabs and configurators, reconnect and grant access again. USB editing requires WebHID. Android Chrome is unsupported for live USB access. You can still type over Bluetooth.
* **The browser asks for another device.** The Defy installer uses Web Serial and the ZSA loader uses WebUSB. The editor uses WebHID. Select the same keyboard at each step.
* **A download fails verification.** Reload before starting an installation. If a write has started, keep the keyboard powered and follow the recovery instructions for its model.
* **The model or revision is wrong.** Stop. Check the model guide before trying anything else. Never select another model to get past a failed check.
