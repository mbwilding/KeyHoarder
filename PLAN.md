# Defy Wireless Neuron Rust port

Build an Embassy application for the nRF52833 that replaces the Neuron application and works with both stock Defy halves. Use the [2.6.0 baseline](docs/defy-2.6.0.md) reported by the connected keyboard. Leave the wired Neuron and both half firmwares for later.

The first useful milestone is typing over USB through the wireless Neuron with both halves connected by cable. This tests the real half protocol, matrix and host reports before adding radio timing. The replacement must also work with the halves untethered over RF, in mixed configurations and with a Bluetooth host.

## Architecture

| Location | Responsibility |
| --- | --- |
| `crates/dygma-protocol` | Shared `no_std` packet formats, CRC, SPI link messages, RF framing and versioned payloads. No hardware dependencies. |
| `crates/hid-reports` | Vendor neutral HID usages and report builders. |
| `crates/keyboard-lighting` | Shared effects, animation timing, trails, fades and RGBW conversion for controllers and independent LED processors. |
| `crates/keyboard-engine` | Vendor neutral key processing, layers, roles, macros, combos, lighting state and delivery queues. Pass timestamps and events in, return actions for the board to perform. |
| `crates/dygma-device` | Defy Neuron facts: USB identity, stock descriptors, memory map, CRC32, N2 request record and the stock Focus help used to identify stock firmware. |
| `crates/dygma-split-link` | Defy split link: matrix halves, wired handshake, battery filters, lighting packets for the stock halves and RF delivery. |
| `crates/dygma-rf-gateway` | Typed vendor RF tables, callbacks, startup and byte streams for compatible controllers. |
| `crates/dygma-connection` | Offline model of the stock CommunicationsN2 connection selector: channels, hands, wired and RF link handshakes, input merge and battery samples. |
| `crates/keyboard-settings` | The configuration `Model`, its versioned record, scalar table, session state (`Configuration`) and the boot key confirmation. |
| `crates/settings-store` | Two slot, power cut safe storage for the settings record over any `NorFlash`. |
| `crates/config-protocol` | Vendor HID configuration protocol: framing, postcard messages, requests, responses and events. |
| `crates/config-client` | Host side of the configuration protocol, a Linux hidraw transport and whole model backup and restore. |
| `crates/usb-composite` | USB keyboard runtime: `Events`, the keyboard and configuration HID interfaces, the report queue, HID tracking and the RF pair replay. Boards supply a `Platform` for loader entry, saved settings and diagnostics. |
| `crates/split-matrix` | Whole matrix and per key debounce, half row composition and release on disconnect. |
| `crates/usb-sim` | Host `embassy-usb` driver mock with scripted control, endpoint and VBUS events, plus a polling executor for tests. |
| `keyboards/dygma/defy/neuron-wireless` | Embassy entry point, memory map, pins, interrupts, VBUS, SPIS bridge, radio resources and the `Neuron` platform with the N2 loader request, first save and settings page scan. Keep each peripheral under one owner. |
| `tools/neuron-inspect` | Offline checks of the HEX, ARM ELF and captured pointers. The separate `neuron-flash` binary shares the validated image builder and defaults to an offline plan. Keep serial dependencies on the host. |

Add `firmware/neuron-wired` and a half firmware target only when those boards are being worked on. Share wire formats across endpoints. Share Neuron behaviour across controllers. Keep linker scripts, board pins and vendor interfaces local to the target.

## Progress

