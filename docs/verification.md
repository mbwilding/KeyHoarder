# Verification and release checks

This is the hardware and software acceptance record for release preparation on 27 December 2026. A build or a virtual keyboard test alone does not establish device support.

## Physical checks

| Environment | Evidence | Still to verify before sharing |
| --- | --- | --- |
| Browser | A Defy update through the site on 0.1.34 retained all 2,324 settings bytes. Hardware reports confirmed RF brightness on 0.1.35 and steady lights when reloading 0.1.38. | Run the new web build with real WebHID, including overlapping sessions and a save. |
| Linux | Read the installed Defy, Voyager and Moonlander individually and together. | Check edits, discard, save, restart and reconnect on the packaged build. |
| Windows | Native HID and installer code cross checked. | Test physical discovery, permissions, HID, edits, reconnect and installation on Windows. |
| macOS | Intel and Apple silicon code cross checked. | Test the packaged app, permissions, HID, edits, reconnect and installation on macOS. |
| Defy | Cable, RF and Bluetooth typing and a return to stock have worked on earlier builds. | Start with a stock custom layout, complete first install, verify settings and both scanners, restore both stages in Bazecor, then check the layout. |
| Voyager and Moonlander | Both supported revisions have run KeyHoarder. Oryx restored both to stock on 23 December. | Repeat guided install, update and rollback on the release candidate. |

The next hardware test is the Defy first install and stock recovery with a verified Bazecor backup, another keyboard available and the recovery button accessible. Do not interrupt a write to test recovery on a daily use keyboard.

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
