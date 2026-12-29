# Dygma Defy

> [!WARNING]
> Flashing firmware can permanently damage your keyboard or erase settings. Check your exact model, back up your layout and read the [firmware disclaimer](../../../DISCLAIMER.md) before installing or updating.

[Dygma’s warranty](https://dygma.com/pages/warranty) remains valid when you replace or update firmware. Dygma excludes damage if faulty custom firmware destroys your keyboard.

Choose by controller, even if both halves are plugged in.

* **Wireless Neuron** uses the guided installer below, including when connected by USB. An update has succeeded on hardware. First installation from stock still needs a full hardware test.
* **Wired Neuron** is the Y-shaped controller. The [experimental wired build](#wired-neuron-installation-and-updates) replaces the firmware on the controller and both halves. Installation and recovery still need [hardware testing](../../verification.md).

To go back to Dygma firmware, follow the steps for the [Wireless Neuron](#wireless-neuron) or [Wired Neuron](#wired-neuron).

## Default layout

Both Defy models start with three layers. **Base** is the typing layer. Tap the right thumb layer key to use **Navigation** for one key. Hold the left thumb layer key for **FKeys**. The other seven slots are available for your own layers.

| Right thumb keys | Defy Wireless | Defy Wired |
| --- | --- | --- |
| Bluetooth | Opens the [Bluetooth menu](#bluetooth) | Unassigned |
| Battery | Preserves the Bazecor binding. The shortcut is inactive. Check [battery readings in Details](#battery-readings-and-connection-status). | Unassigned |

The [Wireless](https://github.com/Dygmalab/Bazecor/blob/d1760feba50b827e5d3eb7c988b3a5ad037f7f66/src/defaultBackups/Defy-wireless-backup.json) and [Wired](https://github.com/Dygmalab/Bazecor/blob/d1760feba50b827e5d3eb7c988b3a5ad037f7f66/src/defaultBackups/Defy-wired-backup.json) defaults follow Bazecor’s reset layouts for those three layers. KeyHoarder leaves the greeting key unassigned and starts with no macros. Saved and imported layouts keep their own assignments.

## First installation

The following installation, update and wireless features apply to the **Wireless Neuron**. The browser uses Web Serial to install from stock firmware. KeyHoarder keeps the existing radio firmware and uses HID for live editing.

1. Export a **Bazecor JSON backup** and keep it. Check that you can reach the [Neuron recovery button](#return-to-stock). You need desktop Bazecor for recovery. Keep another keyboard handy.
2. Use a custom layout in Bazecor. Quit Bazecor, switch off both batteries, connect both halves to the Neuron with their short cables, then connect the Neuron directly to the computer.
3. In [KeyHoarder](https://keyhoarder.com/), choose **Install firmware → Dygma → Dygma Defy Wireless → Get latest firmware**. Tick **I accept the risks of flashing firmware**, choose **Start installation** and grant serial access if prompted. The app checks the stock settings twice. Tap the top left key on the left half when asked.
4. Keep the app open and USB connected. The installer writes and checks the right scanner, then the left, then the Neuron. If prompted, choose **Connect Neuron** and select the same Neuron. Stop if the expected loader is missing or another keyboard appears.
5. Choose **Connect and restore** when prompted. The app checks the keyboard's identity, restores the converted settings, saves them and reads them back. After verification, reconnect power and test both halves, lighting and layers.

Stock loader entry can erase settings. The browser keeps temporary restore data in the current tab. The desktop app keeps it in memory. Neither is a permanent backup. The importer supports layers, colours, macros, chords, Superkeys and compatible preferences. Pairings, desktop labels, layer fade and some timing options do not transfer. [Stock 2.6.0](defy/compatibility.md) is the reference for the import format.

To import a compatible Bazecor JSON file later, choose **Settings → Backups → Restore a backup** in the Configurator. Check the layout and save the changes. Keep the original JSON for recovery.

## Update KeyHoarder

Save changes and export a [KeyHoarder backup](../../../apps/configurator/README.md#save-a-backup). Connect both halves to the Neuron by cable and plug the Neuron into USB. Open **Firmware Update** in the editor.

The Neuron and halves have separate version numbers. For example, release 0.1.49 pairs Neuron 0.1.43 with halves 0.1.49. The Configurator checks that your Neuron matches the version listed for it in the same release before updating either half.

An arrow in the keyboard menu or on the firmware button means a newer version is available. A **?** means a cabled half hasn’t reported its version. Versions are unknown over RF and Bluetooth.

* **Check and update halves** checks older firmware that can’t report its version. The installer compares the actual firmware on each half and writes only the ones that differ. This can replace a custom build.
* **Update halves** leaves the current Neuron alone. **Update Neuron** skips both halves.
* **Get latest firmware** updates the Neuron first when both stages are needed. After it restarts, the Configurator checks its version and your settings. Confirm the halves separately.

Keep both halves cabled. Tap the top left key only when asked, or the top right if the left half is unavailable during a halves update. Wait for verification after each restart. If a half reports a newer version than the download, the automatic installer leaves both halves alone.

If the Neuron is newer than the release or the check fails, the Configurator blocks updates to the halves. Refresh the site or retry the version check. **Choose a file** still requires a verified Neuron for a halves update. Only use a scanner file you know works with that Neuron. The version check cannot establish compatibility with a custom file.

To retry an interrupted halves update, reconnect both halves and choose the halves option again. Recovery after interruption has only been simulated.

## Bluetooth

To switch to a phone or another computer while the Neuron stays plugged into your PC, cable **both** halves to the Neuron. If your layout has no Bluetooth key, assign **Wireless → Bluetooth** to a key and **Save changes**. The PC supplies power while typing and configuration move away from USB. Unsaved edits can block the switch. Save first.

![Choosing the Bluetooth action for a Defy key](../../images/wireless.png)

1. Tap the Bluetooth key and release all keys. Wait for the slot lights. You can also switch on both batteries and dock the Neuron in the left half to open the menu without a USB cable.
2. Choose one of the five lit slots on the top row of either half. **Blue** is empty, **white** is saved and **green** marks the connected slot.
3. For an empty slot, choose **Dygma Defy** with that slot number on your host. Enter the six digits it displays using the lit pad on the right. Release the last digit to submit. The top right key deletes a digit. The top left cancels and returns to the menu.
4. To change hosts, tap the Bluetooth key again and release it before choosing another slot. To forget a host, hold the **red key below its slot for one second**. Remove the saved pairing on that host before pairing again.

### Return to USB

With both halves cabled, **hold just the top left and top right outer corner keys together for one second, then release both**. A third key or a missing half interrupts the gesture. You can also open the Bluetooth menu, release the keys and tap the top left key. If the Neuron is docked, move it back to the computer and reconnect the cables.

### Neuron status light

| Light | Meaning |
| --- | --- |
| Steady green | Normal operation on USB, RF or Bluetooth, including when only the keyboard lights have timed out |
| Steady orange | Bluetooth menu open, waiting for a host or entering a pairing code |
| Steady red | A half running on battery reports 20% or less |
| Fading green | True sleep |
| Fading red | True sleep with a low battery |

The Bluetooth prompt takes priority. In True sleep the light stays dim and gently brightens once every five seconds. It returns to steady green or red when you type. The [Wireless Neuron has red and green channels](https://github.com/Dygmalab/NeuronWireless_defy/blob/c6ee25a3337034859a35bf01bbed31d3fc8d76c6/src/common.h#L100-L101). Orange uses both.

## Battery readings and connection status

On RF and docked Bluetooth, **Lights off when idle** under **Lighting** starts the countdown to **True sleep** under **Battery**. The default is five minutes until the lights go out and another five minutes until sleep. If both timers are set to one minute, the keyboard goes dark after one minute and the Neuron light starts fading after two. With both halves cabled, the wireless sleep timer stays off.

True sleep keeps the key sensors and wireless link available. The first press on either side wakes both halves and types normally. The Neuron light reflects the sleep request. It cannot tell you how much power each half is drawing.

If neither half responds on RF, connect both halves by cable and [check for scanner updates](#update-keyhoarder). Scanner 0.1.49 adds a retry when a half detects a brief RF outage that the Neuron misses. The Neuron can still show as connected over USB during an RF outage.

Hover over either battery in **Details**, in the editor header or under **Settings → Battery** to see the latest voltage for that half. Update the Neuron and both halves to get voltage readings. A half may report charging without a percentage or voltage when its switch is off.

Each half samples voltage once a second. The percentage uses a rolling average over 60 samples. Once that window fills, the estimate can fall while running on battery and rise again when charging starts. The measured voltage can rise when the lights go out. A reading of 100% is an estimate, while **Full** comes from the charging circuit.

If a reading looks stuck, reconnect in the Configurator. When the Configurator starts listening for battery changes, the Neuron asks each connected KeyHoarder half on RF for its latest percentage. This can correct a missed update. A fresh estimate may still be 100%.

In the keyboard menu, **Host · USB** means the Configurator is connected to the Neuron over USB. Removing a half's cable changes that half's link. Unplugging the Neuron ends the USB session. Firmware 0.1.38 reports battery changes but can miss a change of link when the readings stay the same. Use **Refresh status** if available, or reopen the keyboard menu to check both halves.

## Wired Neuron installation and updates

Choose **Dygma Defy Wired** only for the **Y-shaped Wired Neuron** (`35ef:0010`) running Dygma firmware. The installer checks the controller identity and available upgrade commands. Dygma 2.6.0 is the reference version. The **Experimental** badge means installation and recovery have not yet been verified on physical hardware. Each half talks to the Neuron over a cable using SPI. The Neuron connects to your computer over USB.

**Before you start**, export a Bazecor JSON backup and have another keyboard handy. Settings do not migrate automatically. Save both stock recovery files, **Wired_neuron.uf2** and **keyscanner.bin**, from [Dygma’s Wired Neuron 2.6.0 folder](https://github.com/Dygmalab/Firmware-release/tree/main/Defy/Wired%20Neuron/2.6.0). Keep these separate from the KeyHoarder downloads.

1. Quit Bazecor. Connect both halves by cable to the **stock** Wired Neuron and connect it directly to the computer. Disconnect other Dygma keyboards and RP2040 boards.
2. In [KeyHoarder](https://keyhoarder.com/), choose **Install firmware → Dygma → Dygma Defy Wired → Get latest firmware**. Review the experimental warning, tick **I accept the risks of flashing firmware**, choose **Save Neuron UF2** and save `dygma-defy-wired-neuron.uf2` to your computer. Leave the Neuron on Dygma firmware for now.
3. Choose **Install both halves**. Grant serial access to the wired Defy if prompted. Tap the top left key on the left half only when asked. Keep USB connected. The installer checks both halves, skips matching firmware and verifies each write. **If verification fails, stop before copying the UF2.**
4. Once both halves pass verification, the installer asks the Neuron to restart. Wait for **RPI-RP2** to appear. If it doesn’t, follow steps 1 to 3 under [Wired Neuron recovery](#wired-neuron). Copy the saved **KeyHoarder** UF2 to the Neuron’s drive. Wait for the drive to disappear and the keyboard to restart.
5. Choose **Connect Defy Wired**. Test typing, layer changes and lighting on both halves. Save a change and check it after reconnecting power.

For local installation, download `dygma-defy-wired-neuron.uf2` and `dygma-defy-wired-halves.bin` from the [same KeyHoarder release](https://github.com/mbwilding/KeyHoarder/releases/latest). In step 2, choose **Choose Neuron UF2**, then **Choose file for both halves**. Never copy a scanner BIN to **RPI-RP2**.

For updates, export a KeyHoarder backup first. If only the Neuron has changed, mount **RPI-RP2** using steps 1 to 3 under [Wired Neuron recovery](#wired-neuron). Copy the new KeyHoarder UF2 to the drive and reconnect as in step 5. To update the halves, restore the stock Neuron using steps 1 to 4 under [Wired Neuron recovery](#wired-neuron), then repeat the installation. The scanner installer needs Dygma’s serial interface.

## Return to stock

### Wireless Neuron

Recovery involves **two updates in desktop [Bazecor](https://dygma.com/bazecor)**. Restoring just the Neuron leaves the scanners unchanged. A KeyHoarder backup cannot replace your original Bazecor JSON.

1. Close both apps. Unplug the Neuron, switch both halves off and disconnect their cables. Disconnect other Dygma keyboards.
2. Gently hold the Neuron's recovery button through the small side hole if it lines up. If it does not, leave the Neuron unplugged and follow [Dygma's illustrated bootloader guide](https://support.dygma.com/hc/en-us/articles/22654356564893-How-can-I-reset-my-Dygma-Keyboard) for the button under the cover. Never force a pin. You can just pull apart the plastic and hold the button with a finger nail while plugging in.
3. Keep the button pressed while connecting the Neuron directly to the computer. Release it once connected.
4. Open desktop Bazecor. Choose the Neuron in bootloader mode and **Update Firmware**.
5. **Quit Bazecor completely.** Reopen Bazecor, select the Defy and run **Firmware Update** again, even if the Neuron is up to date.
6. Keep pressing the top left key multiple times on the left half to start the flashing process.
7. Then press the button to restore your layout or use **Preferences → Backups → Load Backup** to restore your original JSON.

If a half still fails to start, stop and check [Dygma support](https://support.dygma.com/). A Neuron reset alone cannot repair a failed scanner write.

### Wired Neuron

Restore **all three components**. You need both files from [Dygma’s Wired Neuron 2.6.0 folder](https://github.com/Dygmalab/Firmware-release/tree/main/Defy/Wired%20Neuron/2.6.0) and your Bazecor backup. Keep the stock files separate from your KeyHoarder files.

1. Quit KeyHoarder and Bazecor. Unplug the Neuron and disconnect any other RP2040 boards. Plug the USB cable directly into the computer.
2. Find the small hole on the **back of the Y-shaped Neuron**. Gently hold the recessed button with a pin while connecting the cable to the Neuron, then release it. See [Dygma’s illustrated wired bootloader instructions](https://support.dygma.com/hc/en-us/articles/15268333842333-I-can-t-flash-the-firmware-of-my-Dygma-Defy-or-Dygma-Raise-2). Never force the pin.
3. Check that a drive called **RPI-RP2** appears. That name is common to other boards too. If you cannot identify the drive, stop. Do not format it.
4. Copy the stock **Wired_neuron.uf2** to the drive. Wait for the drive to disappear and the Neuron to restart. Do not copy the wireless HEX or scanner BIN.
5. With the stock Neuron running and both halves cabled, open desktop [Bazecor](https://dygma.com/bazecor). Run **Firmware Update** for the wired Defy to restore both scanners. Follow the key confirmation prompts. The Neuron UF2 alone cannot restore the halves.
6. Reconnect power. Restore your original JSON under **Preferences → Backups → Load Backup** and test both halves.

Bazecor skips a half if its program checksum already matches the stock firmware. If a half cannot start or the key press cannot be confirmed, stop and contact [Dygma support](https://support.dygma.com/).

## Hardware reference

The [Wired Neuron](../../../firmware/targets/defy-wired) uses the [RP2040 pin assignments](https://github.com/Dygmalab/NeuronWired/blob/cb04c887d66ea3e283810bab6b6cee013143b323/src/common.h) for two SPI links to the [scanners](../../../firmware/targets/defy-scanner). It shares the USB HID stack, key engine and settings store with the wired ZSA boards.

The [Wireless Neuron](../../../firmware/targets/defy-wireless) handles the USB host connection and RF gateway. In Bluetooth mode the Neuron uses S140. When docked, it reaches the other half through the left scanner. The [battery monitor](../../../firmware/targets/defy-scanner/src/power.rs) reads the coprocessor. Hardware controls charging. The [shared battery filter](../../../crates/keyboard-links/src/battery.rs) handles repeated samples and unavailable readings.

The [scanner updater](../../../crates/dygma/half-loader/src/update.rs) verifies the loader, start address and image contents before writing the seal last. Stock migration uses block checks and program validation. Test recovery for each path separately.

[Stock compatibility](defy/compatibility.md) · [Wired protocol](defy/wired-protocol.md) · [Memory and erase limits](defy/memory.md)
