# Verification and release checks

This is the hardware and software acceptance record for release preparation on 27 December 2026. A build or a virtual keyboard test alone does not establish device support.

## Physical checks

| Environment | Evidence | Still to verify before sharing |
| --- | --- | --- |
| Browser | A Defy update through the site on 0.1.34 retained all 2,324 settings bytes. Hardware reports confirmed RF brightness on 0.1.35 and steady lights when reloading 0.1.38. | Run the new web build with real WebHID, including overlapping sessions and a save. |
| Linux | Read the installed Defy, Voyager and Moonlander individually and together. | Check edits, discard, save, restart and reconnect on the packaged build. |
| Windows | A Windows x64 executable linked in a cross build. | Test physical discovery, permissions, HID, edits, reconnect and installation on Windows. |
| macOS | Both executables linked in a cross build. The combined binary contains both architectures. | Test the packaged app, permissions, HID, edits, reconnect and installation on macOS. |
| Defy | Cable, RF and Bluetooth typing and a return to stock have worked on earlier builds. | Start with a stock custom layout, complete first install, verify settings and both scanners, restore both stages in Bazecor, then check the layout. |
| Voyager and Moonlander | Both supported revisions have run KeyHoarder. Oryx restored both to stock on 23 December. | Repeat guided install, update and rollback on the release candidate. |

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
| Chrome with a read only Linux HID test adapter | Loaded all three attached keyboards on Home and each individually in the editor. The adapter supplied reports in place of Chrome's device chooser |
| QEMU | 11 suites passed. Three additional trials require a private backup and were skipped |
| Dock recovery | 8,136 simulated interruption states per erase limit. 288 startup cases |
| Release selection | A clean export changing one Voyager assignment produced a new Voyager image only. Rebuilding identical sources retained all four binary hashes and versions |

The local candidate's Neuron was 179,288 bytes with 936 bytes remaining inside the rollback limit. The scanner was 51,456 bytes. A change to formatting, toolchain or features can affect image size. Measure the actual distribution files before flashing.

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
