# Compatibility and release checks

The [0.1.42 release](https://github.com/wildingstudios/KeyHoarder/releases/tag/v0.1.42) passed the [automated checks](https://github.com/wildingstudios/KeyHoarder/actions/runs/51995140772). The three desktop archives, four firmware images and manifest matched the published checksums. The website served the same firmware as the release.

The physical browser and Linux checks below used [build 0.1.41](https://github.com/wildingstudios/KeyHoarder/actions/runs/51986572869). Those checks predate the Linux AppImage, standalone Windows executable and macOS disk image. See [desktop setup](quick-start.md#use-a-real-keyboard) for the new downloads and check the [installation and recovery guide](quick-start.md#first-installation) for your exact model before flashing.

## Configurator

| Platform | Verified | Still to check on hardware |
| --- | --- | --- |
| Desktop Chrome on Linux | WebHID selection, opening one keyboard directly, and reloading three connected keyboards in the previous Home view with both Defy battery readings | Live edits, discard, save and reconnect after a power cycle |
| Linux x86_64 | Packaged app discovered all three keyboards. The Defy reconnected in the app with both ZSA keyboards still available | Edits, discard, save, restart and physical unplug and reconnect |
| Windows x64 | Automated HID and installer tests. The executable includes the Visual C++ runtime | Launch, permissions, discovery, editing, reconnect and installation |
| macOS on Intel and Apple silicon | Automated HID and installer tests on Intel. Universal bundle and ad hoc signature verified | Launch, permissions, discovery, editing, reconnect and installation on both architectures |

The signed Android APK installed and opened on Android 8.0 (x86) and Android 15 (x86_64) emulators. The APK also contains both ARM builds.

The Android debug build loaded a simulated Corne Mini over an encrypted connection in the Android 15 emulator. A temporary key edit and discard both reached the simulated keyboard. A physical Android phone connected to a Corne Mini over Bluetooth using local builds of the app and firmware at 0.1.74. After the firmware update, [pairing the Bluetooth slot again](devices/foostan/corne-mini-36.md#bluetooth) resolved a missing configuration service. USB configuration on Android still needs a physical keyboard check.

The browser smoke test covers Web Bluetooth selection and frame exchange with a simulated service. Android Chrome does not support live USB configuration in KeyHoarder.

The physical browser and Linux tests used a Defy on firmware 0.1.38 and a Voyager and Moonlander on 0.1.37. They read the devices without changing settings or firmware.

## Keyboards

| Model | Verified | Still to check on current firmware |
| --- | --- | --- |
| [Defy with Wireless Neuron](devices/dygma/defy.md) | The [USB update test](#wireless-defy-usb-update) verified the Neuron and both scanners. Earlier builds passed typing over cable, RF and Bluetooth, website updates, RF brightness, lighting during reload and stock recovery | Pairing without a PIN and reconnecting to a host previously paired with a PIN, first installation from a custom stock layout, two stage Bazecor recovery and restoration of the layout |
| [Defy with Wired Neuron](devices/dygma/defy.md#wired-neuron-installation-and-updates) | Experimental release with simulated USB and scanner tests only | Stock 2.6.0 installation, skipping matching halves, automatic restart into RPI-RP2, both socket orders, typing and lighting, save across power cycles, restoration of the Neuron and both scanners in [the wired recovery procedure](devices/dygma/defy.md#wired-neuron) |
| [Voyager Classic](devices/zsa/voyager-classic.md) with STM32 and Ignition | KeyHoarder operation and stock recovery through Oryx | Guided installation, Flash key, update and rollback |
| [Moonlander Mark I](devices/zsa/moonlander.md) revision A | KeyHoarder operation and stock recovery through Oryx | Guided installation, speaker and lighting controls, update and rollback |
| [Corne Mini (36 keys)](devices/foostan/corne-mini-36.md) | Both nice!nano controllers with S140 6.1.1 flashed over UF2. On Linux, the HID client read all layers, reverted a temporary name change, saved a custom layout to flash and verified the settings after reopening the connection. The left controller reported the outer top keys on both halves, the right key over radio while the left thumb held NavNum, and the return to Base | Bluetooth pairing, live edits, switching hosts, simultaneous split radio traffic, battery calibration, pairing and updating with the new UF2 installer, all switches, sustained typing, link loss, settings after reset and ZMK recovery |

### Wireless Defy USB update

On 30 December 2026, the native Linux installer updated a Defy with a Wireless Neuron and both halves cabled. The Configurator, Neuron and both scanners used local builds labelled `0.1.0`. The firmware SHA256 prefixes were `6eca24d708db` for the Neuron and `550b5687f801` for both scanners.

The top left key confirmed each stage. The installer wrote and verified the Neuron, then the right and left scanners. The settings record matched the backup after each restart and across 12 further reads. The Configurator loaded all 10 layers over USB. Both halves reported full charge without a percentage. This run covered neither RF nor Bluetooth.

### Wireless Defy limitations

* A half can occasionally stay dark after docking. The cause is unresolved.
* One or both halves have stopped responding on RF, including after an idle period. In [simulation](harness.md#defy-scanner), a brief outage missed by the Neuron prevented wake on scanner 0.1.43. Scanner 0.1.49 recovered on the first key. The cause on hardware is unconfirmed. With the computer awake, test the first press and release on each side after six and eleven idle minutes at the default settings. Check both sets of lights and battery updates during extended RF use.
* After a minute on battery, hover over each half’s gauge in **Details**, in the header and under **Settings → Battery**. Check that the measured voltage can change when the lights go out without the percentage jumping up. Check that reconnecting a charger permits the estimate to rise and that a disconnected half has no voltage tooltip.
* The Neuron light and battery drain still need a hardware check. Set each wireless timer to one minute. Check that the Neuron stays steady after one minute, fades after two and returns to steady on the first key. Repeat on RF and docked Bluetooth. Check that low battery changes green to red in both states and that the Bluetooth prompt stays orange.
* The top right confirmation key and recovery after an interrupted scanner update still need physical verification.
* The factory layout retains the stock battery display key for compatibility. It has no effect. Read battery levels in **Details**.

## Test a candidate before publishing

Download the desktop app and Pages archive from the same workflow run. The desktop app checks the public release, including the required Neuron version for a local Defy scanner file. To test an unpublished Defy release, use the Pages preview so the Configurator checks both components against the candidate manifest.

Extract the Pages archive into a separate directory. From the repository root, pass the directory containing `index.html` to the preview server.

```sh
cargo web preview /path/to/extracted/site
```

Open [the local site](http://127.0.0.1:8000/) in desktop Chrome. This build reads firmware from its own `firmware/` directory. Make a backup before starting any installation. Keep a second keyboard handy and confirm that you can reach the recovery button. Use the [offline harness](harness.md) to test interrupted writes. Never interrupt an update on a keyboard you rely on.

## Acceptance checklist

1. **Split protocol.** Replay each socket, corrupt and stale packets, partial replies, reconnect and loss of a half during a chord. Check for stuck or unexpected keys.
2. **USB input.** Compare descriptors and HID reports with fixtures. Verify modifiers, gestures, held keys and layer changes while loading and saving settings.
3. **Startup and recovery.** Check image size, stack use, bootloader identity and erase boundaries. Rehearse interruption offline. Confirm recovery using the manufacturer's tools.
4. **Wired operation.** Type on both halves, disconnect and reconnect each, then power cycle. Verify the saved layout, lighting and key releases. On the Wireless Defy, check both cabled scanner versions. Verify that a current Neuron stays out of its loader during a halves update and that matching halves are skipped. In simulation, check that a missing or mismatched Neuron version blocks even a local scanner file. A Neuron that restarts on its old version must stop the update before either half is armed.
5. **Wireless operation.** Compare key reports across cable, RF, mixed links and Bluetooth. Check brightness changes and unplug after five idle minutes. Pair a new host in the dock, undock and redock. Verify reconnection, clearing a different slot while typing and tapping the current slot to disconnect. Repeat with both halves cabled and both battery switches off. Check the slot colours and the breathing thumbs and underglow while changing layers. Check both halves for dark lights and stale battery readings.
6. **Shared editor.** Test remapping, chords, macros, lighting and backups on each supported platform. Discard must restore the session and Save must survive a power cycle. Confirm a rejected edit leaves settings unchanged.
7. **Distribution.** Launch the Linux AppImage and Windows executable. On macOS, copy the app from the disk image to Applications, eject the image and launch the installed app. Check permission errors, browser startup, virtual mode, concurrent keyboard access and model selection. Verify download checksums and confirm that unchanged firmware images retain their versions. Test rejection of damaged downloads before any write.

Update the relevant row when a check passes on hardware. Include the app version, device revision and firmware version. Keep simulated results separate from physical verification.
