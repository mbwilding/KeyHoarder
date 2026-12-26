# Verification and release checks

These checks cover [candidate 0.1.41](https://github.com/mbwilding/KeyHoarder/actions/runs/51986572869) on 27 December 2026. The browser and Linux hardware checks used the downloaded apps with a Defy running 0.1.38 and a Voyager and Moonlander running 0.1.37. They left keyboard settings and firmware unchanged.

## Physical checks

| Environment | Evidence | Still to verify before sharing |
| --- | --- | --- |
| Browser | Chrome on Linux connected to each keyboard through its WebHID chooser. Reloading with one authorised device opened its editor. With three authorised, Home showed one card per device and both Defy batteries. | Test live edits, discard, save and reconnect after a power cycle. |
| Linux | The x86_64 app requires glibc 2.35 or later. It discovered all three keyboards. Disconnecting and reconnecting the Defy in the app opened its editor while both ZSA sessions stayed available. | Check edits, discard, save, restart and physical unplug and reconnect. |
| Windows | The native HID and installer tests passed on Windows. The packaged x64 executable passed the DLL import check for a statically linked Visual C++ runtime. | Test physical discovery, permissions, HID, edits, reconnect and installation on Windows. |
| macOS | The HID and installer tests passed on an Intel Mac runner. The app passed signature verification. The downloaded bundle contains Intel and Apple silicon executables targeting macOS 11. | Test the packaged app, permissions, HID, edits, reconnect and installation on macOS hardware. |
| Defy | Cable, RF and Bluetooth typing and a return to stock have worked on earlier builds. | Start with a stock custom layout, complete first install, verify settings and both scanners, restore both stages in Bazecor, then check the layout. |
| Voyager and Moonlander | Both supported revisions have run KeyHoarder. Oryx restored both to stock on 23 December. | Repeat guided install, update and rollback on the release candidate. |

An earlier Defy update through the site on 0.1.34 retained all 2,324 settings bytes. Hardware reports confirmed RF brightness on 0.1.35 and steady lights when reloading 0.1.38.

The next hardware test is the Defy first install and stock recovery with a verified Bazecor backup, another keyboard available and the recovery button accessible. Do not interrupt a write to test recovery on a daily use keyboard.

## Automated checks

The candidate was built with Rust 1.100.1. Counts are per suite. Some suites exercise the same code with different features.

| Check | Result |
| --- | --- |
| Host tests with installer and recovery features | 1,000 passed, 18 ignored |
| Radio and scanner builds | 371 and 256 passed respectively |
| Configurator | 199 passed, 5 opt-in cases skipped. Both screenshot tests passed |
| Hosted catalogue and installer | 25 passed against all four binaries |
| Chrome with simulated WebHID | Virtual edit and discard, Home, missing WebHID, rejection of unrelated devices, USB and Bluetooth framing, Canvas fallback and startup failure handling passed |
| Chrome with physical keyboards | An initial Linux HID test adapter exercised each board alone and together. A separate run in an isolated Chrome session used the native chooser and WebHID with a guard allowing only reads and event subscriptions |
| QEMU | 11 suites passed. Three additional trials require a private backup and were skipped |
| Dock recovery | 8,136 simulated interruption states per erase limit. 288 startup cases |
| Release selection | A clean export changing one Voyager assignment produced a new Voyager image only. Rebuilding identical sources retained all four binary hashes and versions |
| Firmware integrity | The four binaries and manifest in the website and download artefacts matched the local build byte for byte |
| Browser installation dialogue | Chrome fetched the correct files for all three models. Changing one byte in each download in turn blocked all four attempts before installation |
| Packaging | Seven tests passed. The desktop archives passed file and architecture checks. All three apps, the site archive, four firmware files and the manifest matched the local candidate checksums |

The local candidate's Neuron was 179,288 bytes with 936 bytes remaining inside the rollback limit. The scanner was 51,456 bytes. A change to formatting, toolchain or features can affect image size. Measure the actual distribution files before flashing.

## Test a candidate before publishing

Download the desktop and Pages archives from the same workflow run. The desktop app's **Get latest firmware** button downloads the public release. To test an unpublished build, select the local files for the exact model from the Pages archive's `firmware/` directory. The Defy needs both the Neuron and keyscanner files.

To test the website, extract the Pages archive into a separate directory and serve the directory containing `index.html` on loopback.

```sh
python3 -m http.server 8000 --bind 127.0.0.1
```

Open [the local site](http://127.0.0.1:8000/) in desktop Chrome. This build reads the firmware from its own `firmware/` directory. Check the [model guide](quick-start.md#first-installation) and make a backup before starting any installation.

## Acceptance checklist

1. **Split protocol.** Replay each socket, corrupt and stale packets, partial replies, reconnect and loss of a half during a chord. No stuck or invented keys.
2. **USB input.** Compare descriptors and HID bytes with fixtures. Verify modifiers, gestures, held keys and layer changes while loading and saving settings.
3. **Startup and recovery.** Check the linked image, stack, bootloader identity and erase boundaries. Rehearse interrupted writes offline. Confirm restoration using the original manufacturer tools before treating an installation path as verified.
4. **Wired operation.** Type on both halves, disconnect and reconnect each, then power cycle. Verify the saved layout, lighting and absence of stuck releases.
5. **Wireless operation.** Check equivalent key reports across cable, RF, mixed links and Bluetooth. Unplug after five idle minutes. Pair a new host in the dock, undock and redock, verify reconnection, deletion and the two corner return gesture. Look for dark halves and stale battery readings.
6. **Shared editor.** Test the same remap, chord, macro, lighting and backup operations on each supported platform. Discard restores the session. Save survives a power cycle. An incompatible record or unsupported write leaves settings unchanged. Check wired, RF, Bluetooth and combined capability combinations in isolation.
7. **Distribution.** Check desktop launch, permission errors, browser startup, virtual mode, simultaneous keyboard access and the installer catalogue. Compare the manifest against the previous release. Verify archive checksums and confirm unchanged images have retained their versions.

## Known limits

An intermittent dark half after docking has been reported. Its cause is unresolved. A long battery life comparison, the low battery red indicator, interrupted physical scanner recovery and the top right fallback confirmation have not been verified on the current build. The Corne Mini is a virtual preview only. The factory Defy layout retains the stock battery display key for compatibility. It has no effect. Read battery levels on Home. Android USB configuration is unsupported.