**Defy capture rehearsal, 21 December 2026.** The [Neuron capture and return](docs/neuron-flash.md#guarded-stock-capture) passed 5,330 simulated interruption states per erase limit. Both archived images passed the intended offline previews and failed when swapped. The [keys only build](docs/defy-halves.md#keys-only) passed all 80 simulated matrix positions and stock recovery after 248 interrupted installs. The [paired radio model](docs/connection.md#key-reports-behind-battery-readings) kept all transitions ordered in 432 queue and USB trials. [Idle status](docs/defy-power.md#idle-matrix-in-the-status-report) recovered three lost releases without additional wakes. All 684 default tests, 736 with inspector features and 14 QEMU suites passed. No hardware access. Next, with approval, back up the sixth HID settings, test the diagnostic on the Neuron, verify both cabled stock spans and return to the same build. Independent half recovery and physical board checks remain open.

**Defy final releases, 21 December 2026.** The [RF model](docs/defy-power.md#losing-the-final-release) recovers two lost releases without polling or timing out a hold. The last report reached USB within 14 simulated ms across 324 combined loss trials. The [stock pipe replay](docs/connection.md#paired-rf-backlogs) preserved all 6,656 mixed frames. All 676 default tests, 14 QEMU suites and wired rollback rehearsals passed. No hardware access. Three silent losses can still leave a key down. Next, exercise the negotiated half and Neuron together with full telemetry queues and blocked USB writes. Measure when the release reaches HID and check that new presses retain their order.

**Defy repeated presses, 21 December 2026.** Reproduced 84 missed presses in 288 restart trials after both releases were lost. The [RF model](docs/defy-power.md#repeated-presses-after-lost-releases) now distinguishes a new press from a hold without extra radio packets. All 342 new USB scenarios, 672 default tests, 14 QEMU suites and the [wired rollback checks](docs/defy-halves.md#wired-lab-build) passed. Two wired lab builds matched. No hardware access. Next, test loss of the final release and refresh with no further typing. Check recovery without polling or releasing a genuine hold.

**Defy short taps, 21 December 2026.** Fixed missed taps during RF restart in the [USB model](docs/defy-power.md#short-taps-during-radio-restart). All 652 new trials passed. The private handover reply lets the half skip a press the Neuron has already seen. All 14 QEMU suites, ARM builds, 667 staged host tests and simulated rollback passed. No hardware access. A visible disconnect releases modifiers. Physical radio, battery life and independent recovery remain unverified. Next, simulate a lost release and a second press of the same position during a reconnect, including a modifier on the opposite half.

**Defy RF recovery and Live View, 21 December 2026.** The [rejoin tests](docs/defy-power.md#lost-spi-grants-and-confirmations) recovered all 12 previously missed presses. All 132 cases delivered both taps once. The [dock model](docs/connection.md#rust-wireless-support) now retries on valid readings and rechecks USB before selecting a radio. Removed Layer Lens. Live View and Follow use the existing [configuration events](docs/config-protocol.md). Both firmware builds, 666 working tree host tests, 108 Configurator tests and 14 QEMU suites passed. No hardware writes. Actual RF, Bluetooth, battery life and independent half recovery remain open. Next, test a lost tap released before rejoining and a second press of the same key across that gap.

**Defy interrupted SPI replies and key writes, 21 December 2026.** The [outer frame tests](docs/defy-power.md#interrupted-coprocessor-frames) passed 852 USB restart cases and 28 idle and short tap trials. The [grant tests](docs/defy-power.md#lost-spi-grants-and-confirmations) recovered an unsent key in 7 to 8 simulated milliseconds without restarting. Across 72 faults no press repeated. Twelve deliberately dropped presses after a write were suppressed as possible duplicates. Passed 690 default tests, nine optional tests separately, 155 half and loader tests, ten scanner USB scenarios, ARM and QEMU replays, simulated rollback, Bazecor simulation and build checks. No hardware writes. The 4 ms quiet window, physical RF, battery use and independent recovery remain unverified. Next, test whether the Neuron can distinguish an unreceived press from a held key during rejoin, with and without a visible disconnect.

**Defy key timing and lighting recovery, 21 December 2026.** The [switch tests](docs/defy-power.md#switch-timing-across-both-halves) distinguish a 1 ms gap from an overlap on either transport. A clean press reached wired SPI in 3.383 ms in ARM replay and USB in 4 ms in the paired typing model. The [restart tests](docs/defy-power.md#interrupted-lighting-packets) exposed stale layer updates during reconnection. The scanner now drops those updates and can defer new reads while a key settles. All 132 interrupted packet, 82 layer timing and 182 release trials passed. The wired image reproduced at 16,384 bytes. The shorter filter can admit a 4 ms RF pulse. Real switch noise, RF delay, battery use and independent recovery remain unverified. Next, test resets inside the outer SPI frame and ensure valid payloads containing a restart sequence remain intact.

**Defy radio restart and switch timing, 21 December 2026.** Both hands can [reopen the radio](docs/defy-power.md#restarting-the-radio-during-use) without restarting the simulated Neuron. Held keys no longer repeat on reconnection. The other hand keeps typing. A missed handshake gets one timed retry and can resume on new input. The [stock comparison](docs/defy-power.md#comparing-the-scanners) found earlier first presses in stock and better noise rejection and rapid tap separation in the Rust traces. Kept 5 ms debounce. The 673 default tests, nine optional tests, 141 half and loader tests, ten scanner USB scenarios, ARM and QEMU replays, Bazecor simulation and build checks passed. Physical latency, battery draw, charging limits, pairing storage and independent recovery remain unverified. No flash. Next, restart during a fragmented SPI reply and verify that fresh input still arrives once.

**Combo window and editor, 21 December 2026.** Both boards default to 30 ms and respect saved values. The Configurator keeps all five actions visible and shows shared combo numbers. Both firmware builds, 570 host tests, 97 Configurator tests, both settings suites and 14 offline QEMU suites passed. No hardware test. Next, check how Bazecor restores stock half firmware through the Neuron.

**Defy legends, 21 December 2026.** The [Configurator](apps/configurator/README.md) shows R on right modifiers, the actual hold above the tap and US symbols for shifted digits and punctuation. The owner's nine tap and hold keys looked identical in both storage formats in simulation. Passed 95 tests, both Clippy targets, formatting and desktop and web builds. No firmware changes or hardware access. System input layouts can differ from the preview. Next, confirm modifier labels in browsers on Windows and macOS.

**Key names and punctuation, 21 December 2026.** Added distinct punctuation shapes, title case labels and the full Backspace name. The [Configurator](apps/configurator/README.md) recognises Hyper and Meh by their combined modifiers. The owner's simulated Dvorak record matched before and after preview. All 90 Configurator tests, Clippy, formatting and desktop and web builds passed. No firmware changes. Next, verify readability of the small thumb labels on a physical display.

**Platform modifier, 21 December 2026.** A [single resolver](apps/configurator/src/platform.rs) supplies the textual modifier names on keycaps, the bottom keyboard, shortcut controls and descriptions. The shortcut bar and picker use the same casing as the keycap and hold labels for Ctrl, Super, Win, Cmd, Alt and AltGr. All 89 Configurator tests passed, including simulated HID code checks. Native and wasm Clippy and both app builds passed. Verified the Linux view and simulated Windows and macOS in the Dvorak preview. No firmware changes. Next, check detection in Windows and macOS browsers.

**Keycap labels, 21 December 2026.** The [Defy thumb angles](keyboards/dygma/defy/keyboard.toml) mirror across layers, including the final degree of adjustment on Move to L4 and Delete. Main labels stay centred with or without a hold action. The hold caption stays fixed when a symbol is enlarged. Keycaps use outlined white text. Verified the saved Dvorak layer and temporary white key and thumb examples in simulated views from 412 × 900 to 2400 × 1500. The saved record stayed unchanged. Passed 88 Configurator tests, Clippy and desktop and web builds. Earlier host and board checks passed and the Neuron matched its baseline. No hardware changes. Next, check small outlined labels at desktop display scale.

**Defy top edge, 21 December 2026.** Matched the [outline](keyboards/dygma/defy/keyboard.toml) to the owner's photo. The top now rounds into a flat section centred on each highest key. Multiple guide points can follow one LED without changing the 53 addresses per side. The owner approved the left preview. Checked both halves in simulated desktop and 4K views. All 82 Configurator and 11 manifest and registry tests passed, including every LED hit target. Native and wasm Clippy, builds, formatting and links passed. The standard Neuron image still matches its baseline exactly. The photo establishes the visible shape only. Next, compare individual LED positions with the powered board when available.

**Defy service and power, 20 December 2026.** Both simulated halves now receive the saving setting on connection and on changes. The [sleep and wake replay](docs/defy-halves.md#energy-saving-and-wake) keeps the first layer key. All 14 QEMU suites passed, including replay of the private settings export. The standard Neuron is 72,976 bytes. Two builds of the 14,848 byte lab half matched and 248 interrupted candidate installs rolled back in simulation. The [optional capture diagnostic](docs/defy-halves.md#usb-stock-capture) and host receiver passed for both simulated 221,184 byte stock regions and eleven fault cases. No device access or real backups. The owner has no spare, no independent recovery and wants no disassembly. Keep the stock halves in service. The next physical milestone is to verify the loader, power limits and recovery on independently recoverable hardware before any half write. Battery sensing, charging, physical sleep, RF and Bluetooth are outstanding.

**Configurator controls, 20 December 2026.** The Follow eye now controls layer changes in both directions and starts on. Expand hides editing controls until Escape or collapse. Both mirrored notches align with the highest key centres. The Tab arrow, Settings width and sleep delay controls were checked in simulated views. Passed 82 Configurator tests and native and web builds. Verify following, expanding and wake on the real hardware when available.

**Configurator workspace, 20 December 2026.** The editor hosts Keyboard Manager, Settings and Firmware Update as dialogs. Desktop and WebHID open eligible keyboards concurrently with separate queues. Choose one from the toolbar. Manager previews follow each active layer. The centred picker remembers QWERTY, Dvorak, Colemak or Workman and the draggable panel height locally. The palette lives in `ui/theme.rs`. Refined the mirrored Defy top edge without changing LED order. Checked 79 Configurator tests, nine registry and manifest tests, native and wasm Clippy, formatting, web build, mock WebHID discovery, desktop preference reloads and snapshots from 320 to 3840 px. The simultaneous read test loaded both attached keyboards and switched between their settings without edits. Next, verify simultaneous live layer events on two real WebHID devices. Virtual sessions are temporary.

**Wired keyscanner, 20 December 2026.** After initial sync, debounced changes immediately request a write. Idle polling still supplies SPI clocks. [Paired replay](docs/defy-halves.md) reduced worst simulated Neuron dispatch under load from 1900 to 900 µs after debounce and latest PWM completion from 4400 to 3400 µs. Maximum skew increased from 820 to 900 µs. All 32 bouncing transitions arrived once. Passed 90 host tests, 240 timing cases, 516 interruptions, 32 restarts, ARM replay, simulated rollbacks, host and ARM Clippy, formatting and Neuron baseline comparison. Both 14,592 byte builds matched. No flashing. Radio, charging and battery sensing remain open on custom halves. Next, establish independent recovery and electrical limits before measuring on hardware.

* 20 December 2026. Follow now belongs only to the editor. Home always uses the connected keyboard’s active layer colours without pointer or held key effects. Passed 71 Configurator tests, Clippy, desktop and web builds. Next, check Home during a physical momentary layer change.

* 20 December 2026. Follow is shared by Home and the layer toolbar. It tracks physical layers and shows colours and held keys on the connected preview. Live controls dropdown commands independently. Home keycaps no longer brighten on hover. Passed 70 Configurator tests, native and wasm Clippy and desktop and web builds. Next, check the preview while holding a physical layer key.

* 20 December 2026. The Live switch sits beside Clear. Linux listens for hidraw changes through inotify and the browser listens for WebHID connections. A sole new keyboard opens from the manager without interrupting another session. Passed 68 Configurator tests, native and wasm Clippy, both builds and a mock Chrome hotplug trial. Next, plug in a real keyboard with the manager open to check udev timing.

* 20 December 2026. Keyboard Manager scans on Linux startup and reuses existing browser HID grants. One match opens the editor, multiple matches show a centred list and Disconnect returns to the list. Add virtual opens a model chooser. Removed the event log and softened the Defy preview. Passed 66 Configurator tests, attached settings reads on both boards, native and wasm Clippy, desktop and web builds and Chrome tests with mock HID grants. Next, reload the published origin with a real authorised keyboard and check permission retention.

* 20 December 2026. Live defaults on and synchronises the dropdown and keyboard both ways. With Live off the editor can browse independently. The keyboard stays visible while the lower controls scroll. Mirrored bends shape the Defy top edge and the preview blends in Oklab by distance. Passed 65 Configurator tests, nine manifest and registry tests, Clippy, formatting, desktop, web, both firmware builds and the Defy baseline check. Next, verify layer switching and the outline against a physical Defy.

* 20 December 2026. The Defy declares 53 LED centres once and mirrors them across x = 8.115. The Configurator blends the preview around each closed curve. All 106 simulated clicks changed only the intended LED. Passed 63 Configurator and nine manifest and registry tests, desktop and web builds, Clippy, formatting, both firmware builds, the Defy baseline check and links. Next, compare the preview with the physical LED positions at the thumbs and wrist rests.

* 20 December 2026. The owner confirmed the double hits are fixed. The [Configurator](apps/configurator/README.md) now watches held keys across pages and follows actual layer changes automatically. Added byte limited layer names, notifications above dialogs with a measured countdown, dropdown dismissal and scaling for the board and LEDs. Checked both layouts at eight sizes, 61 simulated tests, the attached Defy load, two firmware event tests, desktop and web builds, Clippy and formatting. Next, check physical momentary layer holds in the updated UI and continue RF integration.

* 20 December 2026. Installed the [sixth HID build](docs/neuron-flash.md#guarded-hid-upgrade) after 3,095 simulated states per limit. It releases earlier letters during a pending hold and publishes battery changes. The attached Configurator passed and settings matched byte for byte. Confirm real typing on R, W, D and Y. The installer now reads the confirmation text from the Defy manifest.
* 20 December 2026. Added [shared Bluetooth HID and RF bindings](docs/connection.md#rust-wireless-support). The RF guest exercised the vendor callback and byte transfer functions with simulated radio hardware. Both standard images built, the Defy matched its baseline, 556 host tests, 239 diagnostic USB tests, 58 installer and gateway tests and 14 QEMU suites passed. Next, connect the selector to the Neuron service loop in a separate build and verify clock and interrupt ownership. RF and Bluetooth remain disabled on the keyboard.

* 20 December 2026. Removed the fallback for unsupported [battery events](docs/config-protocol.md#battery-events). The installed Defy needs the controller update before this Configurator can connect. Passed 54 simulated Configurator tests, native and wasm Clippy, fmt and links. No hardware access. Next, rehearse the guarded controller upgrade.

* 20 December 2026. Removed manual battery refresh from the Configurator and used the manifest to choose zero, one or two [battery indicators](docs/config-protocol.md#battery-events). Passed 54 Configurator tests, native and wasm Clippy, fmt and links. The single keyboard was simulated. Next, verify live updates with the upgraded Defy controller.

* 20 December 2026. Added [HID battery events](docs/config-protocol.md#battery-events) and gated the publisher and Configurator controls on the battery capability. Both board builds, 550 default tests, 238 diagnostic USB tests, 53 Configurator tests, 22 Voyager tests and 14 QEMU suites passed. No hardware access. Next, rehearse the controller upgrade and check live events with stock halves. Custom half sensing remains open.

* 20 December 2026. [Shared lighting and debounce](README.md#sharing-code-across-keyboards) now serve both boards. Voyager positions come from its manifest. Both firmware builds, 548 default tests, 22 Voyager tests, 49 Configurator tests, 49 half and recovery tests and 14 QEMU suites passed. No hardware access. Next, check physical lighting and scan latency on the Voyager and verify recovery and LED current limits on the Defy.

* 20 December 2026. Added [Defy battery and pairing displays](docs/defy-halves.md#firmware-status-displays) outside the nine ordinary effects on both keyboards. Simulated status, restoration, paired ARM replay and 240 interrupted installs passed. Live telemetry and physical checks remain open. Next, verify board recovery and electrical limits.

* 20 December 2026. Built the [wired half lab package](docs/defy-halves.md#wired-lab-build) and ran two copies through the published loader in simulation against the Rust controller. Added lighting effects, 528 interrupted SPI cases and full page readback. All 220 simulated interrupted installs and both complete installs restored stock. A loader version check now distinguishes the installed program from the loader. All 14 QEMU suites passed. Next, verify independent scanner recovery and board power limits before a hardware trial. No hardware access. Charging and radio are outstanding.

* 20 December 2026. [Momentary layer restart trials](docs/defy-halves.md#restart-during-a-momentary-layer) found stale keys during a watchdog outage. The new wired half identifies its 1 ms polling interval. Only those sessions expire after 50 ms. All 32 restart trials passed. Next, interrupt live SPI exchanges during a layer change and check stale replies and recovery.

* 20 December 2026. [Standalone failure handling](docs/defy-halves.md#startup-and-exception-stops) passed 11 startup faults, 304 handler entries and 54 damaged metadata checks. The ELF has no loadable vectors. Next, test a watchdog restart of either half during a held momentary layer and verify release and LED recovery.

* 20 December 2026. [Replayed the loader command window and watchdog recovery](docs/defy-halves.md#watchdog-recovery). The half permits one retry after its own watchdog expires. Both sides passed transient and persistent fault scenarios. Actual reset behaviour remains unverified. Next, test a standalone stop path for startup errors and exceptions offline.

* 20 December 2026. [Resolved the loader offset difference](docs/defy-halves.md#loader-handoff-and-offline-layout). The published profile can read the seal. Rehearsal jumps using the validated program address. Replayed validation, command and normal boot, synthetic vectors and RAM clearing. The diagnostic Neuron passed 288 startup cases. Next, exercise reset after failed startup and check the watchdog recovery path offline.

* 20 December 2026. [Replayed the published loader exit and ARM inspection entry](docs/defy-halves.md#loader-handoff-and-offline-layout). Restarted PLL_USB and released peripherals for the observed reset mask. Four runs and eleven fault cases passed. The survey rejects the published loader’s program offset. Next, simulate vector entry and RAM initialisation offline. Installed loader and recovery remain unknown.

* 20 December 2026. Added [loader handoff checks and an offline RP2040 layout](docs/defy-halves.md#loader-handoff-and-offline-layout) for the wired loop. Clock and watchdog models passed. The 6,744 byte code section fits the provisional application window. The ELF lacks boot entry and vectors. Actual loader state and independent recovery remain open.

* 20 December 2026. Implemented [optional RP2040 underglow](docs/defy-halves.md#underglow) with PIO0 and DMA channel 2. All 240 simulated timing trials passed with both LED paths active. Physical polarity, power, timing and independent recovery remain unverified.

* 20 December 2026. Fixed [a lost layer key after a missed SPI write](docs/defy-halves.md#delayed-replies-and-recovery). All 160 USB delay simulations and 26 missed transfer cases passed. Physical fill bytes, rearm timing and independent recovery remain unverified.

* 20 December 2026. Implemented [nonblocking Neuron transfers](docs/defy-halves.md#nonblocking-neuron-exchange). All 80 simulated combinations of scan offsets, hands and service intervals kept the 1 ms matrix cadence. The largest PWM completion gap was 820 µs. Real Neuron timing and physical recovery remain open.

* 20 December 2026. Added [DMA for key LED writes](docs/defy-halves.md#dma-timing). Both simulated changes finished 300 µs apart across the halves. Matrix sampling continues during DMA. The synchronous Neuron exchange still overruns a tick on the active side. Hardware timing and recovery remain open.

* 20 December 2026. Implemented [shared SPI0 and key LED output](docs/defy-halves.md#shared-spi-and-key-led-driver) for RP2040. Simulated register tests passed with both halves, timer wrap and transfer failures. LED writes can exceed the scan period. No hardware trial.

* 20 December 2026. Traced the [scanner and key LED buffer](docs/defy-halves.md#scanner-and-key-leds) and implemented both in Rust. Simulated opposite half updates passed with GPIO inputs. All 1,834 interrupted restores recovered in memory. Board timing and independent recovery remain unverified.

* 20 December 2026. Built the [optional Neuron loader survey](docs/defy-halves.md#neuron-loader-survey) with bounded I2C and cached HID results. Host tests and 288 QEMU startup cases passed. No physical trial. Independent half recovery and the guarded upgrade rehearsal remain open.

* 20 December 2026. Verified the [Defy half package and source inventory](docs/defy-halves.md), rehearsed stock recovery in memory and tested the first wired Rust half library with the Neuron model. Physical recovery and board drivers remain open.

* 20 December 2026. Installed the Voyager LED image. Application readback and both settings slots matched. The attached Configurator test reported `Loaded`. Physical LED, typing and power cycle checks remain open.

* 20 December 2026. Built and host tested [Voyager lighting](docs/voyager.md#led-checks) for both halves. The installed image is unchanged. Physical lighting, power and typing checks remain open.

* 20 December 2026. Firmware Update shows [flashing instructions](docs/keyboards.md#manifest) from each keyboard manifest. Voyager installation still uses DFU outside the app.
* 20 December 2026. Installed the fifth Defy HID build through the [guarded upgrade](docs/neuron-flash.md#guarded-hid-upgrade). Settings matched after restart.
* 20 December 2026. Added the [build and flash guide](README.md) for the Voyager and Defy. The Defy upgrade still needs updated pins and a rehearsal.
* 20 December 2026. Flashed Voyager `0d42ef0` and verified all 78,496 bytes. The Configurator read the saved settings after restart. Typing and an unplugged power cycle remain unchecked.

### Replacement readiness

**Focus removed, 20 December 2026.** The firmware no longer has Focus, the CDC interface, Layer Lens report 5, the stock page migration or the stock image codec. Every configuration and loader operation runs over the [HID configuration protocol](docs/config-protocol.md), and settings live in the [versioned store](docs/settings-store.md). The ordinary image shrank by 19,472 bytes. Bazecor no longer works with the Rust firmware; it still works after a stock rollback. The Focus era records are in [docs/history](docs/history/README.md). Next: a guarded upgrade direction from the installed persistence build, rehearsed in QEMU, then the hardware install with approval and a settings restore from the private record.

The [fourth wired trial](docs/physical-recovery.md#fourth-wired-rust-trial) passed typing on both stock halves, custom layers, lighting and restore of 43 settings into RAM. The [fifth wired trial](docs/physical-recovery.md#fifth-wired-rust-trial) installed the persistence build through the [guarded installer](docs/neuron-flash.md#guarded-persistence-installer). All 43 settings survived an unplugged power cycle from flash with both halves typing. The [Stage 3](#3-establish-safe-startup-and-recovery) priority is now software bootloader entry and return without the internal button, then the Neuron status LED. Recovery after interrupted programming remains open.

The [Focus inventory](docs/history/bazecor-focus.md#coverage-and-remaining-work) covers 77 advertised names out of 89. [Offline persistence checks](docs/history/focus-storage.md#persistence-acceptance) passed. The [fifth wired trial](docs/physical-recovery.md#fifth-wired-rust-trial) saved all 43 settings to flash on hardware. RF, Bluetooth, pairing, live Bazecor operation and stock update interoperability remain open. The [historical handoff](docs/startup.md#historical-n2-through-s140) cleared both masks and kept VTOR zero. Keep the [installed loader evidence](docs/recovery.md#evidence-still-needed-from-dygma) separate from the RAM rollback model. Leave further experimental HID scheduling changes for evidence of a specific problem.

### Checklist

* [x] Identify the connected device, pin the matching source and compare the released radio image and HID report descriptor.
* [x] Establish a locked toolchain, native tests, an offline HEX inspector and an idle Embassy ELF.
* [x] Model SPI packet slots, RF frames and the 2.6.0 key matrix. Test with synthetic vectors derived from the official code.
* [x] Replay two simulated SPI peers through discovery, retry, handshake, key input and reconnect. Both socket orders pass.
* [x] Generate keyboard and volume reports from both default layouts. Replay a batched tap and a chord across halves through the report generator.
* [x] Confirm the five byte key length in the released half binary.
* [ ] Measure actual clock rate, first CS, minimum CS gap and response ordering if a capture becomes available.
* [x] Replay both halves through Embassy USB on a simulated host. Check descriptors, Ctrl+P during a disconnect, LED and raw output, Focus queries, suspend and reconnect.
* [ ] Track the two [USB descriptor differences](docs/defy-2.6.0.md#embassy-usb-comparison) through host compatibility testing.
* [x] Audit the pinned RF handoff, restore MSP in Rust, check ELF bounds and rebuild the stock package in memory. Verify the candidate preserves the RF prefix.
* [x] Verify the user supplied Bazecor export against the Neuron ID and secure a separate private copy. Restoration and bond preservation remain untested.
* [x] Trace the [packaged Bazecor uploaders](docs/installed-uploader.md) and standalone Dygma flasher. Document the stock software entry erase and the N-2 layout correction.
* [x] Add [Rust flash plans](docs/neuron-flash.md) for stock and Rust applications with optional RF inclusion. Test serial sequencing against a synthetic peer and pointer selection with synthetic words.
* [x] Check stock USB descriptors, CDC binding, release files and private backup copies passively. Rehearse all four uploads against simulated flash.
* [x] Correlate [passive USB history](docs/recovery.md#passive-usb-checks) against the private export. The initial 38 application sightings matched before the physical rehearsal. Check descriptor identity and CDC ACM before accepting a cycle.
* [x] Audit the [GitHub flasher tags and factory tools](docs/installed-uploader.md#dygmalab-github-flasher). Both tagged sources select unsized erase even with `false`. No verified read only Defy bootloader query was found.
* [x] Compare [both public N2 images](docs/n2-bootloader.md) with the Rust inspector. Trace startup, conditional flash writes, USB replies and erase limits. Reproduce the historical acknowledgement mismatch in the mock.
* [x] Extend the [lower base search](docs/n2-bootloader.md#search-for-the-lower-base) to 188 HEX inputs. No confirmed `0x75000` image surfaced. Check full historical acknowledgements across fragmented reads and all four simulated uploads.
* [x] Audit [bootloader identity in application mode](docs/recovery.md#bootloader-identity-in-application-mode). Match all 89 cached Focus names and the USB template against the release. Neither settings nor the chip ID exposes the loader base.
* [x] Connect both [Embassy SPIS ports](docs/spis.md) to USB, run independent timeouts and check the linked interrupt vectors. Exercise the asynchronous socket loops and USB reports with simulated peers.
* [x] Trace [stock half startup and reconnect](docs/stock-half.md). Replay fresh discovery with stale DMA replies, rapid half restarts, late data and a Neuron restart while the half is online.
* [x] Trace [reset sequencing and the divider loop](docs/spis-timing.md), simulate delayed acquisition on either port and replay simultaneous batches on Cortex M4. Poll both sockets between slots.
* [x] Replay [staggered SPIS and USB contention](docs/spis-timing.md#staggered-arrivals-and-usb-contention) with either socket leading. Bound CDC and HID work per poll, invalidate stale pending HID writes on overflow and check both sockets during dense scans.
* [x] Replay [control transfers and suspend](docs/spis-timing.md#control-transfers-and-suspend) during staggered SPIS input. Trace synchronous USB DMA waits. Their hardware duration remains unknown.
* [x] Simulate [USB reset and superseding SETUP](docs/spis-timing.md#usb-reset-and-interrupted-control-transfers) during partial reads and writes. Verify socket rearming, stale data removal and immediate reconfiguration.
* [x] Replay [VBUS loss during pending EP0](docs/spis-timing.md#usb-power-loss-with-both-sockets-active). Clear stale application state on a low sample and verify reconnect on both sockets after reset or SETUP and reconfiguration.
* [x] Latch [USBREMOVED in CLOCK_POWER](docs/spis-timing.md#brief-outages-between-samples). Audit the linked handler and replay brief outages before and during USB polling with both sockets active.
* [x] Replay [combined USB power flags and delayed readiness](docs/spis-timing.md#usb-startup-and-regulator-readiness). Verify regulator wakes, pullup ordering and continued socket traffic. Preserve a rapid reconnect after regulator failure.
* [x] Replay [missing READY and pullup power loss](docs/spis-timing.md#missing-ready-and-pullup-power-loss) with both sockets. Check live power before connection and preserve removal through the first bus level check. A permanently absent READY still blocks USB.
* [x] Replay [repeated outages and delayed CLOCK_POWER](docs/spis-timing.md#repeated-outages-and-delayed-clock_power) during USB retries. Gate retries on live VBUS and pending removal. Verify both sockets, regulator wake and the application range at that revision.
* [x] Replay [delayed removal across bus reset and configuration](docs/spis-timing.md#delayed-removal-across-bus-reset-and-configuration) with both sockets active. Block stale CDC and HID writes, preserve fresh writes and recognise a second outage.
* [x] Compare [repeated configuration and interrupt masking](docs/spis-timing.md#repeated-configuration-and-interrupt-masking) with and without pending power. Mask only CLOCK_POWER and distinguish interrupt entry from rearming both sockets.
* [x] [Yield between EP0 requests](docs/spis-timing.md#yielding-between-control-requests). Replay configuration and descriptor bursts, both SPI rearm waits, full replies and reset during the yield.
* [x] Compare [stock and Embassy SPI rearming](docs/spis-comparison.md) through TASKS_RELEASE on both sockets. Check idle and busy thread scheduling, interrupt execution and both stock semaphore orders offline.
* [x] [Rearm predictable replies in the SPIS interrupt](docs/spis-comparison.md#immediate-rearming-with-async-dispatch) with two RX banks per socket. Check deferred acquisition, a latched second END and unchanged async dispatch offline.
* [x] Handle [three consecutive arrivals per socket](docs/spis-comparison.md#three-consecutive-transfers-per-socket) during USB and lighting work. Check invalidated polls, missed grants and all eight mock HID write times.
* [x] Exercise [sustained staggered bursts](docs/spis-comparison.md#sustained-staggered-traffic) with blocked HID writes and lighting retries. Verify the latched confirmation, neutral report, restored hold and final release on both sockets.
* [x] Compare [stock HID overflow and pending writes](docs/spis-comparison.md#hid-queue-and-pending-writes) in both release orders. Preserve 250 keyboard transitions in Rust and verify recovery beyond the scan reserve.
* [x] Profile [HID drain latency](docs/spis-comparison.md#draining-hid-during-active-typing), Layer Lens, Focus and [stack usage](docs/memory.md#hid-drain-stack-measurements) while typing continues on both sockets.
* [x] Compare [bounded Layer Lens service](docs/spis-comparison.md#bounded-layer-lens-scheduling) with keyboard priority under sustained input. Measure additional key delay and preserve outstanding releases, macro ordering and overflow recovery.
* [x] Verify [compact keyboard records](docs/spis-comparison.md#compact-keyboard-records) with both sockets active. At 248 reports Lens wait fell from 324 to 7 simulated ms with unchanged keyboard p95, maximum and static RAM. Check both release orders, wraparound and recovery.
* [x] Measure [stale input replay](docs/spis-comparison.md#prolonged-hid-stalls) after ten seconds of blocked HID with both sockets active. Check both release orders, mixed widths and the first three USB turns.
* [x] Compare [timed HID recovery](docs/spis-comparison.md#timed-hid-recovery) with retention across 27 paired workloads. Keep retention because expiry can repeat Backspace, merge releases and cancel unfinished macros.
* [x] Prototype [tracking accepted keyboard releases](docs/spis-comparison.md#tracking-accepted-key-releases) during HID stalls. Check both release orders, continuous holds, repeated expiry, fresh presses, discarded taps, macros and Lens.
* [x] Measure [SPI rearming during tracked expiry](docs/spis-comparison.md#spi-rearming-during-tracked-expiry) with both sockets and Focus traffic. Compare filtering and batch sizes, including saturation before and during recovery.
* [x] Measure [finalisation with larger chords](docs/spis-comparison.md#finalisation-with-larger-chords) and staggered SPI reads in both directions during Focus traffic. At 32 accepted keys individual releases peaked at 64,807 instructions versus 18,995 for two release groups.
* [x] Prototype [bounded report reconstruction](docs/spis-comparison.md#bounded-report-reconstruction). Preserve release order and grouping, handle fresh input, pending writes and USB reset across yields, then repeat the staggered SPI and Focus measurements.
* [x] Reduce [temporary release storage](docs/spis-comparison.md#compact-release-groups-and-full-width-reports) from 6,960 to 696 bytes. Compare compact and full width mappings, both socket orders, grouped releases and drain delays with Focus active.
* [x] Compare [scan budgets and first accepted release](docs/spis-comparison.md#scan-budgets-and-first-accepted-release). At 171 entries the peak dropped to 12,316 guest instructions and the first chord release took 8 simulated ms. Successful retries lost a fresh tap at every budget.
* [x] Prototype [preserving fresh taps across expiry retries](docs/spis-comparison.md#fresh-taps-during-expiry-retries). Compare 171 and 256 entry scans, overlapping held keys, USB progress, resets and log saturation. Successful retries preserved the fresh press and release at both budgets.
* [x] Compare retaining the queue with [restarting after USB acceptance](docs/spis-comparison.md#restarting-after-usb-accepts-a-pending-report). Check repeated progress, fresh taps, continuous holds, reset, saturation and both sockets with Focus traffic. First release fell from 160 simulated ms to between 9 and 12 ms after USB resumed.
* [x] [Service SPI before HID resumes](docs/spis-comparison.md#servicing-spi-before-hid-resumes). At 171 entries, checking the second write reduced the peak from 14,402 to 12,467 guest instructions and avoided a second stale press. Verify reset and cancellation across commit.
* [x] [Release accepted stale keys early](docs/spis-comparison.md#early-release-of-accepted-stale-keys) during consecutive presses and mixed reports. The stale hold fell from 11 or 12 simulated ms to 1 ms with both sockets and Focus active. Check modifiers, fresh taps, cancellation, reset and saturation.
* [x] [Cancel early release recovery](docs/spis-comparison.md#cancelling-an-early-release) during pending and accepted writes. Preserve continuous holds, fresh repeats and release ordering across saturation, reset and renewed stalls.
* [x] [Restart interrupted recovery scans](docs/spis-comparison.md#restarting-an-interrupted-recovery-scan) within the original capture. Verify repeated presses, pending writes, overlap and servicing SPI on commit.
* [x] [Measure staggered SPI arrivals around service on commit](docs/spis-comparison.md#staggered-arrivals-around-spi-service-on-commit) in both socket orders and during USB. Verify fresh reports and Focus progress.
* [x] [Measure arrivals during SPI service](docs/spis-comparison.md#arrivals-during-spi-service) across the last socket checks in both orders. Compare one and two polls with Focus active.
* [x] [Compare conditional SPI polling](docs/spis-comparison.md#conditional-spi-polling-on-recovery-commit) with a single poll and an unconditional second poll. Check wake delivery after the decision and during USB.
* [x] [Inject reads during the completion scan](docs/spis-comparison.md#interrupts-during-the-completion-scan) at all nine signal boundaries and compare a bounded wake check. Verify later wake delivery through USB.
* [x] [Exercise a real Embassy task waker](docs/spis-comparison.md#embassy-executor-wake-delivery) across WFE and resume in QEMU. Check task scheduling, redundant polls and USB delay.
* [x] Build a [host settings image](docs/history/focus-storage.md#host-settings-images). Test header validity, CRC sealing, invalid images and restoration across simulated resets without device writes.
* [x] Simulate [interrupted settings rewrites](docs/history/focus-storage.md#interrupted-rewrites) after both pages are erased. Require explicit legacy import when appended records are missing.
* [x] Model [deferred commits](docs/history/focus-storage.md#deferred-commits-and-reset), repeated edits, timer wraparound and reset flushing against the stock EEPROM backend. Test failed writes and retry handling on disposable RAM buffers.
* [x] Trace [stock Focus commit requests](docs/history/focus-storage.md#focus-commit-requests). Replay the Bazecor save order with pauses, incomplete commands and simulated resets between settings.
* [x] Prototype [bounded asynchronous storage failure handling](docs/history/focus-storage.md#cooperative-settings-writer) in RAM. Test rejected erases, callback timeouts, verification failures and reset requests during pending writes.
* [x] Check [emulated CDC cold starts](docs/history/focus-storage.md#cold-starts-over-emulated-usb), blocked acknowledgements, private backup readbacks and both wired lighting streams and release orders.
* [x] Check restored default layers, Layer Lens and wired startup before USB configuration and after reconnect.
* [x] Measure [settings preparation and verification](docs/history/focus-storage.md#arm-settings-replay) with paired SPI interrupts. Check stack bounds, dense aliases and matched macro playback.
* [x] Exercise [saves during active emulated USB](docs/history/focus-storage.md#concurrent-usb-and-storage) with CDC, HID and both socket transfers. Verify in-flight edits and reconnect before considering a device storage backend.
* [x] Check [torn headers and staged recovery](docs/history/focus-storage.md#torn-headers-and-staged-recovery) with a second interruption and both Bazecor fixtures.
* [x] Compare [stock boot repairs](docs/history/focus-storage.md#stock-startup-repairs) with strict settings restoration through two starts and interrupted writes.
* [x] Verify [timing setters and saved key bytes](docs/history/focus-storage.md#split-timing-setters-and-reset-during-remapping) after interrupted alias rebuilds on both sockets.
* [x] Exercise [live preparation and blocked replies](docs/history/focus-storage.md#live-preparation-and-blocked-replies) through USB reset, suspend and VBUS loss with both sockets.
* [x] Measure [ARM USB and settings together](docs/history/focus-storage.md#arm-usb-and-settings-together), stack and rearm cost. Compare split service and verification block sizes.
* [x] Compare [dense typing during ARM saves](docs/history/focus-storage.md#dense-typing-during-arm-saves) with macro playback, blocked HID and both sockets.
* [x] Allow [saving during blocked reads](docs/history/focus-storage.md#saving-during-blocked-reads). Check reset, exact replies, timer wrap, callback loss and retry on both sockets.
* [x] Measure [ARM startup and USB memory](docs/memory.md#settings-startup-in-reserved-ram) with shared parser and reserved writer storage.
* [x] Connect the [cooperative journal](docs/history/focus-storage.md#cooperative-journal-recovery) to USB and test reset, interrupted recovery, queued edits and staged validation.
* [x] Measure [ARM journal recovery](docs/history/focus-storage.md#arm-journal-replay) with both SPI sockets and isolate RAM erase emulation.
* [x] Test [journal callbacks and updater overlap](docs/history/focus-storage.md#journal-callbacks-and-updater-overlap), including loss of staging during rollback.
* [x] Make [offline Bazecor export replay](docs/history/focus-storage.md#offline-export-replay) available without a device or separate private test harness.
* [x] Exercise [simulated reboot during a save](docs/history/focus-storage.md#simulated-reboot-during-a-save) with blocked acknowledgements, timeouts, repair and USB cancellation.
* [x] Check omitted settings and opaque device data when [restoring over an existing profile](docs/history/focus-storage.md#restore-over-an-existing-profile).
* [x] Compare [legacy palette and combo conversions](docs/history/focus-storage.md#legacy-bazecor-tables) with pinned Bazecor before offline replay.
* [x] Verify [interrupted export replay](docs/history/focus-storage.md#interrupted-export-replay) and full retry at each saved command and staged publication.
* [x] Restart [USB restores](docs/history/focus-storage.md#interrupted-usb-restores) at each missing newline and blocked acknowledgement with both sockets active.
* [x] Trace [BLE metadata at startup](docs/history/focus-storage.md#ble-metadata-at-startup) and test loss of staging during primary recovery.
* [x] Compare [BLE peer reconciliation](docs/history/focus-storage.md#ble-peer-reconciliation) with the release for occupied, retained and new reference combinations.
* [x] Compare the [wireless mode selector](docs/connection.md) and host status packet against the published ARM application in QEMU. Keep both radio backends disabled.
* [x] Pin [RF table markers and declared function addresses](docs/connection.md#rf-table-layout) in offline package verification.
* [x] Replay [RF startup and Focus setters](docs/connection.md#rf-startup-and-focus-power) against the release with the gateway replaced by simulated calls.
* [x] Compare [BLE metadata, pairing key and force flag](docs/connection.md#ble-startup-and-pairing-key) with the released ARM routines on synthetic peers.
* [x] Compare [BLE channel changes](docs/connection.md#ble-channel-selection) and exercise asynchronous waits during Focus readback and dual socket polling.
* [x] Replay [pairing hold timing](docs/connection.md#pairing-hold-timing) with a recorder in place of removal. Keep early requests out of the device.
* [x] Queue [BLE metadata edits](docs/history/focus-storage.md#ble-edits-during-focus-saves) through the RAM journal during blocked CDC replies and either copy.
* [x] Exercise [channel switch interruption](docs/connection.md#channel-switch-interruption) with delayed, missing, rejected and failed journal callbacks.
* [x] Restart the [mode selector](docs/connection.md#forced-startup-across-publication) before every callback during both force flag transitions.
* [x] Preserve [queued peer reconciliation](docs/history/focus-storage.md#peer-lists-during-an-active-save) and reject incomplete synthetic enumerations.
* [x] Compare [RF receive turns](docs/connection.md#rf-receive-turns) including partial frames, queue backpressure and ring wrap against the release.
* [x] Compare [RF transmission and routing](docs/connection.md#rf-transmission-and-routing) with queue wrap, limited space, disconnect and gateway errors.
* [x] Check [confirmed gateway rejections](docs/connection.md#confirmed-gateway-rejections) and prototype retaining the unsent head without automatic retries.
* [x] Compare [side handshakes and cable priority](docs/connection.md#side-handshake-and-cable-priority) with reconnect requests, blocked sends and timer boundaries.
* [x] Verify [matrix releases across transports](docs/connection.md#matrix-releases-across-transports) with overlapping paths and duplicate callbacks.
* [x] Exercise [both RF pipes through emulated USB](docs/connection.md#rf-frames-through-emulated-usb) and reproduce a stale hold during handshake restart.
* [x] Compare [RF release policies](docs/connection.md#comparing-rf-release-policies) for a failed handshake and a complete outage between dispatches.
* [x] Compare [RF configuration and host status broadcasts](docs/connection.md#rf-configuration-broadcasts) with simultaneous replies and asymmetric queue pressure.
* [x] Compare [battery callbacks and Focus reads](docs/connection.md#battery-callbacks-and-focus-reads) at disconnect, refresh and clock wrap.
* [x] Check [RF telemetry over CDC](docs/connection.md#rf-telemetry-over-cdc) with a blocked reply and asymmetric disconnect.
* [x] Compare [battery saving mode](docs/connection.md#battery-saving-mode) across edits, reconnects and startup repairs.
* [x] Compare [side versions and scan intervals](docs/history/focus-hardware.md#released-hardware-handler) and mixed RF broadcasts.
* [x] Interrupt [RF settings delivery](docs/history/focus-storage.md#interrupted-rf-settings-delivery) at every journal submission during two saves.
* [x] Check [RF deadline ordering](docs/connection.md#rf-deadline-ordering) before both side callbacks and connector selection.
* [x] Verify [side defaults during journal recovery](docs/history/focus-storage.md#side-defaults-during-journal-recovery) and inspect RF startup after cuts.
* [x] Check the [brightness continuation bit](docs/lighting-stock.md#brightness-continuation-bit) with opposite stack seeds.
* [x] Replay [RF brightness delivery](docs/connection.md#rf-brightness-delivery) across both halves with blocked CDC and full queues.
* [x] Replay [bounded RF lighting delivery](docs/connection.md#bounded-rf-lighting-delivery) during retries and independent wired reads.
* [x] Merge [mixed cable and RF input](docs/connection.md#mixed-cable-and-rf-input) through overlapping links, USB reset and suspend.
* [x] Check [mixed battery samples](docs/connection.md#mixed-battery-samples) with a cancelled refresh and cross transport status confirmation.
* [x] Replay [RF queues during cable takeover](docs/connection.md#rf-queues-during-cable-takeover) and gate early replies in the optional loss model.
* [x] Replay [RF idle lighting and side sleep](docs/connection.md#rf-idle-lighting-and-side-sleep) through both registration paths, blocked delivery and key wake.
* [x] Test [sleep already in the RF queue](docs/connection.md#sleep-already-in-the-rf-queue) during key wake with a pending Focus edit.
* [x] Verify [gateway callback lifetime and PPI ownership](docs/connection.md#gateway-callback-lifetime-and-ppi-ownership) in the release guest including partial failure.
* [x] Check [RF resource preflight](docs/connection.md#rf-resource-preflight) with Embassy tokens and exhaustive host channel assignments.
* [x] Exercise [RF vector forwarding](docs/startup.md#rf-vector-replay) under PRIMASK and BASEPRI with eight pending interrupts.
* [x] Verify [repeated interrupts inside a handler](docs/startup.md#repeated-interrupts-inside-a-handler) across all eight routes and priority orderings.
* [x] Check [gateway poll and shutdown](docs/connection.md#gateway-poll-and-shutdown) across delayed stops and all pipe IDs.
* [x] Match [paired RF backlogs](docs/connection.md#paired-rf-backlogs) against released queue reads with blocked HID.
* [x] Profile [bounded telemetry draining](docs/connection.md#bounded-telemetry-drain) with blocked HID on both RF assignments.
* [x] Compare the [decoded RF queue](docs/connection.md#decoded-rf-queue) with checksum regeneration and repeat the packet checks.
* [x] Combine [ARM RF and USB replay](docs/connection.md#arm-rf-and-usb-replay) with exact macro readback and both release orders.
* [x] Measure [ARM RF with a RAM journal](docs/connection.md#arm-rf-with-a-ram-journal) while saving the complete macro table.
* [x] Interrupt [ARM RF saves](docs/connection.md#interrupted-arm-rf-saves) before every completion and trace all 68 restarts.
* [x] Enable [compact Focus replies](docs/connection.md#compact-focus-replay) and check cancellation, RAM and recovery.
* [x] Interrupt [ARM startup repairs](docs/history/focus-storage.md#arm-startup-repairs) while CDC is delayed and both RF halves reconnect.
* [x] Verify [timing repairs over successive starts](docs/history/focus-storage.md#timing-repairs-over-successive-starts) and preserve high bytes until an accepted edit.
* [x] Compare [stock timing writes](docs/history/focus-storage.md#stock-timing-writes-and-backup-replay) and warn on truncation during export replay.
* [x] Replay [interrupted ARM timing edits](docs/history/focus-storage.md#interrupted-arm-timing-edits) with both RF queues active and the first setter acknowledgement blocked.
* [x] Match [Superkey timing setters](docs/history/focus-storage.md#superkey-timing-setters) across volatile sessions, save and reboot.
* [x] Verify [byte setters and coupled overlap](docs/history/focus-storage.md#byte-setters-and-coupled-overlap) with QEMU and both CDC restore orders.
* [x] Check [interrupted minimum hold changes](docs/history/focus-storage.md#interrupted-minimum-hold-changes) during dual socket USB replay.
* [x] Separate [simulated submission and mutation](docs/history/focus-storage.md#staged-ram-operations) and restart after every erase page and program word in both directions.
* [x] Compare [partial operations with two sockets](docs/history/focus-storage.md#partial-operations-with-two-sockets) including failed writes, false success and stalled CDC.
* [x] Verify [journal marker callbacks](docs/history/focus-storage.md#journal-marker-callbacks) through publication and retirement under USB pressure.
* [x] Check [RF traffic across marker changes](docs/history/focus-storage.md#rf-traffic-across-marker-changes) at 142 interruption points with blocked HID.
* [x] Validate [raw journal restart](docs/history/focus-storage.md#raw-journal-restart) with torn images and all single bit marker faults.
* [x] Cold start the [complete backup transaction](docs/history/focus-storage.md#complete-backup-transaction-cuts) after each request and mutation in offline replay.
* [x] Exercise [pending callbacks during later edits](docs/history/focus-storage.md#pending-callbacks-during-later-edits) with normal debounce and simulated reboot across both sockets.
* [x] Measure [reserved journal startup](docs/memory.md#reserved-journal-with-the-compact-parser) and compact parser RAM with both ARM build options.
* [x] Compare [wired journal under USB traffic](docs/history/focus-storage.md#wired-journal-under-usb-traffic) across both build options, including full keyboard release order and stack use.
* [x] Compare [macro snapshot copies](docs/history/focus-storage.md#macro-snapshot-copy-experiments) and test cold readback at each word alignment.
* [x] Verify [direct decimal replies](docs/history/focus-timing.md#direct-decimal-replies) for all 16 bit values and compare four builds across 178 ARM cases.
* [x] Compare [SPI service before pending journal work](docs/history/focus-storage.md#spi-service-before-pending-journal-work) with paired arrivals on either side of USB.
* [x] Verify [queued edits after blocked CDC](docs/history/focus-storage.md#queued-edit-after-blocked-cdc) on ARM and across USB disruptions during each marker wait.
* [x] Resolve [fixed setting names](docs/history/focus-timing.md#fixed-setting-lookups) at compile time and compare both ARM builds under blocked CDC.
* [x] Verify [two interrupted ARM saves](docs/history/focus-storage.md#two-interrupted-saves-on-arm) at 284 boundaries across three arrival schedules per build.
* [x] Restart [USB and SPI during cold repair](docs/history/focus-storage.md#usb-and-spi-during-cold-repair) and verify both keyboard release orders.
* [x] Restart after [power cuts during cold repair](docs/history/focus-storage.md#power-cuts-during-cold-repair) for partial and complete primary images.
* [x] Check [interrupted export repair](docs/history/focus-storage.md#interrupted-export-repair) at every simulated repair boundary with the private backup.
* [x] Check [edits during cold repair](docs/history/focus-storage.md#edits-during-cold-repair) before and after publication with both release orders.
* [x] Reject single bit faults and every partial transition of the [redundant marker](docs/history/focus-storage.md#redundant-marker) in RAM.
* [x] Check [opening raw buffers on ARM](docs/history/focus-storage.md#opening-raw-buffers-on-arm) in reserved RAM and measure stack use.
* [x] Compare [released EEPROM timing](docs/history/focus-storage.md#released-eeprom-timing) with the shared Rust model in QEMU across 256 schedules.
* [x] Trace [stock yield during EEPROM updates](docs/history/focus-storage.md#stock-yield-during-eeprom-updates) with simulated busy delays and callback waits.
* [x] Compare [BLE metadata deadlines](docs/history/focus-storage.md#ble-metadata-deadlines) and pending Focus saves across 128 stock timer schedules.
* [x] Check [cooperative metadata waits](docs/history/focus-storage.md#cooperative-metadata-waits) across 68 pending requests, USB reset and both explicit flush paths.
* [x] Compare [peer record saves](docs/history/focus-storage.md#peer-record-saves) against 820 stock calls and 68 blocked callback cases.
* [x] Trace [channel changes before metadata expiry](docs/history/focus-storage.md#channel-changes-before-metadata-expiry) across 480 synthetic cases.
* [x] Compare [shorter cached device names](docs/history/focus-storage.md#shorter-cached-device-names) across 1,089 pairs of bounded lengths and a simulated disconnect.
* [x] Verify [interrupted channel and record saves](docs/history/focus-storage.md#interrupted-channel-and-record-saves) through 560 restarts with blocked CDC.
* [x] Check [macro prefix uploads](docs/history/focus-storage.md#macro-prefix-uploads) with stock and Rust across 2,303 saved tables.
* [x] Check [custom keymap prefix uploads](docs/history/focus-storage.md#custom-keymap-prefix-uploads) across all 800 positions and cold readbacks.
* [x] Compare [keymap role conversion](docs/history/focus-storage.md#keymap-role-conversion) on ARM for 32 Superkey tables across 25,600 positions.
* [x] Compare [live role replacements](docs/history/focus-storage.md#live-role-replacements) through both Focus handlers on ARM.
* [x] Compare [cold role readback](docs/history/focus-storage.md#cold-role-readback) with stale numeric aliases across 192 ARM rebuilds.
* [x] Check [interrupted role publication](docs/history/focus-storage.md#interrupted-role-publication) at 280 cuts with both sockets active.
* [x] Match [combo uploads](docs/history/focus-storage.md#combo-uploads) at all 289 lengths and 22 timing boundaries with strict cold validation.
* [x] Compare [combo startup](docs/history/focus-storage.md#combo-startup) with the release across all 256 versions and 4,096 configurations.
* [x] Check [Auto Shift and Caps Word](docs/history/focus-storage.md#auto-shift-and-caps-word) across 1,558 live edits and 1,024 paired starts.
* [x] Compare [color prefixes and half payloads](docs/history/focus-storage.md#colour-prefixes-and-half-payloads) across 906 uploads and 35,648 captured packets.
* [x] Check [interrupted lighting publication](docs/history/focus-storage.md#interrupted-lighting-publication) at 840 cuts and both socket assignments.
* [x] Match [idle timer uploads](docs/history/focus-storage.md#idle-timer-uploads) across 2,052 edits and preserve padding through cold starts.
* [x] Profile [combo normalisation](docs/history/focus-timing.md#combo-upload-normalisation) and restore the populated upload peaks across 178 ARM cases.
* [x] Check [default layer headers](docs/history/focus-storage.md#default-layer-header) across 6,144 edits, 30 mode switches, two unsafe transitions and 280 cuts.
* [x] Measure [combo prefix timing](docs/history/focus-timing.md#combo-prefix-timing) for every length in both CDC schedules.
* [x] Compare [factory layouts and transparent layers](docs/history/focus-storage.md#factory-layouts-and-transparent-layers) for 10,240 stacks and 222 double edits.
* [x] Compare [live layer mode switches](docs/history/focus-storage.md#factory-layouts-and-transparent-layers) across 8,184 changes with the original source cache.
* [x] Compare both release allocators and [196,608 header cases](docs/history/focus-storage.md#release-header-sealing) in QEMU. Keep strict rejection for 920 unavailable layer requests.
* [x] Match [624 storage replies](docs/history/focus-storage.md#serial-storage-replies) using stock serial formatting and all accepted headers.
* [x] Compare [1,034 decimal edits and 3,102 readbacks](docs/history/focus-storage.md#decimal-header-writes) through the original integer parser in both layer modes.
* [x] Match [40 serial table uploads and 80 readbacks](docs/history/focus-storage.md#serial-table-transfers) across exact packet boundaries and Rust restores.
* [x] Run the release guest with the compact Focus window and compare streamed table checks with the full reply build.
* [x] Compare [six table uploads in 12 orders](docs/history/focus-storage.md#combined-serial-save) with release commit counts and 72 complete buffers.
* [x] Drive [stock commit and polling](docs/history/focus-storage.md#combined-serial-save) from 72 serial uploads including late polling, clock wrap and 12 delayed saves.
* [x] Match [144 repeated uploads](docs/history/focus-storage.md#identical-uploads-and-temporary-writes) including temporary alias writes. Keep unchanged snapshots free of Rust erase requests.
* [x] Verify [49,224 journal boundaries](docs/history/focus-storage.md#publication-against-release-pages) against complete release buffers and no submissions on 12 unchanged retries.
* [x] Replay [280 complete USB retries](docs/history/focus-storage.md#complete-usb-retry-during-publication) while a prior save is pending across bus reset or simulated VBUS loss.
* [x] Check [280 callbacks at 499 ms and 560 timeouts](docs/history/focus-storage.md#retry-at-the-callback-deadline) with partial and complete effects. Keep simulated reboot blocked after timeout.
* [x] Check [280 superseding restores](docs/history/focus-storage.md#superseding-a-pending-profile) across all first save requests and both sides of the later publication marker.
* [x] Check [320 serial timing edits and 44 single decimal truncations](docs/history/focus-storage.md#timing-preferences-through-the-serial-parser) against the pinned release.
* [x] Require [serial read and write coverage](docs/history/focus-storage.md#serial-backup-coverage) for all 43 backup settings and check 400 further preference edits.
* [x] Run the [stock outer command loop](docs/history/focus-storage.md#serial-storage-replies) and compare complete Focus frames including terminators and input consumption.
* [x] Compare [7,512 queued pairs and 38 interrupted command names](docs/history/focus-storage.md#queued-and-interrupted-command-names). Preserve the Rust parser across partial input.
* [x] Verify [732 delayed queries, 2,196 interrupted queries and 852 interrupted table writes](docs/history/focus-storage.md#embassy-cdc-fragments) with both sockets polling.
* [x] Compare [160 decimal stalls](docs/history/focus-storage.md#decimal-input-pauses) in the release parser and Embassy CDC with an earlier save pending.
* [x] Check 256 additional split timing stalls and all 416 simulated stops before the remaining digits arrive.
* [x] Compare [complete serial profiles](docs/history/focus-storage.md#complete-serial-profiles) across 86 release edits and 172 USB save boundaries.
* [x] Compare [172 full retries and 172 suffix retries](docs/history/focus-storage.md#restart-after-acknowledgement) after acknowledged writes with both sockets active.
* [x] Check [665 combinations of acknowledged and saved commands](docs/history/focus-storage.md#resume-risk-in-an-export) per private restore from factory and over an identical profile.
* [x] Rehearse [split timing arguments](docs/history/focus-storage.md#split-timing-setters-and-reset-during-remapping) automatically for affected exports and compare the full saved images.
* [x] Compare [160 stalled table writes](docs/history/focus-storage.md#pauses-inside-table-values) and 160 early stops with an earlier edit pending.
* [x] Compare the short retry and full table repair for all 48 shifted macro and keymap edits.
* [x] Check [256 boundary delays and 512 dual socket runs](docs/history/focus-storage.md#cdc-packet-boundary-pauses) with a queued CRC reply and blocked CDC IN.
* [x] Rehearse [Bazecor wireless templates](docs/history/focus-storage.md#bazecor-wireless-template) with preserved table tails over factory and prior settings.
* [x] Check the [pinned public template](docs/history/focus-storage.md#public-template-in-qemu-and-embassy) through 60 original firmware edits, 172 readbacks and 124 CDC restarts.
* [x] Verify [wired lighting and HID actions](docs/history/focus-storage.md#restored-template-on-both-halves) after loading the public template on both socket assignments.
* [x] Match [numeric LED modes](docs/lighting-stock.md#numeric-mode-narrowing) across all 65,536 inputs and verify that the final mode selection preserves the save deadline.
* [x] Verify [volatile modes during all 70 storage requests](docs/history/focus-storage.md#lighting-modes-during-pending-writes) with three USB disruptions.
* [x] Measure [mode changes during queued saves](docs/history/focus-storage.md#mode-changes-during-queued-saves) on both ARM builds with split and combined SPI service.
* [x] Check [volatile mode recovery](docs/history/focus-storage.md#volatile-modes-during-arm-repair) through 6,060 simulated ARM interruptions per build.
* [x] Check [partial template bindings](docs/history/focus-storage.md#bindings-in-partial-templates) across two prior profiles and both socket assignments after restart.
* [x] Compare [shortened macro playback](docs/history/focus-storage.md#playback-after-shortening-a-macro-table) over 14,640 release and Rust cases. Reject missing bindings in Rust.
* [x] Check [interrupted macro replacement](docs/history/focus-storage.md#macro-replacement-during-blocked-saves) with both SPI sockets polling and stalled CDC and HID writes.
* [x] Install [accepted macro edits before acknowledgement](docs/history/focus-storage.md#macro-installation-before-acknowledgement) and verify cancellation, physical holds, invalid edits and USB reset.
* [x] Check [layer restoration](docs/history/focus-storage.md#layer-restoration-while-cdc-is-stalled) on both wired hands during macro cancellation with stalled CDC and HID.
* [x] Verify [OneShots and held triggers](docs/history/focus-storage.md#oneshots-and-held-triggers-during-replacement) during replacement and require a fresh physical press.
* [x] Verify [mixed HID recovery](docs/history/focus-storage.md#other-hid-outputs-during-replacement) and [178 timing cases](docs/history/focus-timing.md#macro-cancellation-and-early-installation) with early macro installation.
* [x] Detect [mixed macro bindings during restore](docs/history/focus-storage.md#mixed-macro-bindings-during-restore) across nested calls, gestures and combos. Check both upload orders through 1,400 interruptions and both starting programs across 18 public template stops.
* [x] Check [completed suffix retries](docs/history/focus-storage.md#completed-suffix-retries) across 990 public template schedules. Confirm the macro readback exposes all 396 mixed outcomes missed by layout CRC and keymap readback.
* [x] Compare [Superkey actions after a suffix retry](docs/history/focus-storage.md#superkey-actions-after-a-suffix-retry) including flagged aliases and both binding orders. Verify the public left thumb tap and hold after losing the first command.
* [x] Verify [full replay after a failed resume](docs/history/focus-storage.md#full-replay-after-a-failed-resume) repairs all 1,496 saved image differences across the three distinct starting profile and restore combinations.
* [x] Compare all 43 settings [during stalled saves](docs/history/focus-storage.md#live-readback-during-a-stalled-save), at timeout and after cold start. Verify 280 interruptions across timer wrap and reversed command order.
* [x] Measure [damage after verification](docs/history/focus-storage.md#damage-after-verification) across all 65,536 individual bit changes. Confirm a changed key can survive staging repair and both cold starts.
* [x] Test [independent integrity records](docs/history/focus-storage.md#independent-integrity-records) in RAM across three successive saves, 14,709 repair cuts, single bit changes and incomplete records.
* [x] Simulate [retirement with a missing staged reference](docs/history/focus-storage.md#retirement-with-a-missing-staged-reference) for 255 partial records. Require identical independently verified bytes and a valid marker.
* [x] Compare [publication marker loss](docs/history/focus-storage.md#losing-the-publication-marker) with one and two decision words. Confirm both rollback after total loss and blocked startup during disagreement.
* [x] Compare [accepting either published word](docs/history/focus-storage.md#accepting-either-published-word) and expose rollback with stale identical copies. Keep the retirement shortcut out of both decision rules.
* [x] Compare [cached restore retries](docs/history/focus-storage.md#cached-restore-retries) against uncached full replay. Verify 60 public USB cases and check the active layout after interrupted keymap uploads.
* [x] Compare [serial callbacks after a timeout](docs/history/bazecor-focus.md#serial-callbacks-after-a-timeout) across all 43 setters with a late acknowledgement or USB reset and a fresh client.
* [x] Exercise [overlapping replies](docs/history/bazecor-focus.md#overlapping-replies) across 172 simulated backup and battery query pairs. Test the verifier with a plausible scalar and six truncated tables.
* [x] Add [offline export comparison](docs/history/focus-storage.md#comparing-independent-exports) with private diagnostics. Cover changed, missing and reordered settings plus stock timing truncation.
* [x] Verify [export comparison](docs/history/focus-storage.md#comparing-independent-exports) checks both modelled stock starts and distinguishes the last stable timing and fade values from repaired values.
* [x] Exercise [partial help responses](docs/history/bazecor-focus.md#partial-help-responses) at all 1,346 incomplete prefixes and 21 USB packet boundaries. Distinguish parser reuse from stale firmware replies.
* [x] Test [partial numeric replies](docs/history/bazecor-focus.md#partial-numeric-replies) across all 264 packet boundaries with delayed completion and reset. Check exact responses and unchanged storage.
* [x] Compare [independent reads after overlap](docs/history/bazecor-focus.md#independent-reads-after-overlap) across 688 USB reply pairs and 172 synthetic export substitutions. Identify all 116 changed but valid exports.
* [x] Trace [Bazecor import validation](docs/history/bazecor-focus.md#what-bazecor-checks-before-restore) with 21 mocked TypeScript cases and seven simulated cold starts. Require complete Superkey exports and verify supplied numeric settings during recovery checks.
* [x] Compare [malformed table restores](docs/history/focus-storage.md#malformed-table-restores-in-qemu) across 148 QEMU trials, including 42 consumed mode commands, silent lighting timeouts and 94 different saved images.
* [x] Check [delayed mode commands](docs/history/focus-storage.md#a-following-request-at-the-client-timeout) around the Bazecor timeout. Stock consumed all 42 follow ups and Rust kept them separate.
* [x] Compare [readback during stalled setters](docs/history/focus-storage.md#readback-while-a-setter-is-waiting). All 16 stock reads were consumed and eight later CRC checks matched despite changed storage.
* [x] Check [numeric separators and export padding](docs/history/focus-storage.md#numeric-separators-and-export-padding) across 120 mock serial writes and 80 QEMU trials. Check the legacy palette token count before trimming.
* [x] Connect the [asynchronous storage volume](docs/history/focus-storage.md#asynchronous-storage-volume) to disposable NOR pages. Verify all 4,102 interrupted page and word changes, two saves during USB traffic and both ARM stack traces.
* [x] Verify [complete exports and templates](docs/history/focus-storage.md#export-verification-through-the-volume) through the asynchronous RAM volume with fresh cold mounts. [Hardware persistence](docs/history/focus-storage.md#persistence-acceptance) remains blocked by storage allocation and recovery evidence.
* [x] Compare [stock pages and the journal](docs/history/focus-storage.md#stock-pages-versus-the-journal) in QEMU for both candidate bootloader addresses, direct writes, interrupted saves and rollback visibility.
* [x] Select the [asynchronous two page volume](docs/history/focus-storage.md#asynchronous-storage-volume) for wired replay, release comparison and export checks. Verify header ordering, all 2,050 interruption points, a concurrent edit and both ARM stack traces. Retain the journal for comparison only.
* [x] Verify a [first save without erase](docs/history/focus-storage.md#first-save-to-blank-stock-pages) with the private backup offline and public ARM fixtures. Check partial header detection against an independent profile fingerprint.
* [x] Implement the [read only settings diagnostic](docs/history/focus-storage.md#read-only-settings-page-diagnostic) and verify eight QEMU scenarios, bounded reads, failure reporting and the offline flasher preview.
* [x] Rehearse the [direct upgrade from the wired RC application](docs/neuron-flash.md#guarded-trial-and-stock-rollback) with the archived source image, fresh CRC preflight and interrupted stock rollback in QEMU.
* [x] Confirm [both settings pages blank on hardware](docs/physical-recovery.md#fourth-wired-rust-trial) on two boots, then restore and verify all 43 settings in RAM.
* [x] Verify an [explicit first save](docs/history/focus-storage.md#first-save-with-embassy-nvmc) with independent profile fingerprint, fresh blank check and all 43 cold replies in QEMU.
* [x] Rehearse the [private persistence upgrade and interrupted rollback](docs/neuron-flash.md#persistence-upgrade-in-qemu) from the archived fourth trial. Check stock recovery after each page erase and each programming chunk with blank and saved settings.
* [x] Implement the [guarded persistence installer](docs/neuron-flash.md#guarded-persistence-installer) with a private review pin bound by a committed digest of the digest and a fresh fourth trial CRC check. Rejection before erase and the production guard prefix passed with mock transports and the QEMU historical parser. The private rehearsal with interrupted stock recovery passed after the change.
* [x] In the [fifth wired trial](docs/physical-recovery.md#fifth-wired-rust-trial) the guarded persistence installer ran live, both halves typed, the profile restored, the first save wrote both pages and all 43 settings matched from flash after an unplugged power cycle.
* [x] Rehearse [Rust software entry and top left confirmation](docs/n2-reboot.md#key-confirmation-in-qemu) with both sockets in QEMU. Verify the request against historical N2 and preserve both settings pages.
* [x] Add [guarded directions from the installed persistence build](docs/neuron-flash.md#leaving-the-loader-after-software-entry): a CRC verified start with no flash writes and a reinstall of the same reviewed image. Rejection paths passed with mock transports and the production prefix replayed against historical N2 with both settings pages occupied.
* [x] [Top left key software entry and a verified start](docs/physical-recovery.md#top-left-key-entry-and-verified-start) passed on hardware. Both settings pages and all 43 settings survived entry and return without the internal button.
* [ ] Light the Neuron green status LED in normal operation to match stock. The [released image](IMPROVEMENTS.md#neuron-status-led) drives green on `P0.10` and red on `P0.09`, active low, on the V1.1 layout this unit's resets match. Confirm UICR NFCPINS selects GPIO before driving either pin.
* [x] Measure [paired SPI rearming during two page saves](docs/history/focus-storage.md#spi-rearming-during-two-page-saves) with blocked CDC and HID writes, matching control traffic and both ARM builds.
* [x] Compare [block and byte readback verification](docs/history/focus-storage.md#block-and-byte-readback-verification) on both QEMU builds with matched arrivals, blocked USB writes, corruption tests and header verification.
* [x] Profile [staggered SPI arrivals during readback](docs/history/focus-storage.md#staggered-spi-arrivals-during-readback) at all 129 verification reads, with both arrival orders, both USB writes blocked and a matched paired control on both ARM builds.
* [x] Check [wired lifecycle and wake](docs/spis.md#wired-lifecycle-and-wake) with both socket assignments, either hand alone, rapid taps, hotplug, suspend and host authorised remote wake. Keep the physical hold history across resuspension.
* [x] Audit [watchdog and clock handoff](docs/startup.md#watchdog-and-clock-handoff). Tagged watchdog service defaults to disabled. Inherited ownership and startup delays remain unknown.
* [x] Trace [watchdog start and reloads](docs/startup.md#watchdog-trace-in-qemu) from MBR reset through N2, S140 and RF to Rust main. Nine paths and two MPU controls passed. Keep watchdog service disabled for stopped entry. Verify installed state and channel ownership separately.
* [x] Investigate [bounded clock startup](docs/startup.md#bounded-clock-startup-in-qemu) in a temporary Embassy build. All 216 cases matched. Preserve active RC or crystal LFCLK, require HF crystal status and check RTC1 progress. Running watchdogs remain blocked.
* [x] Rehearse the [native trial candidate](docs/neuron-flash.md#native-trial-candidate) with independent core delays and a quiet failure loop. The 93,904 byte payload passed the 216 status cases, both rollback models and the private host tests. Keep the build separate from ordinary firmware.
* [ ] Confirm installed application erase limits, watchdog state, clock timing and button recovery with a failed application. Captured descriptors alone cannot establish these.
* [x] Trace [clock startup](docs/startup.md#clock-trace-in-qemu) from N2 through S140, RF and linked Embassy initialisation. All 81 replays matched. Resolve inherited LF source and fresh start event behaviour before relying on USB startup.
* [x] Revisit the deferred [lost grant stall](docs/stock-half.md#lost-grant-recovery). One startup BUSY response allows a scripted retry without an unsolicited grant on either socket. Verify the design choice on stock halves.
* [x] Prepare the [physical recovery rehearsal](docs/physical-recovery.md) and test the [guarded N2 reboot](docs/n2-reboot.md) offline. Leave the command disabled in ordinary builds.
* [x] Compare [the enclosure photos and Escape handling](docs/physical-recovery.md#identifying-the-wireless-enclosure) with the installed Bazecor 1.14.0 renderer. Keep physical recovery separate from the updater.
* [x] Observe [physical bootloader entry and return](docs/physical-recovery.md#observed-usb-cycle) on the same USB port with stock firmware intact. The owner confirmed normal operation afterwards. Replay the captured bootloader descriptors in the watcher test. Keep actual restoration unverified.
* [x] Compare [all 93 captured USB bytes](docs/n2-bootloader.md#captured-usb-descriptors-in-qemu) with historical N2 in QEMU. Both limits matched despite different erase ranges. Keep installed erase behaviour unverified.
* [x] Rehearse [application rollback in QEMU](docs/neuron-flash.md#application-rollback-in-qemu) using both limits, the pinned stock application and the Rust build. Both round trips and 240 interrupted transfers restored stock bytes. Keep the hardware guard in place.
* [x] Replay [Rust flasher bytes through the historical parser](docs/neuron-flash.md#historical-command-replay) at both limits. Check replies, 72 erase splits and the empty length fallback. Installed support remains open.
* [x] Exercise [start replies and USB shutdown](docs/n2-bootloader.md#start-acknowledgement-in-qemu) in 517 historical QEMU cases. Handoff can cancel a pending reply. Keep full reply checks and avoid automatic retries.
* [x] Add [automatic Linux USB detection](docs/neuron-flash.md#automatic-usb-check-after-a-lost-start-reply) for lost start replies. Test both profiles, partial replies, changed tty numbers and incomplete bindings in synthetic sysfs. Physical enumeration after a write remains unverified.
* [x] Require [CRC32 before start](docs/neuron-flash.md#crc32-before-start) for Rust and stock in both upload modes. Replay the historical parser at both limits, including 108 split frames and 40 boundary checks. Installed CRC comparisons passed. Live payload validation remains untested.
* [x] Compare [historical N2 code and synthetic MBR pointers by CRC32](docs/n2-bootloader.md#identifying-historical-code-by-crc32) in isolation. All 23 QEMU comparisons passed. Entry writes remain unresolved.
* [x] Restrict [CRC identification](docs/neuron-flash.md#crc-identification) to four known comparisons. Five QEMU sessions passed with unchanged snapshots and no erase, upload or start calls.
* [x] Run [live CRC identification](docs/physical-recovery.md#live-crc-identification) once with explicit approval. The historical N2 code and MBR pointer both matched `0x77000`. No host erase, upload or start. The owner confirmed normal keyboard operation after returning to stock. Keep write guards in place.
* [x] Implement [guarded trial and stock rollback](docs/neuron-flash.md#guarded-trial-and-stock-rollback) with fresh CRC comparisons on the upload connection. Rehearse intact and damaged images in QEMU. Check stale replies, changed connections and failure before erase in host tests. No live write attempted.
* [x] Run the [six live stock CRC comparisons](docs/physical-recovery.md#live-rf-and-application-crc-checks) over USB. Historical N2, the upper MBR pointer, preserved RF prefix and stock application matched. Restored all 43 settings after returning to stock and verified again independently.
* [x] Complete one [wired Rust application upload](docs/physical-recovery.md#first-wired-rust-trial). N2 acknowledged CRC and start. Embassy USB and Focus returned. All 43 settings restored in RAM and verified twice. Typing and Rust software reboot failed.
* [x] Restore stock 2.6.0 via [physical recovery](docs/physical-recovery.md#first-physical-stock-rollback). The loader accepted the application, CRC and start. All 43 settings matched after a power cycle. Both stock halves, layout and lighting worked.
* [x] Compare [cold SPI registration](docs/spis-timing.md#registration-after-the-first-hardware-trial) in QEMU. Both pin maps match. A missed first poll recovered. Stock asserts both resets and selects RC. The trial leaves resets as inputs and accepts an inherited crystal or RC clock.
* [x] Simulate [bounded internal RC selection and coordinated reset](docs/spis-timing.md#internal-rc-and-reset-experiment) with 144 additional QEMU cases. Both halves registered with available signals. Missing MISO and SCK still reproduced zero IDs.
* [ ] Verify exclusive clock ownership, RTC progress, reset routing and bounded recovery for a missing second SPI grant before moving the experiment into a hardware build.
* [x] Build the [second wired diagnostic image](docs/neuron-flash.md#second-wired-trial-with-spi-diagnostics) and guarded rollback preview. Verify read only SPI telemetry through host tests and 449 QEMU cases covering missed grants, signal loss, invalid slots, overflow and expiry.
* [x] Capture [hardware SPI diagnostics](docs/physical-recovery.md#second-wired-rust-trial) before restore. Both IRQ paths ran. Socket 1 completed short transactions and socket 2 reported zero bytes. Both IDs remained zero. Physical stock rollback and settings restoration passed.
* [x] Replay [the diagnostic failure](docs/spis-timing.md#replaying-the-second-trial) and trace [RTC1 prescaling and explicit RC selection](docs/startup.md#rtc1-and-internal-rc-after-the-second-trial) in QEMU. Both N2 and the stock application requested zero prescaling. Missing traffic persisted under forced RC when signal loss was injected.
* [x] Verify [live clock and transfer diagnostics](docs/spis-timing.md#live-clock-and-transfer-diagnostics) in 626 QEMU cases. The flasher compares two RTC1, LF clock, housekeeping and socket length samples against host time. No key contents are recorded.
* [x] Trace [RTC1 and LF clock use through handoff](docs/startup.md#rtc1-ownership-at-handoff) on nine historical routes. N2 restarts RTC1 through SWI0. The experimental takeover passed 135 QEMU cases.
* [x] Compare [the first Embassy alarm](docs/startup.md#first-embassy-alarm-with-inherited-rtc1-state) with inherited CC0 and fixed LFCLK in 34 QEMU cases. Clean and inherited starts both took 33 ticks.
* [x] Reproduce [USB diagnostics after SPI silence](docs/startup.md#usb-diagnostics-after-spi-silence). Only the frozen counter retained zero timeouts. All 38 alarm cases passed.
* [x] Prepare the [third wired trial](docs/neuron-flash.md#third-wired-trial-with-internal-rc) with PPI, radio and timer checks. Pin the new application and rehearse installation and rollback offline.
* [x] Complete the [third wired trial](docs/physical-recovery.md#third-wired-rust-trial). Both halves registered and typed. Restore the fresh backup to RAM and verify all 43 settings, layout, layers and lighting.
* [ ] Confirm registration on cold Rust startup and after reconnect. The RC trial resolved both unknown IDs on this boot. Investigate the USB stall after reboot acknowledgement independently. Do not repeat the failed candidate.
* [x] Rehearse [software entry](docs/n2-reboot.md#software-entry-in-qemu) without the Neuron button. Stock 2.6.0 requested both settings pages erased with top left approval and with absent halves. The guarded Rust request matched the final page and preserved settings in simulation. The separate 24 page candidate passed both rollback limits and 244 interruption cases. Live Rust entry remains untested.
* [x] Implement [software entry in the Rust flasher](docs/neuron-flash.md#software-bootloader-entry) for stock and Rust. QEMU replayed both stock readiness paths and the Rust guard states. Host tests covered malformed responses and synthetic USB transitions. Live Rust entry remains untested and needs separate approval.
* [x] Verify [live stock software entry](docs/physical-recovery.md#stock-software-entry-over-usb) and return on the original port. The Rust flasher observed N2 after the top left key prompt and stock returned after one USB power cycle. No loader command or upload.
* [x] [Restore the private Bazecor configuration](docs/recovery.md#live-settings-restore-on-19-december-2026) after stock software entry. All 35 numeric settings matched direct readback and the owner confirmed layout and lighting. No further power cycle or pairing test.
* [x] Add [Bazecor backup, restore and direct verification](docs/neuron-flash.md#settings-backup-and-restore) to the flasher. QEMU passed both command formats with 43 synthetic settings and the private 35 setting export. It rejected inconsistent backup reads and detected an ignored setter.
* [x] Test [live USB backup and verification](docs/recovery.md#live-usb-backup-and-verification) on stock. All 43 settings matched the new backup and all 35 matched the original export on separate serial connections. No settings changes or firmware upload.
* [x] Rehearse the [software reboot candidate and stock rollback](docs/neuron-flash.md#application-rollback-in-qemu) with the new 43 setting backup. Both modelled limits passed all 244 interruption cases in total. Live rollback after a failed upload remains unproven.
* [x] Test [Rust flasher restore and power cycle](docs/recovery.md#rust-flasher-restore-and-power-cycle) on stock. Verified temporary brightness changes, restored the original settings and confirmed all 43 values after USB reconnection. The original 35 setting export also matched.
* [x] Trace [historical entry and exit writes](docs/n2-bootloader.md#flash-during-entry-and-exit) in QEMU. Passed 12 MBR parameter controls, 198 paired N2 cases and both S140 exit paths. Installed contents and revision remain unknown.
* [x] Run the [offline trial rehearsal](docs/neuron-flash.md#offline-trial-rehearsal). Check the linked Reset handler in eight startup states, rollback after 268 simulated interruptions and private profile typing across both emulated halves.
* [x] Trace [interrupt masks from RF reset](docs/startup.md#interrupt-masks-from-rf-reset) in QEMU. All 672 Rust entries and 1,280 RF samples retained the incoming pair.
* [x] Replay [historical N2 through S140](docs/startup.md#historical-n2-through-s140) with both handoff paths and 32,768 forwarded interrupts. Check [recovery selection and programming bounds](docs/n2-bootloader.md#recovery-selection-in-qemu) and reject a trailing word outside the requested erase.
* [x] Check [Focus and Bazecor compatibility](docs/history/bazecor-focus.md) offline. Compare the legacy Rust API, all 89 help names, 43 passive settings and 35 private values after an emulated USB reset. Connect volatile keymaps, macros, combos, roles, shift settings and relative mouse reports to the keyboard.
* [x] Repeat the [ARM contention measurements](docs/spis-timing.md#focus-input-processing) with role handling and both sockets polled every eight positions. Verify both image layouts.
* [x] Audit the [remaining 18 stock commands](docs/history/bazecor-focus.md#coverage-and-remaining-work) against 2.6.0, Bazecor and dygma-focus. Check unsealed storage, binary write rejection, inactive updater queries, protected reset pins and interval delivery to both simulated sockets. Record 77 advertised names and 12 omissions.
* [x] Measure [large CDC table transfers](docs/history/focus-timing.md) with both sockets active. Replay 34 cases, bound numeric formatting per packet and verify complete readbacks, malformed writes, resets and blocked endpoints.
* [x] Measure [dense typing and macro playback](docs/history/focus-timing.md#dense-typing-and-macro-playback) with both sockets active during color map and Superkey transfers. Check exact HID reports and macro replacement separately on the host.
* [x] [Service both sockets after housekeeping](docs/history/focus-timing.md#servicing-both-sockets-before-usb) before USB. Verify deferred dispatch, executor wakes, CDC progress and arrivals just after the new poll.
* [x] [Service arrivals during housekeeping scans](docs/history/focus-timing.md#arrivals-during-housekeeping-scans) and check both socket orders, simultaneous completions, queued keys and USB progress.
* [x] Measure [Superkey holds and cross hand combos](docs/history/focus-timing.md#active-superkeys-and-combos) during large color and macro transfers. Verify timed decision reports and both socket orders.
* [x] Trace [Bazecor lighting and raw HID](docs/history/bazecor-focus.md#lighting-and-layer-lens) through the tagged sources and published images. Check synthetic USB notifications and half packet layouts.
* [x] Implement [asynchronous wired lighting](docs/lighting-stock.md#asynchronous-wired-delivery), reconnect and retry handling. Test the palette length discrepancy, layer selection, brightness and stock mode behaviour offline.
* [x] Profile the [increased rearm delay](docs/history/focus-timing.md#paired-lighting-reads) and add paired lighting reads during CDC traffic to the ARM replay. Separate Focus line completion and verify retries, blocked CDC and both socket orders offline.
* [x] Generate [automatic Layer Lens notifications](docs/history/lighting-hid.md#rust-usb-delivery) from mapped keyboard actions and Focus layer edits. Verify gesture timing, blocked writes, wake, half timeouts and USB resets offline.
* [x] Implement [partial lighting edits and legacy aliases](docs/lighting-stock.md#partial-edits-and-legacy-aliases). Check all RGB prefix lengths, the published LED map, client restore order and complete delivery of palette and color map edits to both stock half models.
* [x] Match [next and previous effect selection](docs/lighting-stock.md#effect-selection) from all eleven modes. Verify Shift reversal on physical keys, Focus readback and mode packets on both socket assignments.
* [x] Profile [Layer Lens bursts](docs/history/focus-timing.md#layer-lens-bursts) during color map and macro transfers on both sockets. Compare rearming and full turns under HID stalls. Check staggered key input, queue overflow and exact color readback on the host.
* [x] Replay [staggered arrivals during Lens compaction](docs/history/focus-timing.md#staggered-arrivals-during-lens-compaction) with both sockets leading in turn. Compare three interrupt phases against the same traffic with queue space and verify acknowledgements, HID release order and CDC completion.
* [x] Optimise [Lens queue compaction](docs/history/focus-timing.md#in-place-lens-compaction). Check the final layer, hold releases, wake handling and ordering across wraps. Compare both delayed sockets at matched interrupt timings.
* [x] Profile [staggered key frames and lighting reads](docs/history/focus-timing.md#staggered-keys-and-lighting-reads) during color and macro transfers. Check both hands and socket assignments, blocked readback and queued lighting. Separate actual key frames from status polls.
* [x] Split [CDC uploads](docs/history/focus-timing.md#bounded-cdc-input) into 32 byte steps. Check reset, rejected binary input, readback and rearming on both sockets.
* [x] Profile [final Focus acknowledgements and color readback](docs/history/focus-timing.md#final-acknowledgements-and-colour-readback). Check both lighting streams across a blocked reply and USB reset. Compare matched lighting phases.
* [x] Benchmark [aligned color and macro copies and yielding before readback](docs/history/focus-timing.md#aligned-tables-and-the-readback-yield) separately and together. Verify atomic edits, reset and both socket orders.
* [x] Explain [Superkey cases 69 and 73](docs/history/focus-timing.md#matched-superkey-uploads) with both sockets active. Matched phase tests isolated the fresh CDC packet overlap. Keep the readback yield.
* [x] Compare the [mock CDC receive copy and Embassy nRF USB path](docs/history/cdc-receive.md). Verify OUT readiness, direct buffer use, rearming and both sockets during Superkey uploads.
* [x] Verify [staggered SPI completions during delayed USB OUT DMA](docs/history/cdc-receive.md#staggered-spi-arrivals-during-usb-dma). Both IRQ orders passed without cancelling a transfer. Socket rearming waited for completion.
* [x] Use [named HID keys](crates/hid-reports/src/key.rs) in the factory layouts with the shared `Layout` type and `Key(...)` constructor. All 160 Focus values and the ARM application hash matched the previous build.
* [x] Support `Trans` in factory layouts. Kaleidoscope `9b1fc45:src/kaleidoscope/layers.cpp` checks layers in reverse activation order and defaults to layer zero. Stock Defy 2.6.0 NUMPAD uses `Key_NoKey` for its blocked positions. All 160 factory codes remain unchanged.
* [x] Match factory layer actions to Kaleidoscope `9b1fc45:src/kaleidoscope/key_defs_keymaps.h`. Verify move, toggle and momentary codes, key release behaviour and all 160 factory positions. NUMPAD retains `MoveToLayer(Qwerty)` at index 155.
* [x] Unify keyboard and consumer keys using Kaleidoscope codes. All 160 factory positions match. Volume presses and releases still use consumer report 3.
* [x] Verify [LED toggle and pending effects](docs/lighting-stock.md#led-toggle), Focus edits while disabled, both socket assignments, USB resume and half reconnection offline.
* [x] Implement [stock idle limits, wake and side sleep](docs/lighting-stock.md#automatic-idle-lighting-and-side-sleep) in the USB bridge. Verify both socket assignments, manual disable, fresh and repeated handshakes, wraparound and cancellation. Physical side wake and wireless operation remain open.
* [x] Centralise Embassy dependencies and update the host tools and optional SHA-2 guard. Compare [image sizes](docs/memory.md#focus-candidate) and rerun the 93 socket and 178 Focus cases.
* [x] Compare [idle activity](docs/lighting-stock.md#idle-activity-during-key-processing) during combo handling, delayed key roles and injected macros against the stock plugin order. Check both socket assignments.
* [x] Verify [Superkey release timing](docs/lighting-stock.md#superkey-release-timing) and reduce [case 48](docs/spis-timing.md#staggered-case-48) from 6,117 to 5,363 guest instructions.
* [x] Compare [interrupted Superkeys and overlapping modifiers](docs/lighting-stock.md#interrupted-superkeys-and-overlapping-modifiers) against the stock timeline and verify the USB reports offline.
* [x] Compare [multiple pending Superkeys and paired input](docs/lighting-stock.md#multiple-pending-superkeys-and-paired-input). Restore rapid releases, use physical order for simultaneous first edges and verify both socket assignments.
* [x] Compare [mixed bursts, duplicate bindings and saturation](docs/lighting-stock.md#mixed-bursts-duplicate-bindings-and-saturation) with the stock Qukey queue and Superkey timeline across both socket assignments.
* [x] Measure [SPI rearming and HID report spacing](docs/spis-timing.md#mixed-superkey-interruptions) during mixed Superkey interruptions across both socket assignments. Reproduce both the immediate USB path and missed host polls.
* [x] Implement the [Qukey backlog and Superkey overflow](docs/lighting-stock.md#qukey-backlog-and-superkey-overflow), including the single pending event release bypass, queued layer lookup, holds and fast releases after failed insertion.
* [x] Trace the stock prior interval fallthrough and test the second flush with the old head mapping.
* [x] Compare [live remapping](docs/history/bazecor-focus.md#live-remapping) during held actions, pending Qukeys and Superkey gestures. Test both Bazecor save orders and cached layer selection.
* [x] Compare [explicit numeric Qukeys](docs/history/bazecor-focus.md#numeric-qukey-collisions) that share a code with a converted Superkey, including aliases, modifier flags and readback after a Superkey map change.
* [x] Compare [overlapping flagged Qukey taps](docs/history/bazecor-focus.md#overlapping-flagged-taps) and ordinary presses against the stock HID modifier mask in both release orders. Check duplicate usages and queued release restoration.
* [x] Compare [injected Superkey and macro taps](docs/history/bazecor-focus.md#injected-taps) during held flagged Qukeys against the stock HID mask and release handling.
* [x] Compare [macro down and up instructions](docs/history/bazecor-focus.md#macro-keyboard-reports), explicit reports and overlapping physical usages during held flagged Qukeys. Include Caps Word, waits, cancelled flags and the final runtime send.
* [x] Trace [absolute pointer actions and mixed macro reports](docs/history/bazecor-focus.md#mixed-macro-reports). Check the silent warp driver, mouse button overlap, consumer capacity and report order.
* [x] Compare [stock HID buffering](docs/history/bazecor-focus.md#macro-backpressure) and test mixed macro groups, physical release and reset while polling stalls.
* [x] Compare [nested macro triggers and OneShot interactions](docs/history/bazecor-focus.md#nested-macros-and-oneshot) with the pinned plugins and test both trigger paths.
* [x] Compare [injected layer actions](docs/history/bazecor-focus.md#injected-layer-actions) against the pinned layer handler, including explicit sends and held layer keys.
* [x] Compare [overlay gestures during macro playback](docs/history/lighting-hid.md#overlay-gestures-during-macro-playback) against stock, including nested waits, saturated Qukeys and USB delivery order.
* [x] Compare [saved Superkey overlays](docs/history/lighting-hid.md#saved-superkey-overlays), holds and repeats with the pinned action handler. Keep matching releases for delayed taps.
* [ ] Resolve the [remaining Focus gaps](docs/history/bazecor-focus.md#coverage-and-remaining-work) before declaring parity.
* [ ] **Stage 4 hardware acceptance** Complete the [physical trial record](docs/spis.md#hardware-acceptance-record) after stage 3 and explicit approval. Leave reset pins as inputs pending PCB verification. Confirm actual rearm slack, reset timing, retry, wake and releases.
* [ ] Before a device trial, keep the investigation USB only. Obtain [Dygma confirmation](docs/recovery.md#evidence-still-needed-from-dygma) of safe entry and exit without an upload, bootloader revision, supported erase ranges and PCB revision. No live bootloader test is authorised.
* [ ] Verify cold and warm startup, backup restoration and exact write and erase ranges before running a Rust image on hardware.
* [ ] Demonstrate USB typing, then RF, Bluetooth and configuration compatibility.
* [ ] Only after stage 6 passes on hardware, build the [shared configurator and device support](#shared-configurator-and-device-support). Use Bazecor as the visual reference and implement all Rune application logic independently in Rust. Support both split keyboards and wired keyboards with a single matrix. Require browser and desktop parity before retiring Focus.
* [ ] As part of that work, [refactor firmware by keyboard capability](#keyboard-capabilities). Build and test RF and Bluetooth independently and verify Rune follows each build.
* [ ] Require [live configuration and persistence](#live-configuration-and-persistence) through Rune on every supported keyboard after stage 6. Verify edits during typing and saved behaviour after power loss without reflashing.

The ARM application now connects both SPIS peripherals to composite USB. Physical timing and reset sequencing remain unverified. Five wired hardware trials are recorded in the [physical recovery notes](docs/physical-recovery.md).

## 1. Reproduce the half protocol on the host

1. Model one SPIS port in `dygma-protocol` from `Spi_slave/link/spi_link_def.h` and `spi_link_slave.c`. Start with the READY response. Model the response already queued when a transaction starts, send and receive requests, DATA, empty replies, busy states and errors. Bound transfers to four slots plus the two byte header.
2. In `defy-core`, bind ports to logical sides by device ID. Reproduce the handshake, 100 ms retry, configuration request, host status and 1 s SPI disconnect. Use a simulated clock. Keep transport selection separate from key handling.
3. Replay each side independently, swapped sockets, simultaneous presses, held modifiers, duplicate frames, bad lengths, CRC errors, queue saturation and reconnects. Release only the affected side on loss. Capture real traffic when available and label it separately from synthetic cases.

**Pass when** a scripted peer can connect, receive the expected replies, type and reconnect on either socket. Corrupt or stale input must leave the matrix unchanged. Check the actual declared key payload length against stock traffic before treating it as settled.

## 2. Prove the USB typing path

1. Map matrix positions to the tagged default layout. Test unmapped positions, modifiers, rollover, simultaneous keys, layer changes and release ordering. Keep state per physical key so changing layers cannot strand a held key.
2. Generate keyboard reports against the captured HID descriptor. Start with keyboard input and LED output, then add mouse, consumer, system and raw HID reports. Handle USB suspend, resume and an all released report on reconnect.
3. Add `embassy-usb` when wiring the composite CDC ACM and HID device. Match interface and endpoint layout, report IDs, polling interval and descriptor lengths. Generate the serial from the device. Keep Focus identification and recovery reachable even if a half is missing.

**Pass when** replaying stock style packets through the actual Rust path yields the expected HID bytes for both hands, including disconnect during a chord. Compare the descriptors with the checked in fixtures.

## 3. Establish safe startup and recovery

**First wired trial reached USB. Recovery acceptance remains open.** See the [trial record](docs/physical-recovery.md#first-wired-rust-trial). Read the [startup audit](docs/startup.md), [memory checks](docs/memory.md#repeat-the-offline-check) and [recovery checklist](docs/recovery.md#approval-and-rollback-checklist). The RF host calls Reset directly, so retain `set-sp` and preserve RF interrupt forwarding. The [offline trial rehearsal](docs/neuron-flash.md#offline-trial-rehearsal) measured 23 application pages for the base build, 24 with software reboot and 37 for stock. The final RF call preserves inherited interrupt masks. Software bootloader entry requests an EEPROM erase before USB detach. Bazecor defaults to an unsized erase. Its sized alternative ends at `0x72000` regardless of image size and could overlap two storage pages if the bootloader starts at `0x75000`.

* Obtain evidence matching the installed revision to a specific binary. Check its entry writes and response framing. Check reply framing on the installed revision. Treat a missing final acknowledgement as an uncertain start and check passive enumeration before recovery.
* Verify PCB revision, power, reset polarity, external clocks and the installed bootloader's writable range. Resolve the storage boundary discrepancy in the baseline. Audit Embassy initialisation for UICR writes. Leave voltage, reset, NFC and debug configuration untouched until verified.
* Trace boot from the MBR through S140 and the RF component to the application. Check the vector table, initial stack, interrupt forwarding, FPU, watchdog, clocks, PPI allocation and critical sections. Establish who owns each interrupt in USB, RF and BLE modes. The scaffold's single core critical section requires review before S140 runs.
* Verify a physical route back to the bootloader if the application cannot enumerate. Secure the exact stock Neuron release and a separate settings backup. Check the restore procedure and erase boundaries on spare hardware where possible. Keep another keyboard available. A release HEX omits device settings, bonds, bootloader and S140.
* Extend the Rust tool to inspect each ELF load address and size, including initialised RAM data stored in flash. Reject overlap, overflow, gaps outside the intended padding and all writes to reserved memory. Test with deliberate failures. Rebuild the stock package offline from its components and compare decoded bytes.
* Determine whether the installed updater supports application only writes. If it requires a combined image, preserve the verified RF component exactly and fill only the gap before the application with `0xFF`. Verify the actual erase range independently of the image range. Keep packaging and flashing separate.

**Pass when** the memory layout, rollback steps, candidate contents, validation method and intended write range are documented and reviewed. Obtain explicit approval for a device trial. Never use an erase or unlock to obtain a backup.

## 4. Run the wired path on the wireless Neuron

**First wired typing and restore passed. Reconnect and power loss checks remain open.** See the [pin map and validation notes](docs/spis.md) and [image measurements](docs/memory.md#focus-candidate). Complete stage 3 recovery checks before any hardware trial. At `ce00a1f` all 201 host tests, 93 QEMU socket scenarios and 130 Focus transfer cases passed. The [first hardware trial](docs/physical-recovery.md#first-wired-rust-trial) failed to identify either stock half. The [third trial](docs/physical-recovery.md#third-wired-rust-trial) passed with both stock halves, custom layout, layers and lights. Both half reset lines remain inputs and the watchdog is untouched.

1. Bring up the verified clock, watchdog and USB path first. Confirm safe reboot, host enumeration, Focus access and recovery with no halves attached.
2. Connect the shared code to two Embassy SPIS instances with bounded buffers. Measure response timing against stock transactions. Avoid blocking the USB task or starving the watchdog.
3. With stock halves, test each socket, both sockets together, hotplug, rapid typing, sleep and wake. Compare host reports with the stage 2 fixtures. Record the exact image hash and results.

**Pass when** both halves type reliably over USB and recover after disconnect or power loss without lost releases. Roll back if recovery, power, enumeration or input becomes unreliable.

## 5. Restore wireless operation

* For **RF to USB**, keep the existing RF binary. Wrap only the necessary function table entries in a small audited Rust ABI module. Verify struct layouts, callback lifetimes and interrupt priorities. Register clock, PPI and time callbacks, open both pipes and service polling. Preserve pairing and test both halves on RF, mixed SPI and RF, reconnect and transport changes.
* For a **Bluetooth host**, use a Rust binding compatible with the installed S140 version after verifying its ABI, memory and interrupt requirements. Reproduce mode selection, the SPI relay through a cabled half, advertising, pairing, reconnect, HID, battery and sleep. Preserve bonds. Switch between BLE and the RF gateway through reset as required by the vendor interface.

**Pass when** the same key sequences produce equivalent reports in every supported mode, with no stuck keys, loss of pairing or unexpected reset during repeated transitions.

## 6. Reach replacement parity

Continue the [2.6.0 Focus inventory](docs/history/bazecor-focus.md) and compare Kaleidoscope plugins against actual use. Prioritise saved keymaps, layers, key roles, macros, combos, LED state, battery and power management. Implement configuration reads first. Test the storage layout and CRC on disposable images before enabling writes. Keep Focus, Bazecor and the stock update path interoperable. Document any outstanding gaps.

Run a regression matrix across both sockets, single and paired halves, cable swaps, RF, BLE, host sleep, battery states and cold boots. Compare latency and reliability with stock. Verify settings and bonds survive upgrades and rollback. A working replacement requires these results and a repeatable restore procedure.

## After parity

Use the [improvements list](IMPROVEMENTS.md) in a later session for immediate lighting on momentary layer entry and release, and an asynchronous scheduling review across the firmware.

### Shared configurator and device support

Start only once the Defy works on hardware and passes [stage 6](#6-reach-replacement-parity). Keep Focus and Bazecor working throughout the Defy port.

Use Bazecor as the visual reference for navigation, screen organisation, keyboard visualisation and editor layouts. Implement all application logic independently in Rust, including state management, validation, configuration and device communication.

1. **Prove browser access first.** Started on 20 December 2026 in [`apps/configurator`](apps/configurator/README.md). Chrome on Linux opened the DEFY vendor HID collection, usage page `0xFF00`, over WebHID and received live Layer Lens layer changes from the installed persistence build. The Web Serial loader check and other browsers and operating systems remain untested. Build a small Rune Rust GUI for hosted WebAssembly and native desktop. Test direct device discovery, permission grants, reads, writes and reconnects from the browser without a local helper. Evaluate WebHID and WebUSB with a separate configuration interface. Record results by browser and operating system before choosing a transport.
2. **Replace the Focus serial API.** Define a versioned protocol with framed messages, request IDs and device events. Allow independent requests to complete out of order. Order conflicting writes and bound queues and work per poll. Test a settings transfer alongside battery queries, live layer events and typing. Check timeouts, backpressure and reconnects for stale replies, partial edits and lost releases.
3. **Match Bazecor features.** Inventory user workflows against a recorded Bazecor version. Include layouts, layers, Superkeys, macros, combos, lighting, Layer Lens, power, backups, restore and firmware updates. Share the UI, configuration model and protocol client across targets. Isolate platform access so other runtimes can be added. Retire Focus only after both targets pass the same workflow, migration and recovery checks.
4. **Make new devices easy to add.** Provide a minimal Rust example for a non-split wired keyboard with one matrix and a USB connection. Keep matrix scanning, storage and startup in the board adapter. Document how to add a board using existing features without changing shared key processing or the editors. Use the same approach for the ZSA Voyager, community boards such as the Corne and other keyboards and peripherals. Keep shared crates vendor neutral: Dygma specific code carries the `dygma-` prefix, and split boards join their halves through a neutral split matrix with a per board link. Place each keyboard in `keyboards/<vendor>/<model>/` with one thin crate per firmware binary and a `keyboard.toml` manifest in our own schema. The manifest describes the matrix, split topology, key positions, named standard shapes, custom thumb outlines with rotation and flipping, mirrored halves, LED map, USB identity and capabilities. It drives code generation and the Configurator rendering. Use Bazecor only as a measurement reference for the Defy because it is GPL-3.0-only. Verify recovery for each board before hardware trials.

Progress on 20 December 2026: the [Configurator](apps/configurator/README.md) has the Bazecor screens over the HID protocol with layouts, layers, macros, Superkeys, combos, settings and LED effect selection, plus backup and restore, all tested against a simulated keyboard that runs the firmware settings model. The browser build ran in Chrome with the simulated keyboard. The Defy is drawn from its [manifest](docs/keyboards.md) through the `keyboards` registry, and `cargo xtask firmware` builds what a manifest declares. The desktop transport read every setting from the installed firmware. Still open: edits, saves and restores on hardware, WebHID against the keyboard, firmware update from the app, per key colors, the Voyager and the simulated wired board. Later that day the desktop build ran in a real window driven through Rune's inspect socket, connected to the installed firmware and made and reverted one live key edit, confirmed by independent backups; Save from the app on hardware is still open. The firmware's `Describe` identity, matrix size and USB IDs now come from the `keyboards` registry with an unchanged image. The manifest gained named key outlines and the Configurator was restyled after Bazecor 1.14.0 with measured Defy geometry, checked by snapshots and in a real window on the simulated keyboard. Later that day the factory layers, palette, LED indexes and color maps moved into `keyboard.toml` for the firmware build and the Configurator, a Live tab shows held keys and the active layer through a new `Keys` event, and a GitHub Pages workflow was added but cannot run while the repository is private on the free plan. The build with manifest defaults and `WatchKeys` is installed through the guarded upgrade with settings intact, the Live tab opened against it, and Pages serves the browser Configurator. Save from the desktop app was confirmed on hardware, the Layout Editor paints LED colors, and the Firmware Update page installed an image on the keyboard through the shared `neuron-loader` script. The Layout Editor now has keys and colors in one view with drawn underglow, a color picker with a white level for RGBW boards, and drag to swap keys.

**Pass when** the hosted browser and desktop apps both complete the Bazecor workflow checklist on the Defy without Focus. Demonstrate concurrent requests and live events during a save without disrupting typing. Configure the Voyager and a simulated wired keyboard with a single matrix through the same client. Add the simulated board using only a device description and board adapter. Verify shared key behaviour across all three keyboards and confirm unsupported features cannot be written.

#### One view Configurator

The owner asked on 20 December 2026 for a less fragmented app: one key centred view, generic names and, eventually, no sidebar. The pages split by firmware plugin (Superkeys, macros, combos, Live) fold into the keyboard view, where everything about a key is edited on that key. No step here changes the firmware, the protocol or the settings record. Merging the two gesture engines and per key timing are [later improvements](IMPROVEMENTS.md#one-tap-hold-engine-and-per-key-timing).

Names. The merged key type is a **multi-action key**: one tap action and up to four more (hold, tap then hold, double tap, double tap then hold). A key with only tap and hold is shown as **tap-hold**, whether it is stored as a dual function key code or as a Superkey. The interface says controller, not Neuron, and keeps board words in the manifest. Stored names such as `qukeys.*` stay until the engines merge.

1. **Rename.** Done on 20 December 2026 for the interface text; element keys and type names follow as each page is replaced. Replace Superkey, dual function and Qukey wording in the interface, the picker tabs, Settings groups and the documents with multi-action and tap-hold. Group Settings by what the owner wants to change (typing and tap-hold timing, pointer, lighting, power, wireless) instead of by plugin. **Pass when** no branded gesture name is left in the interface and the tests find controls by the new keys.
2. **Actions on the key.** Done on 20 December 2026 on the simulated keyboard; the picker's multi-action tab went with the page, so a combo can no longer be given a multi-action key. Selecting a key in the keyboard view shows its actions beside the picker: tap first, then the four optional ones. Filling in hold on a plain key makes it tap-hold, stored as a dual function code when hold is a modifier or layer and as a Superkey otherwise, allocating or freeing the table entry without the owner seeing a number. The Superkeys page goes. **Pass when** every Superkey and dual function workflow of the old pages is covered from the selected key on the simulated keyboard, an entry shared by several keys is still editable, and the table bytes match what the old editor wrote for the same result.
3. **Macros on the key.** Done on 20 December 2026 on the simulated keyboard. The picker's Macros tab makes a macro for the selected key or opens the one it runs, and the macro editor then takes the panel under the keyboard, with the timeline, record, clone, delete and new there and Back to keyboard to return. Macros stay a numbered table underneath, since several keys may run one. The Macro page is gone. **Pass when** the old macro tests pass from the keyboard view.
4. **Combos on the keyboard.** Done on 20 December 2026 on the simulated keyboard. A Combos tab lists the combos of the shown layer; choosing one highlights its keys, clicking keys adds or removes them and its action uses the same picker. The Combo page goes. **Pass when** the old combo tests pass from the keyboard view.
5. **Live in the view.** Done on 20 December 2026 on the simulated keyboard, where held keys can no longer be clicked on, only driven by tests. The keyboard view always follows the keyboard: held keys light and a marker shows the active layer, with a switch to make the shown layer follow it. The Live page goes. `WatchKeys` is on while the view is open. **Pass when** the Live tests pass in the keyboard view and editing a key while another is held changes only the edited key.
6. **Drop the sidebar.** Done on 20 December 2026 in a simpler form: the header carries the mark, an icon button per view and the battery pills, and Keyboard Manager, Settings and Firmware Update stay whole views one click away instead of panels over the keyboard. What remains is the keyboard view, keyboard choice, Settings and firmware update. Move the last three to the header: a keyboard selector with the battery pills, and Settings and Update as panels over the view. **Pass when** every page of the old navigation is reachable in at most two clicks from the keyboard view on a 1360 by 900 window and in the browser build.

Do the steps in order and keep each one shippable: the old page stays until its replacement passes. Check each on the simulated keyboard, then by a read only session on the Defy; any write on hardware needs the owner's approval as before.

#### One tap-hold engine

The owner chose the full merge on 20 December 2026, without per key timing for now. Tap-hold (dual function) keys and multi-action keys become one gesture engine, `keyboard_engine::gestures`, replacing both paths in `roles`. This gives up stock gesture timing parity on purpose. Formats change in place.

The design: a key is bound to an entry of five actions (tap, hold, tap then hold, double tap, double tap then hold; the last is a third press held). Edges wait in one queue and leave it in the order typed, so a key pressed after an undecided one never overtakes it. One timing set applies to every key: hold time, double tap window, overlap share, minimum hold and prior typing interval.

1. **Engine alone.** Done on 20 December 2026: `gestures.rs` with 16 host tests and a pull interface that looks a key up when its press reaches the front, not wired in, firmware image unchanged.
2. **Wire it in.** Done on 20 December 2026. `Keyboard::feed` passes each scan's edges to `Gestures` and `drain` turns every settled `Out` into an ordinary pass of `process`, so a hold, a tap and the keys typed behind them reach the host in the order typed. A scan with nothing waiting and no gesture key pressed skips the queue. Host tests through `Keyboard` cover taps and holds, a key read from the layer a hold just switched to, a chord, a rollover, a late tap typed with the modifiers held at its press, a one shot modifier as a tap action, idle wake at the decision and reconnect; USB tests cover Lens keys as actions and a macro as a hold action.
3. **Retire the old paths.** Done on 20 December 2026: `roles`, since renamed `entries`, is now only the key code lookup (`Entries::entry`), with its aliases and conversion kept because the packed tap-hold code stays. Removed: `keyboard/burst.rs`, `roles/timeline.rs`, the paired scan hook, and 49 tests that pinned stock gesture timing (the Superkey and Qukey cases in `tests/usb/lighting.rs`, `overlap.rs`, `qukeys.rs`, `remap.rs`, `injected.rs`, `macro_overlay.rs` and `sockets/lighting_wired`). The application fell from 83,896 to 72,696 bytes. The `rearm` chord spans were measured again in the guest because the scan path is shorter. 
4. **Settings.** Done on 20 December 2026. Five scalars, `taphold.hold` (236), `taphold.tapWindow` (144), `taphold.overlap` (80), `taphold.minimumHold` (50) and `taphold.priorInterval` (75), replace the nine `qukeys.*` and `superkeys.*` ones, so the model has 31 scalars. The scalars moved from record section 7 to section 11: they are stored by position, so a record from before would have been read into the wrong settings, and now its scalars are skipped and take their defaults instead. `cargo run -p neuron-inspect --example convert-record -- <old> <new>` converts such a record by name, taking the hold time from `superkeys.holdstart` and the window from `superkeys.timeout`; delete it after step 5. The Configurator shows one Tap-hold card. The application is 72,280 bytes.
5. **Install.** Done on 20 December 2026: backup, guarded upgrade from the third HID build (CRC32 `a14167c5`) to this one (84,144 bytes with the trial features, CRC32 `53dba730`) after its rehearsal, restore of the converted record with auto shift off, Save, and a backup that matched byte for byte, see [the record](docs/neuron-flash.md#guarded-hid-upgrade). Open: an unplugged power cycle and the owner's typing trial.

#### Keyboard capabilities

Refactor the firmware so each board selects its features at build time. Separate matrix input and shared key processing from split links, RF communication between halves and the controller, Bluetooth host connections, battery monitoring and lighting. Select each independently where hardware permits. Check dependencies at build time. Use optional Rust dependencies and compile only the modules selected by the board. Omit unused drivers, tasks, command handlers, settings and buffers entirely. A USB keyboard with one matrix must build without split or wireless dependencies and reserve no flash or RAM for those features.

Derive a versioned device description from the selected features and their registered handlers. Include the physical layout, controls, supported operations, events and limits such as layer count and macro capacity. Report the current connection mode separately. A Defy connected by cable still supports wireless modes.

On every connection, both Rune clients read this description before loading settings. Use it to render the keyboard, select editors and key actions, subscribe to events and validate edits and restores. Ignore unknown capabilities and avoid requests for absent features. Firmware must independently reject unsupported requests and values outside its limits before changing state.

**Pass when** simulated builds with neither radio feature, RF alone, Bluetooth alone and both advertise exactly what they implement. Check the dependency tree, linker map and packaged image for each build. Verify excluded features contribute no code, data, reserved flash or RAM. Switch Rune from the Defy to the wired board and verify both clients drop wireless controls and send no wireless requests. Check that an incompatible backup and a direct unsupported write leave settings unchanged.

#### Live configuration and persistence

Every keyboard, including the minimal wired board, must support live editing and persistent saves through both browser and desktop Rune. Keep this functionality in every firmware build. Apply validated changes to keymaps, layers and all other supported settings immediately while typing, without rebuilding, reflashing or restarting the keyboard. Preserve releases for keys held across an edit.

Use a shared configuration protocol and a nonvolatile storage adapter for each board. Keep saves asynchronous and bound work per poll. Show when edits are active, pending save, saved or failed. Confirm a save only after verifying the data in device storage. Recover a complete configuration after an interrupted save.

**Pass when** each keyboard passes the same tests through both clients. Remap a key while typing, check the next press and verify every supported editor by live readback. Save, close Rune and power cycle the keyboard. Verify the new behaviour before reconnecting Rune, then read the settings back in a fresh session. Interrupt saves and confirm that the keyboard loads either the previous or the new complete configuration. Check that the firmware image stays unchanged throughout.

## To do

The owner's list on 20 December 2026. The Voyager comes first.

**ZSA Voyager** (details in [the notes](#zsa-voyager) and [measurements](docs/voyager.md))

- [x] Clone the vendor sources and measure the layout and factory layers.
- [x] Manifest with layout and factory layers; key names for tap-hold and modified keys; a virtual Voyager in the Configurator.
- [x] The owner's unit is the wired model: 3297:1977, read from sysfs.
- [x] The loader reports 3297:0791, the STM32 variant, with 124 writable pages of 2 KiB from `0x08002000`: 256 KiB of flash with the loader in the first 8 KiB. The reset button enters it, which is the recovery route's first half.
- [x] The engine and settings take the board from the build (`KEYBOARD=<vendor>/<model>`, see [keyboards](docs/keyboards.md#building-for-a-board)): rows, columns, factory codes, palette and color maps. The Voyager uses 52 colour entries per layer.
- [ ] Keys the factory layers need: lighting brightness, plain color mode, layer color toggle and a loader key; then check Caps Word.
- [x] `keyboards/zsa/voyager/stm32f303` (package `zsa-voyager`) on `embassy-stm32`: clocks, USB as 3297:1977, `Platform`, the left GPIO matrix, the MCP23018 right half with unplug handling and a 5 ms debounce, and a tested mapping from the vendor's wiring to the logical matrix. It builds (67,024 bytes at `0x08002000`) and is host tested only.
- [x] RAM: the image now fits 32 KiB plus 8 KiB of core coupled memory with about 6 KiB of stack to spare by calculation, see [the notes](docs/voyager.md#firmware-crate).
- [x] IS31FL3731 drivers for 52 RGB LEDs and four layer indicators, with per key colours from the layer maps. Verified on simulated buses.
- [x] Settings store on STM32 flash: two 8 KiB slots at `0x0801C000`, host tested with power cuts through a save. The Voyager loaded its saved settings after flashing.
- [ ] Loader entry from the firmware and a DfuSe flasher in Rust for the desktop and WebUSB for the browser, with the application at `0x08002000` and the vendor loader never written.
- [x] Recovery route: the reset button enters the vendor loader (observed). The owner does not want the current firmware backed up (20 December 2026); ZSA's configurator can build an image for the layout again if the vendor firmware is ever wanted back.
- [ ] First install with the owner's approval, then typing, layers, lighting, Save and a power cycle.
- [ ] Parity with the Defy, which the owner asked for on 20 December 2026. Done means each of these works on the Voyager from the Configurator: live edits of keys, multi-action keys, macros, combos and settings without reflashing; Save and a load after a power cycle; per key LED colors per layer with the palette, effects, brightness and idle off; the keyboard view with held keys and Follow; backup and restore; install from the Configurator on desktop and in the browser. Wireless and battery items do not apply.

**Defy**

- [ ] Owner: typing trial of tap-hold keys on the installed build and an unplugged power cycle.
- [ ] Owner at the keyboard: held keys and Follow in the keyboard view, an edit from the new view, color edits and a swap.
- [ ] Next install: carries the auto shift default and the renames; decide then whether to rename the remaining stored setting names.
- [ ] Install a different image from the browser.
- [ ] Review the stock parity items in [IMPROVEMENTS.md](IMPROVEMENTS.md) that the engine merge made obsolete.
- [ ] Remove the `convert-record` example once no old record is needed.
- [ ] RF through the vendor's radio binary, then the connection selector, then Bluetooth (below).
- [ ] Halves: the I2C updater first, then a key scanner port (below).

## Next: radio, halves and the Voyager

The owner asked on 20 December 2026 for RF and Bluetooth, then the halves, and for the ZSA Voyager to join the firmware and Configurator. The original surveys and later progress are summarised below.

### RF and Bluetooth on the Neuron

* **RF is a closed binary we already keep.** `rf_host_device.hex` (JayLabs, 23,760 bytes at `0x27000..0x2E000`) owns RADIO, TIMER3, SWI5 and three PPI channels and exposes a function table at `0x27200`. Its framing looks like Gazell on Enhanced ShockBurst (inferred from disassembly, no radio capture). Packets carry the same commands as the wired link behind a `0x5044` delimiter. Pairing is sent to the halves over the cable.
* **Offline testing.** `dygma-protocol::rf`, `usb-composite::rf` (feature `rf-replay`), `dygma-connection` and the QEMU connection guest cover parsing, the pair replay and the USB, RF and BLE selector offline. The device build calls nothing in the RF table.
* **Order.** (1) A Rust ABI for `rfhdev_init` and the `rfgw_*` table with the HF clock shared with USB and the PPI channels from `rf_resources`, run against the pinned blob in QEMU before hardware. (2) Wire the selector in and report the connection mode. (3) Bluetooth: choose between the installed S140 7.2.0 and a Rust stack, then HID over GATT, bonds and the relay through the cabled half.
* **Risks.** The RF gateway and an enabled SoftDevice are exclusive and switching needs a reset. Stock FDS bond pages at `0x72000..0x75000` coincide with our settings slot B, so stock bonds were probably overwritten and a Bluetooth port needs its own pages (inferred from two tables, not read from flash). Vendor source is GPL-3.0; the S140 terms forbid reverse engineering.

### The halves

* Each half is an RP2040 running the vendor's closed key scanner (`keyscanner.bin`, 220,928 bytes, application at `0x10006000` behind the half's own loader). Only fragments of its source are public. It scans the matrix, drives its LEDs, manages the battery and talks to a separate closed RF module.
* The [RP2040 wired lab build and I2C recovery rehearsal](docs/defy-halves.md#wired-lab-build) pass offline tests. The optional Neuron survey has a physical I2C reader. The writer and half drivers remain untested on hardware. The vendor updates halves from the stock Neuron over I2C.
* **Order.** First port the I2C updater so the stock image can be put back from our Neuron, and prove a recovery route (BOOTSEL). Then matrix, LEDs and the wired link against our Neuron model. Battery charging control and the RF module come last and need hardware; getting charging wrong is a safety risk.

### ZSA Voyager

* Sources are cloned under the ignored `official/`: `zsa-qmk_firmware` (branch `firmware25`, `677f1bb`, sparse), `zsa-qmk_modules` (`2e8d2aa`), `zsa-zapp` (`e0fbf2e`), `zsa-kontroll` (`e8020dc`), `zsa-wally` and `zsa-wally-cli`. Oryx and Keymapp are closed; their raw HID protocol is live control only and has no keymap read or write, because Oryx changes a layout by flashing new firmware.
* **Board.** STM32F303 (a GD32 variant exists; which the owner has is unknown), ZSA's Ignition loader in the first 8 KiB with the application at `0x08002000`, flashed over USB DFU (3297:0791). Left half on MCU pins; the right half is an MCP23018 expander at 0x20 on I2C through the TRRS cable. Two IS31FL3731 LED drivers (0x74, 0x77), 52 RGB LEDs, four status LEDs. USB 3297:1977. Matrix 12 by 7 for 52 keys.
* **Layout and defaults.** `keyboards/zsa/voyager/keyboard.json` gives key positions (all 1u, no thumb rotation recorded) and `keymaps/oryx/keymap.c` the three factory layers, which use mod-tap, layer-tap, two tap dances, Caps Word, layer lock and a loader key.
* **Needed.** An `embassy-stm32` board crate and `Platform`, a GPIO matrix with debounce, MCP23018 and IS31FL3731 drivers, settings on STM32 flash, loader entry (A8 and A9 capacitor sequence), a DfuSe flasher (WebUSB in the browser), an engine that no longer reads `DYGMA_DEFY` or sizes tables for 80 positions, key names for tap-hold and modified keys in the manifest, factory multi-action entries, and keys for Caps Word, layer lock and the loader.
* **Unknown.** Crystal frequency, physical flash size, STM32 or GD32, whether the owner's unit is the wired model, and thumb key angles.
