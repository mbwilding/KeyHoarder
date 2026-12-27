# Dygma Defy

Use this guide for a **Defy with a Wireless Neuron**. The installer does not support a wired only Neuron, Raise or Raise 2. [Check device compatibility](../../verification.md) before flashing. An update from KeyHoarder has succeeded on hardware. First installation from stock still needs a full hardware test with the current firmware.

## First installation

The browser uses Web Serial to install from stock firmware. KeyHoarder keeps the existing radio firmware and uses HID for live editing.

1. Export a **Bazecor JSON backup** and keep it. Check that you can reach the [Neuron recovery button](#return-to-stock). You need desktop Bazecor for recovery. Keep another keyboard handy.
2. Use a custom layout in Bazecor. Quit Bazecor, switch off both batteries, connect both halves to the Neuron with their short cables, then connect the Neuron directly to the computer.
3. In [KeyHoarder](https://keyhoarder.com/), choose **Install firmware → Dygma Defy → Get latest firmware**. Choose **Start installation** and grant serial access if prompted. The app checks the stock settings twice. Tap the top left key on the left half when asked.
4. Keep the app open and USB connected. The installer writes and checks the right scanner, then the left, then the Neuron. If prompted, choose **Connect Neuron** and select the same Neuron. Stop if the expected loader is missing or another keyboard appears.
5. Choose **Connect and restore** when prompted. The app checks the keyboard's identity, restores the converted settings, saves them and reads them back. After verification, reconnect power and test both halves, lighting and layers.

Stock loader entry can erase settings. The browser keeps temporary restore data in the current tab. The desktop app keeps it in memory. Neither is a permanent backup. The importer supports layers, colours, macros, chords, Superkeys and compatible preferences. Pairings, desktop labels, layer fade and some timing options do not transfer. [Stock 2.6.0](defy/compatibility.md) is the reference for the import format.

To import a compatible Bazecor JSON file later, choose **Settings → Backups → Restore a backup** in the Configurator. Check the layout and save the changes. Keep the original JSON for recovery.

## Update KeyHoarder

Save changes and export a [KeyHoarder backup](../../../apps/configurator/README.md#save-a-backup). Cable both halves and the Neuron. Open **Firmware Update → Get latest firmware**. Confirm only when asked.

The version shown is for the Neuron. The halves do not report their installed version. A full update starts with the Neuron, then offers to update both halves. Wait for verification after each restart. A matching scanner is skipped. Use **Update halves only** to check both scanners even if the Neuron is current, or to retry an interrupted scanner update on compatible firmware. Keep both halves cabled. Tap the top left key to confirm, or the top right if the left half is unavailable. Recovery after interruption has only been simulated.

## Bluetooth

To switch to a phone or another computer while the Neuron stays plugged into your PC, cable **both** halves to the Neuron. Assign **Wireless → Bluetooth** to a key and **Save changes**. The PC supplies power while typing and configuration move away from USB. Unsaved edits can block the switch. Save first.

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
| Green | Normal operation or a connected host |
| Orange | Bluetooth menu open, waiting for a host or entering a code |
| Red | A half running on battery reports 20% or less |

The Bluetooth prompt takes priority. Each half reports its own battery state. A half may report charging without a percentage when its switch is off. RF connects the halves to the Neuron. The host can still be on USB.

## Battery readings and connection status

Each half estimates its charge from voltage. The display can stay at **100%** for a while after you unplug it. The scanner samples once a second and uses the most frequent voltage in its last 60 samples. A filtered reading of 3,995 mV or more always displays as 100%. In one battery mode, the scanner also rounds estimates of 95% and above up to 100%.

On Home, **Host · USB** means the Configurator is connected to the Neuron over USB. Removing a half's cable changes that half's link. Unplugging the Neuron ends the USB session. Firmware 0.1.38 reports battery changes but can miss a change of link when the readings stay the same. Use **Refresh status** if available, or return to Home to check both halves.

## Return to stock

Recovery involves **two updates in desktop [Bazecor](https://dygma.com/bazecor)**. Restoring just the Neuron leaves the scanners unchanged. A KeyHoarder backup cannot replace your original Bazecor JSON.

1. Close both apps. Unplug the Neuron, switch both halves off and disconnect their cables. Disconnect other Dygma keyboards.
2. Gently hold the Neuron's recovery button through the small side hole if it lines up. If it does not, leave the Neuron unplugged and follow [Dygma's illustrated bootloader guide](https://support.dygma.com/hc/en-us/articles/22654356564893-How-can-I-reset-my-Dygma-Keyboard) for the button under the cover. Never force a pin.
3. Keep the button pressed while connecting the Neuron directly to the computer. Release it once connected.
4. Open desktop Bazecor. Choose the Neuron in bootloader mode and **Update Firmware**. Keep both halves disconnected until this first update finishes.
5. **Quit Bazecor completely.** Connect both halves to the Neuron, reopen Bazecor, select the Defy and run **Firmware Update** again, even if the Neuron is up to date.
6. Test typing on both halves. In Bazecor, use **Preferences → Backups → Load Backup** to restore your original JSON.

If a half still fails to start, stop and check [Dygma support](https://support.dygma.com/). A Neuron reset alone cannot repair a failed scanner write.

## Hardware reference

The [Wireless Neuron](../../../firmware/dygma/defy/neuron-wireless) handles the USB host connection and RF gateway. In Bluetooth mode the Neuron uses S140. When docked, it reaches the other half through the left scanner. The [battery monitor](../../../firmware/dygma/defy/rp2040/src/power.rs) reads the coprocessor. Hardware controls charging. The [shared battery filter](../../../crates/keyboard-links/src/battery.rs) handles repeated samples and unavailable readings.

The [scanner updater](../../../crates/dygma/half-loader/src/update.rs) verifies the loader, start address and image contents before writing the seal last. Stock migration uses block checks and program validation. Test recovery for each path separately.

[Stock compatibility](defy/compatibility.md) · [Wired protocol](defy/wired-protocol.md) · [Memory and erase limits](defy/memory.md)
