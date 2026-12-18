# Earlier offline handovers

These notes preserve the results and proposed next steps from earlier sessions. Some proposed tasks have since been completed. See [AGENTS.md](../AGENTS.md) for current instructions and [PLAN.md](../PLAN.md) for acceptance criteria.

## Storage, Focus and RF work

[Blocked CDC](focus-storage.md#queued-edit-after-blocked-cdc) passed two ARM builds with both save schedules, all 4,119 bytes, 48 USB disruptions, 18 core and 19 USB journal tests, RF regression and Clippy. Next profile turn 343 and check repeated brightness lookups. Stay offline.

[Split journal replay](focus-storage.md#spi-service-before-pending-journal-work) passed both ARM variants, full report comparisons, RF suites, trace tests and Clippy. Next verify every CDC byte and later edits during a blocked macro read on ARM. Stay offline.

[Direct decimal replies](focus-timing.md#direct-decimal-replies) improved 36 cases with 142 ties. Passed 661 standard and 378 tracking tests, private checks, both builds, Clippy and stock replay. Next compare servicing both sockets between USB and journal mutation. Stay offline.

[Macro snapshot trials](focus-storage.md#macro-snapshot-copy-experiments) kept the current copy after six ARM comparisons. All four alignment tests passed. Next compare direct decimal output over 178 Focus cases. Stay offline.

[Wired journal](focus-storage.md#wired-journal-under-usb-traffic) passed both ARM stack and instruction traces, all 452 keyboard comparisons per build, four RF suites and Clippy. Next reduce the turn 60 copy peak without changing save timing. Stay offline.

[Reserved journal](memory.md#reserved-journal-with-the-compact-parser) passed six ARM stack traces, 18 core and 18 USB journal tests, Clippy and earlier RF suites. Next combine the reserved slot with USB and both sockets in the guest. Stay offline.

[Later edits](focus-storage.md#pending-callbacks-during-later-edits) passed 280 schedules, 17 core and 18 USB journal tests and Clippy. Next check the resource cost of retaining settings on the application build. Stay offline.

[Complete backup replay](focus-storage.md#complete-backup-transaction-cuts) passed private restore and repeat, ten CLI tests, 657 standard and 377 tracking tests, both builds and repeated stock replay. Next test concurrent edits while waiting on either journal marker. Stay offline.

[Raw restart](focus-storage.md#raw-journal-restart) passed 17 core and 17 USB journal tests and Clippy. Selection bit corruption remains undetectable. Next add delayed marker cuts to offline backup replay. Stay offline.

[RF marker replay](focus-storage.md#rf-traffic-across-marker-changes) passed 142 cuts and four sampled stack boundaries. Earlier 68, 170 and 204 cut suites and guest Clippy passed. Next test reopening separate raw journal parts with damaged marker words. Stay offline.

[Marker callbacks](focus-storage.md#journal-marker-callbacks) passed 656 standard and 377 tracking tests, private checks, Clippy, both builds and repeated ARM traces. Next interrupt each marker and data operation with both simulated RF pipes active. Stay offline.

[Partial operations](focus-storage.md#partial-operations-with-two-sockets) passed 24 USB pressure cases, journal tests, Clippy and five repeated ARM traces. Use 64 words per batch for split replay. Next cover marker publication and retirement as separate simulated requests. Stay offline.

[Staged RAM operations](focus-storage.md#staged-ram-operations) passed 8,336 restart checks, 652 standard and 374 tracking tests, private checks, Clippy, both builds and the 412 turn trace. Next split ARM erase and program batches and test partial writes under USB pressure. Stay offline.

[Interrupted minimum hold changes](focus-storage.md#interrupted-minimum-hold-changes) passed 272 cuts and both acknowledgement order checks. USB Clippy passed. Next separate simulated journal submission from partial operation effects and callback delivery. Stay offline.

[Byte setters](focus-storage.md#byte-setters-and-coupled-overlap) passed 327,680 LED writes and 458,752 mouse and Qukey writes in QEMU, 647 standard and 372 tracking tests, 13 legacy tests, private checks, Clippy and both builds. Next exercise journal interruptions between the coupled writes. Stay offline.

[Superkey timing setters](focus-storage.md#superkey-timing-setters) matched 393,216 stock writes twice. Passed 644 standard tests, 370 tracking tests, 13 legacy client tests, private checks, Clippy and both builds. Next verify the LED scalar setters and byte conversion. Stay offline.

[ARM timing edits](focus-storage.md#interrupted-arm-timing-edits) passed all 170 cuts with 12,816 sampled bytes spare. Side defaults and macro replay passed too. Continue with Superkey configuration. Stay offline.

[Stock timing writes](focus-storage.md#stock-timing-writes-and-backup-replay) matched 786,432 QEMU calls. All nine replay tests and the private export passed. Check Superkey hold start 65535 next. Stay offline.

[Timing repairs](focus-storage.md#timing-repairs-over-successive-starts) matched 131,072 released plugin starts in QEMU. Passed 641 standard and 369 tracking tests, 136 cuts, private replays, Clippy and both device builds. Next exercise plugin defaults with ARM CDC timing writes under interrupted recovery. Stay offline.

The [compact instruction comparison](focus-timing.md#compact-focus-window) matched both worst waits and all 178 packet schedules. Always use one-insn-per-tb=on for guest instruction counts. All 204 startup repairs left at least 13,008 sampled bytes spare.

[ARM startup repairs](focus-storage.md#arm-startup-repairs) passed 204 interruptions with both RF halves and paused CDC. Both guest builds passed Clippy. Next verify stack margins and the startup timing fields that stock updates one byte at a time. Stay offline.

[Compact Focus replies](connection.md#compact-focus-replay) save 6,544 static bytes in both device builds. All 68 cuts passed with 12,120 bytes spare in the ARM guest. The wired journal replay matched all 412 turns. Next exercise side defaults during interrupted ARM recovery. Stay offline.

[Interrupted ARM RF saves](connection.md#interrupted-arm-rf-saves) recovered all 68 cuts with 3,032 bytes spare after fixing a guest stack overlap. Next compare a smaller streaming Focus reply window. Stay offline.

[Combined journal replay](connection.md#arm-rf-with-a-ram-journal) passed all eight ARM cases with 2,072 sampled bytes spare. Both guest variants passed Clippy and the previous 178 Focus cases passed. Next interrupt the combined save before completion and measure memory again. Stay offline.

[ARM RF replay](connection.md#arm-rf-and-usb-replay) left 25,864 bytes above static data. Passed 636 standard and 369 tracking tests, Clippy, private checks, both builds, QEMU and the journal trace. Next combine the guest with a RAM journal. Keep offline.

[Decoded RF queues](connection.md#decoded-rf-queue) passed 636 standard and 369 tracking tests, Clippy, private checks, both images, repeated QEMU, 412 journal polls and 178 ARM Focus cases. Next remove the duplicate lighting table from the RF model and check combined memory. Stay offline.

[Bounded telemetry](connection.md#bounded-telemetry-drain) passed 635 standard and 369 tracking tests before extracting the shared loop. All 26 RF tests, ARM Clippy and repeat measurements passed after extraction. Next compare storing decoded packets. Stay offline.

[Paired backlogs](connection.md#paired-rf-backlogs) passed 634 standard and 368 tracking tests, private checks, Clippy, both builds and QEMU twice. Next measure bounded telemetry draining before a pending release. Stay offline.

[Gateway polling](connection.md#gateway-poll-and-shutdown) passed 1,056 delayed stops and 7,168 pipe opens twice. Next exercise accumulated receive work across polling gaps. Keep everything offline.

[Nested IRQs](startup.md#repeated-interrupts-inside-a-handler) matched 7,296 pairs twice. Repeated pending bits merged in 5,728 cases. Next check how the gateway retains work across missed polls. Stay offline.

[RF vectors](startup.md#rf-vector-replay) matched 32,768 routes twice. AN511 provides all eight IRQs. Actual priority programming remains unknown. Next test nested and repeated IRQ arrivals. Stay offline.

[Resource preflight](connection.md#rf-resource-preflight) passed 633 standard and 367 tracking tests, private checks, Clippy, both unchanged builds and QEMU twice. Next trace the IRQ priority writes in the pinned RF component. Stay offline.

[Callback ABI](connection.md#gateway-callback-lifetime-and-ppi-ownership) passed two identical QEMU runs. A partial allocation can still report success. Next model three exclusive reservations and check completion separately. Keep this offline.

[Blocked RF sleep](connection.md#sleep-already-in-the-rf-queue) passed 631 standard and 365 tracking tests, private checks, Clippy, unchanged builds and QEMU twice. Next verify gateway callback lifetime offline.

[RF idle lighting](connection.md#rf-idle-lighting-and-side-sleep) passed 629 standard and 364 tracking tests, private checks, Clippy, both unchanged builds and QEMU twice. Next check sleep queued before gateway submission. Stay offline.

[RF takeover](connection.md#rf-queues-during-cable-takeover) passed 627 standard and 362 tracking tests, private checks, Clippy, both unchanged builds and QEMU twice. Next check RF wake and sleep delivery. Stay offline.

[Mixed battery samples](connection.md#mixed-battery-samples) passed 626 standard and 361 tracking tests, private checks, Clippy, unchanged builds and QEMU twice. Next exercise cable priority and RF queue cleanup during takeover. Keep everything offline.

[Mixed input](connection.md#mixed-cable-and-rf-input) fixed an unintended release. Passed 624 standard tests, 359 tracking tests, private checks, Clippy, both builds and QEMU twice. All 19 RF USB tests passed after adding outage coverage. Next share battery samples across overlapping links. Stay offline.

[Bounded RF lighting](connection.md#bounded-rf-lighting-delivery) passed 622 standard and 357 tracking tests, private checks, Clippy, unchanged builds and QEMU twice. Next merge mixed cable and RF matrix scans and telemetry in the host replay. Stay offline.

[RF brightness delivery](connection.md#rf-brightness-delivery) passed 620 standard and 355 tracking tests, private checks, Clippy, both builds and QEMU twice. Fixed the QEMU stack seeding assembly warning and repeated the guest. Next replay palette, layer and mode traffic with blocked queues. Remain offline.

[Brightness framing](lighting-stock.md#brightness-continuation-bit) matched 8,192 payloads in QEMU. Stock inherited continuation in 2,048 seeded cases. Next replay deterministic brightness traffic through both RF queues. Stay offline.

[Side defaults](focus-storage.md#side-defaults-during-journal-recovery) matched 262,144 QEMU starts twice. Passed 204 cuts, 619 standard tests, 354 tracking tests, private checks, Clippy and unchanged builds. Next check RF brightness packets on connection and edits. Stay offline.

[RF deadline ordering](connection.md#rf-deadline-ordering) matched 36,864 battery sequences twice. Passed 617 standard and 353 tracking tests, private checks, Clippy and both unchanged builds. Next compare released startup repairs for battery and scan settings. Stay offline.

[RF settings delivery](focus-storage.md#interrupted-rf-settings-delivery) passed 136 cuts, 615 standard tests, 351 tracking tests, private checks, Clippy, unchanged builds and QEMU twice. The 178 ARM Focus cases also passed. Next check timer order relative to RF callbacks. Stay offline.

[Hardware Focus replies](focus-hardware.md#released-hardware-handler) matched both version getters and all 65,536 intervals twice. Passed 614 standard and 350 tracking tests, private checks, Clippy, both builds and 412 paired journal turns with 16,176 stack bytes spare. Next interrupt saves during RF settings delivery. Stay offline.

[Battery saving mode](connection.md#battery-saving-mode) matched 65,536 writes and 3,072 connections twice. Passed 614 standard tests, 350 tracking tests, private checks, Clippy and both builds. Next check side versions and scan intervals in Focus. Stay offline.

[RF telemetry over CDC](connection.md#rf-telemetry-over-cdc) passed 612 standard tests, 349 tracking tests, private checks, Clippy, both unchanged builds and QEMU twice. Next compare the battery saving packet on connection and settings changes. Remain offline.

[Battery callbacks](connection.md#battery-callbacks-and-focus-reads) matched 18,432 QEMU sequences. Passed 610 standard tests, 347 tracking tests, private checks, Clippy and both image checks. The shared filter changed hashes with unchanged sizes. Next join RF telemetry to emulated CDC. Stay offline.

[RF broadcasts](connection.md#rf-configuration-broadcasts) matched 4,096 QEMU cases twice. Passed 607 standard tests, 347 tracking tests, private checks, trace tests, Clippy, formatting and both unchanged images. Next trace RF side identity and battery reads through Focus. Stay offline.

[RF release policies](connection.md#comparing-rf-release-policies) passed all eight cuts and 12 brief outage sequences. Passed 605 standard tests, 345 tracking tests, private checks, trace tests, Clippy, formatting, both unchanged images and QEMU twice. Next check configuration and host status broadcasts through both RF queues. Keep everything offline.

[RF keyboard replay](connection.md#rf-frames-through-emulated-usb) passed three USB tests, host Clippy and QEMU. Four of eight deliberately interrupted stock handshakes left stale keys. Next compare a targeted fallback on detach. Keep the live radio disabled.

[Matrix callbacks](connection.md#matrix-releases-across-transports) matched 32,768 scenarios twice. Passed 600 standard tests, 340 tracking tests, private checks, trace tests, Clippy, formatting and both unchanged images. Next join RF frames, handshakes and release handling to emulated USB. Leave hardware untouched.

[Side handshakes](connection.md#side-handshake-and-cable-priority) matched 131,072 turns twice. Passed 599 standard tests, 339 tracking tests, private checks, trace tests, Clippy, formatting and both unchanged images. Next check matrix releases across overlapping RF, relay and wired callbacks. Stay offline.

[Gateway rejection](connection.md#confirmed-gateway-rejections) matched 4,640 rejections and 2,320 final submissions twice. Passed 597 standard tests, 337 tracking tests, private checks, trace tests, Clippy, formatting and both unchanged images. Next compare the outer ComN2Side state machine and cable priority. No device access.

[RF transmission and routing](connection.md#rf-transmission-and-routing) matched 794 sends and 1,024 decisions in each direction twice. Passed 596 standard tests, 337 tracking tests, private checks, trace tests, Clippy, formatting and both unchanged images. Next check the gateway send contract and side reconnect ordering. Remain offline.

[RF receive](connection.md#rf-receive-turns) matched 18,676 QEMU cases twice. Passed 594 standard tests, 337 tracking tests, private checks, trace tests, Clippy, formatting and both unchanged image checks. Next compare RF transmit, drain and disconnect using a simulated gateway. Stay offline.

[Peer list edits](focus-storage.md#peer-lists-during-an-active-save) matched 3,159 QEMU passes twice, 1,053 coalesced pairs and 68 interrupted saves. Passed 591 standard tests, 337 tracking tests, private checks, trace tests, Clippy, formatting and both image checks. Next compare RF pipe parsing and backpressure with the published application. No active radio or hardware.

[Forced startup](connection.md#forced-startup-across-publication) passed all 136 interrupted flag transitions and host Clippy. Next combine changes to synthetic peer references with force clearing. Keep the real bond store untouched.

[Channel switch interruption](connection.md#channel-switch-interruption) passed 272 runs with dual socket polls and Focus readback. Passed 588 standard tests, 335 tracking tests, private checks, trace tests, Clippy, formatting, both image checks and the connection replay twice. Next check interrupted force flag saves and clears against the startup selector. Remain offline.

[BLE journal edits](focus-storage.md#ble-edits-during-focus-saves) passed all 68 delayed callback positions and full image selection checks. Fixed debounce after an unchanged flush. Passed 587 standard tests, 334 tracking tests, private checks, trace tests, Clippy, formatting, both image checks and the connection replay twice. Next connect the asynchronous switch model to the simulated journal and inject callback timeouts. Keep all work offline.

[Pairing holds](connection.md#pairing-hold-timing) matched 9,216 stock events in QEMU including early requests after clock wrap. The USB channel test passed. Next save force and channel edits alongside Focus changes through the RAM journal. No live peer operations.

[Channel switches](connection.md#ble-channel-selection) passed 1,280 stock cases twice. Both sockets and Focus ran through delayed and failed flushes. Passed 583 standard tests, 333 tracking tests, private checks, trace tests, formatting, Clippy and both image checks. Next replay row one hold timing with peer removal stubbed out. Stay offline.

[BLE startup replay](connection.md#ble-startup-and-pairing-key) passed 1,055 setups, 3,159 peer list passes and 6,144 key cases twice. Passed 582 standard tests, 332 tracking tests, private checks, trace tests, formatting, Clippy and both image checks. Next compare BLE channel selection and model the delays cooperatively. Remain offline.

[RF power and channel hopping](connection.md#rf-startup-and-focus-power) passed all 65,536 inputs per setter, 1,024 mocked gateway starts and 122,880 selector turns twice in QEMU. Passed 581 standard tests, 331 tracking tests, eight trace tests, private replays, formatting, Clippy, both [release builds](memory.md#rf-focus-setters), 178 Focus ordering cases and 412 paired journal polls with 16,176 stack bytes spare. Next compare the BLE metadata model with the released routines in QEMU. No radio or device access.

[Mode selector](connection.md) through `5801f29` matched 122,880 QEMU turns, 10,432 status packets and 448 delayed requests twice. Passed 576 standard tests, 329 tracking tests, eight trace tests, private checks, Clippy and release checks. The radio inspector verified the pinned input. Next replay stock RF power selection with mocked gateway calls.

[BLE metadata](focus-storage.md#ble-metadata-at-startup) passed 567 standard tests, 323 tracking tests, eight trace tests, private checks, formatting, Clippy and release verification. Next trace the active CommunicationsN2 mode selector. The older KeyboardManager selector call is commented out.

[Interrupted USB restores](focus-storage.md#interrupted-usb-restores) passed all 70 private cuts and ten synthetic cuts. 564 standard tests, 323 tracking tests, eight trace tests, private checks, formatting, Clippy and both release checks passed. Next trace the BLE metadata slice without exposing identities or writing storage.

[Legacy table conversion](focus-storage.md#legacy-bazecor-tables) passed 562 standard tests, 322 tracking tests, eight trace tests, private backup checks including overlay replay, formatting, Clippy and both release checks. Next test interrupted profile restores and retry. Keep the device untouched.

[Profile overlay replay](focus-storage.md#restore-over-an-existing-profile) passed 560 standard tests and 322 tracking tests, both private tests, the private two profile replay, trace tests, Clippy and release checks. Next compare legacy table conversion against pinned Bazecor.

[Offline export replay](focus-storage.md#offline-export-replay) at `ffdf73b` passed the private export and a synthetic complete export. [Simulated reboot](focus-storage.md#simulated-reboot-during-a-save) passed 558 standard tests, 322 tracking tests, eight trace tests, both private replays, formatting, Clippy and both release checks. Next test restoring over an existing profile. Remain offline.

[Journal callbacks and rollback](focus-storage.md#journal-callbacks-and-updater-overlap) through `04ff09d` passed 551 standard tests, 318 tracking tests, both private replays, eight trace tests, formatting, Clippy and both release checks. Neither model protects staging from a vendor sized erase. Next expose the offline export replay. Keep the Neuron untouched.

[ARM journal replay](focus-storage.md#arm-journal-replay) at `0277f40` repeated all 412 paired turns with identical results and 16,176 stack bytes spare. Keep the journal in RAM only.

[Cooperative journal recovery](focus-storage.md#cooperative-journal-recovery) through `4791e03` passed 545 standard tests, 316 tracking tests, both private replays, eight trace tests, formatting, Clippy and both release checks. All 132 USB recovery boundaries passed. No storage addresses are assigned.

[Reserved storage](focus-storage.md#reserved-writer-in-the-arm-replay) through `de15c3a` passed 538 standard tests, 314 tracking tests, private replays, eight trace tests, formatting, Clippy and release checks. Four ARM sizing variants, 899 standalone pairs and the stalled timing and delivery checks passed. A naive whole writer initialiser crossed static RAM. Use separate startup frames.

[Saving during blocked reads](focus-storage.md#saving-during-blocked-reads) through `821fa39` passed 536 standard tests, 314 tracking tests, eight trace tests, both private replays, formatting, Clippy and both release checks. The ARM timing and delivery audit at `bd8dd49` passed with 26,108 stack bytes spare in the timed run. Keep all operations offline.

[Dense ARM saves](focus-storage.md#dense-typing-during-arm-saves) through `2a687c5` passed 531 standard tests, 309 tracking tests, eight trace tests, private backup checks, formatting, Clippy and both release checks. All 557 turns improved on both sockets in the split replay even with a 48 poll HID stall. Macro playback slowed but all edges arrived. Keep hardware untouched.

[Combined ARM replay](focus-storage.md#arm-usb-and-settings-together) through `060dbff` passed 531 standard tests, 309 tracking tests, both private replays, formatting, Clippy, both release checks and the trace tests. All 1,671 combined and 899 standalone paired polls passed. The combined trace left 26,244 stack bytes spare. No physical writes.

[Live settings replay](focus-storage.md#live-preparation-and-blocked-replies) through `d17fc2e` passed 530 standard tests, 309 tracking tests, both private replays, formatting, Clippy and both release image checks. The standalone ARM writer passed 899 paired polls. Keep saves in disposable RAM.

[Saved Superkey overlays](lighting-hid.md#saved-superkey-overlays) at `eea0ea9` passed 526 standard tests, 305 tracking tests, formatting, Clippy and both image checks. Preserve the intentional release for delayed taps. Keep the device untouched.

[Timing setters and alias resets](focus-storage.md#split-timing-setters-and-reset-during-remapping) through `68e6901` passed 521 standard tests, 301 tracking tests, both private replays, formatting, Clippy, both [release checks](memory.md#qukey-timeout-byte-pairs) and 178 QEMU ordering cases. Remain offline.

[Stock startup repairs](focus-storage.md#stock-startup-repairs) through `0fc739a` passed 518 standard tests, 299 tracking tests, the private backup, formatting, Clippy and both image checks. Both write orders can look valid after losing macro data. The comparison never runs automatically.

[Torn headers and staged recovery](focus-storage.md#torn-headers-and-staged-recovery) through `298d213` passed 512 standard tests, 299 tracking tests, the private core backup, formatting, Clippy and both image checks. The RAM journal assumes three additional pages with no assigned addresses. Keep physical storage untouched.

[Concurrent USB and storage](focus-storage.md#concurrent-usb-and-storage) at `a67605e` passed 507 standard tests, 299 tracking tests, private replays, formatting, host and ARM Clippy and both release image checks. Hashes remain unchanged.

The [ARM settings replay](focus-storage.md#arm-settings-replay) through `f32ed99` passed twice with 899 paired status polls and 26,460 bytes spare in the replay stack trace. Early startup now restores the saved palette before USB. The [alias change](focus-timing.md#alias-rebuild-during-settings-saves) passed 1,184 matched upload turns and all 178 ordering cases. Formatting, 506 standard tests, 298 tracking tests, private core and CDC replays, Clippy and both release image checks passed. No physical writes or rollback capability.

The [cooperative writer](focus-storage.md#cooperative-settings-writer) and [USB cold starts](focus-storage.md#cold-starts-over-emulated-usb) through `617007c` passed 503 standard tests, 297 tracking tests, both private replays, formatting, host and ARM Clippy and both image checks. ARM hashes are unchanged. The writer has no rollback. Keep hardware untouched.

The [Focus commit replay](focus-storage.md#focus-commit-requests) at `1e848a3` passed 493 standard tests, 294 tracking tests, the private export, formatting, host and ARM Clippy and both image checks. ARM hashes are unchanged. A pause or planned reset can persist a partial backup. Interrupted lines reflect the Rust parser only.

The [deferred EEPROM replay](focus-storage.md#deferred-commits-and-reset) at `cb8ac47` passed 491 standard tests, 294 tracking tests, the private backup, formatting, host and ARM Clippy and both image checks. ARM hashes are unchanged. Stock can continue after a rejected erase or wait indefinitely after an error callback. Keep those outcomes confined to simulations.

The [host settings image](focus-storage.md#host-settings-images) at `3ed033f` and [interruption tests](focus-storage.md#interrupted-rewrites) at `534580d` passed 484 standard tests, 294 tracking tests, the private Bazecor replay, formatting, host and ARM Clippy and both image verifications. ARM hashes are unchanged. The stock layout CRC misses payload loss. Keep legacy import explicit. Firmware settings remain volatile. Keep work offline and leave the Neuron untouched.

The [Embassy executor replay](spis-comparison.md#embassy-executor-wake-delivery) at `8c1f713` passed all 12 wake cases twice with identical timings. Immediate SPI service delayed USB and left one redundant poll. Keep production scheduling unchanged. All 441 tracked profiles, 29 earlier detailed traces, formatting, 476 standard tests, 294 tracking tests and host and ARM tracking Clippy passed. See [replacement readiness](../PLAN.md#replacement-readiness). Stage 3 still blocks flashing.

## Earlier SPI and HID work

On 18 December 2026, formatting, 476 host tests with the flash and recovery features, host and ARM Clippy, both ARM release builds, offline image checks and four simulated uploads passed. Earlier checks covered five Focus and three Superkey analyser tests and Nix flake evaluation for all three systems. The [simulated host](../firmware/neuron-wireless/tests/usb/main.rs) exercises Embassy USB with synthetic half packets. Review the [descriptor differences and limits](defy-2.6.0.md#embassy-usb-comparison). Both SPIS peripherals are linked. No live transfers have been tested.

**[Stage 4](../PLAN.md#4-run-the-wired-path-on-the-wireless-neuron) has passed offline checks only.** The [Focus candidate](memory.md#focus-candidate) at `abc3f44` occupies 93,032 load bytes across 23 application pages in the default build. The [lifecycle tests](spis.md#wired-lifecycle-and-wake) cover each hand first, both socket assignments, hotplug, rapid typing, host resume and permitted key wake. The [released half trace](stock-half.md) confirms mode 1, a 2 MHz request and five key bytes. The [lost grant retry](stock-half.md#lost-grant-recovery) prepares one BUSY after three initial polls. That threshold and the scripted retry need stock verification.

The [HID comparison](spis-comparison.md#hid-queue-and-pending-writes) at `95456f8` executes the release FIFO routines with mock USB. Both Ctrl and P release orders passed for 242 reports. The next stock record broke alignment. Rust delivered all 482 in the longer host case. Overflow still loses taps but cancels pending writes and restores the chord before independent releases. Preserve the 16 report macro window. The 8,000 byte pipe costs 6,976 extra static RAM bytes. Run `bash tools/rearm/run.sh` offline. Two runs matched across 39 timing cases. Paired DATA reached the second release at 869 stock, 401 thread and 407 interrupt instructions. Keep the thread executor. Each direction delivered 25 lighting packets and all 91 long stall transitions. Physical timing remains unknown.

The [compact keyboard replay](spis-comparison.md#compact-keyboard-records) at `abc3f44` passed twice with `TRACE_STACK=1 bash tools/rearm/run.sh`. Thirteen profiles delivered 6,352 keyboard and 128 Lens reports and completed 125 Focus reads per run. Keep four successful ordinary writes per waiting Lens turn, the macro ordering check and scan reserve. At 248 reports and 1 ms input Lens maximum fell from 324 to 7 simulated ms. Keyboard mean rose by 2.18 ms with p95 and maximum unchanged at 256 ms. Both Ctrl and P release orders passed. The [replay stack](memory.md#focus-candidate) reached 7,208 bytes in setup and 3,832 in traffic. Both frame audits matched release bytes. Device peak remains unknown.

The [prolonged stall replay](spis-comparison.md#prolonged-hid-stalls) at `543cb0b` adds 14 cases to the 13 drain profiles. Two runs matched across all 27 profiles and 39 timing cases. Both release orders finish clear. After ten seconds, 308 blocked edges can delay fresh input by 306 simulated ms. Recovery on the second release merges the pair. Recovery on the first can reassert the remaining key. Accepting the pending write frees no pipe space. The next dequeue can prevent recovery. Production is unchanged.

The [timed recovery comparison](spis-comparison.md#timed-hid-recovery) at `c4fb4b5` passed twice with identical results across 67 QEMU profiles and 39 timing cases. Both ARM release hashes matched `abc3f44`. Keep the one second timeout in the replay only. It reduced worst fresh input delay from 306 to 5 simulated ms but repeated Backspace, merged deeper releases and cancelled unfinished macros. Accepted Lens holds released once.

The [release tracker](spis-comparison.md#tracking-accepted-key-releases) at `0f3a711` is experimental. Two runs matched across 106 QEMU profiles and 39 timing cases. The standard 476 host tests and a separate 263 tests with `hid-tracking` passed. Both release hashes remain unchanged. The tracker preserved continuous holds and both release orders with 3 to 5 simulated ms fresh input latency after ten second stalls. It costs 2,164 extra bytes in ARM Events and still cancels unfinished macros.

The [expiry benchmark](spis-comparison.md#spi-rearming-during-tracked-expiry) at `ca218aa` ran twice with matching results for 118 QEMU profiles, 39 timing cases and the 12 detailed expiry traces. Run `TRACE_EXPIRY=1 TRACE_STACK=1 bash tools/rearm/run.sh`. At 511 releases, filtering in batches of 256 and finishing on a separate poll reduced peak second socket delay from 146,482 to 14,269 instructions. A saturated log preserved all 174 snapshots and can replay stale input. The 476 standard and 265 tracking host tests passed. Both release hashes remain unchanged. Keep expiry experimental.

The [larger chord replay](spis-comparison.md#finalisation-with-larger-chords) at `54e61c5` repeated 153 QEMU profiles, 39 timing cases and 47 detailed expiry traces identically. Cases 56 to 90 stagger foreground reads in both directions with Focus active. At 32 accepted keys the peak reached 64,807 guest instructions for individual releases and 18,995 for two release groups. The 476 standard and 265 tracking tests passed and both firmware hashes stayed unchanged.

The [bounded reconstruction replay](spis-comparison.md#bounded-report-reconstruction) at `2acfcd9` repeated 188 QEMU profiles, 39 timing cases and 82 detailed expiry traces identically. At 32 individual releases, staging eight reports per poll reduced the peak from 64,858 to 13,329 guest instructions over seven polls. The 476 standard and 269 tracking tests passed and both release hashes stayed unchanged. Keep this experimental.

The [compact release replay](spis-comparison.md#compact-release-groups-and-full-width-reports) at `5ef6067` repeated 216 QEMU profiles, 39 timing cases and 110 detailed expiry traces identically. Staging needs 696 bytes. Traffic stack peaked at 5,844 bytes and Events grew by 32 bytes. With 32 individual releases the peak was 13,329 guest instructions for compact keys and 13,328 for high usages. Both release hashes stayed unchanged. The 476 standard and 272 tracking tests passed. Keep expiry experimental. Recalibrate SysTick from simultaneous cases after changing finalisation.

The [scan and retry replay](spis-comparison.md#scan-budgets-and-first-accepted-release) at `230ab19` compares 256, 192, 171, 128 and 64 entries in cases 154 to 183. At 171, worst SPI wait fell from 13,320 to 12,316 guest instructions. First chord release moved from 7 to 8 simulated ms. With USB ready at 7 ms, 128 and 64 replayed 160 stale reports first. Retrying after a new tap discarded it at every budget. All 246 QEMU profiles, 39 timing cases and 140 detailed traces repeated identically. The 476 standard and 272 tracking tests passed and both release hashes stayed unchanged. Keep production retention unchanged.

The [fresh input replay](spis-comparison.md#fresh-taps-during-expiry-retries) at `9ab2d6f` preserves up to four keyboard changes across retries in cases 184 to 195. Keep the capture guard alive across both attempts. At 171 and 256 entries a successful retry preserved the tap after all 32 chord releases. Worst SPI waits were 12,322 and 13,310 guest instructions respectively. USB progress and overflow preserved 160 stale reports as well. Keep expiry experimental. All 258 QEMU profiles, 39 timing cases and 152 detailed traces repeated identically. The 476 standard and 278 tracking tests passed and both release hashes stayed unchanged.

The [USB progress replay](spis-comparison.md#restarting-after-usb-accepts-a-pending-report) at `1487602` restarts after one or two accepted keyboard writes in cases 196 to 207. The first original release followed USB resumption by 9 to 12 simulated ms versus 160 with retention. One stale six key group remained. Keep the capture guard scoped to bounded attempts and drop it on failure to wake the HID writer. All 270 QEMU profiles, 39 timing cases and 164 detailed traces repeated identically. The 476 standard and 282 tracking tests passed. Both release hashes stayed unchanged. Keep production retention unchanged.

The [HID resume comparison](spis-comparison.md#servicing-spi-before-hid-resumes) at `3304d95` uses cases 208 to 231. Keep `HidResume::ReleaseOnly` experimental. At 171 entries the SPI peak fell from 14,402 to 12,467 guest instructions. Keep the capture guard through SPI service and drop it before the next USB poll or on failure. The second write must remove keys without adding any. All 294 QEMU profiles, 39 timing cases and 188 detailed traces repeated identically. The 476 standard and 285 tracking tests passed. Both production hashes stayed unchanged.

The [early release comparison](spis-comparison.md#early-release-of-accepted-stale-keys) at `9a88b8f` covers cases 232 to 255. With 171 entry scans, `HidResume::EarlyRelease` reduced stale holds from 12 simulated ms to 1 ms for consecutive presses and mixed reports. Peak SPI wait was 12,376 guest instructions. Look ahead at most one old keyboard snapshot and keep groups intact. All 318 QEMU profiles and 39 timing cases repeated identically. Of 212 detailed traces, only case 191 varied by one instruction with unchanged peaks. The 476 standard and 290 tracking tests passed. Both release hashes stayed unchanged. Keep this experimental.

The [cancellation replay](spis-comparison.md#cancelling-an-early-release) at `d7f374b` keeps the suppressed press hidden across a second stall. All 247 tracked QEMU profiles passed. Detailed cases 256 to 259 matched twice. Formatting, 476 standard tests, 293 tracking tests and host and ARM tracking Clippy passed. The first original chord release still took 160 or 161 simulated ms. Keep the policy experimental.

The [restart comparison](spis-comparison.md#restarting-an-interrupted-recovery-scan) at `c270b43` preserves the original capture across scan cancellation. Recapture lost a fresh tap. Servicing both sockets on commit before USB kept the peak to 11,232 guest instructions and the first chord release to 11 or 12 simulated ms. All 261 tracked QEMU profiles passed and detailed cases 256 to 273 matched twice. Formatting, 476 standard tests, 294 tracking tests and host and ARM tracking Clippy passed. Keep retention in production.

The [staggered commit traces](spis-comparison.md#staggered-arrivals-around-spi-service-on-commit) at `64a55e9` reduced the worst commit wait from 12,802 to 9,094 guest instructions with service before USB. All 281 tracked profiles and 98 recalibrated chord traces passed. The 20 new cases repeated with identical commit waits and peaks. One earlier poll in case 286 varied by one instruction. Three isolated repeats matched the first run. Formatting, 476 standard tests, 294 tracking tests and host and ARM tracking Clippy passed. Keep this experimental.

The [service window replay](spis-comparison.md#arrivals-during-spi-service) at `0b54c90` covers cases 294 to 333. A second bridge poll caught all eight missed reads but added 650 or 1,150 guest instructions before USB when both sockets were already armed. All 40 detailed traces matched twice. All 321 tracked profiles, 20 earlier staggered traces and five earlier chord traces passed. Formatting, 476 standard tests, 294 tracking tests and host and ARM tracking Clippy passed. Keep this experimental.

The [conditional poll replay](spis-comparison.md#conditional-spi-polling-on-recovery-commit) at `3d6f9e4` caught all eight delayed reads with eight second polls in 20 matched cases. The eight later arrivals woke the bridge. All 349 tracked profiles and 68 detailed traces passed their guest checks. The 28 new cases reproduced commit waits and peaks. Case 349 varied by one instruction before commit. Formatting, 476 standard tests, 294 tracking tests and host and ARM tracking Clippy passed. Keep this experimental.

The [completion scan replay](spis-comparison.md#interrupts-during-the-completion-scan) at `6918a2a` caught all 36 reads with a final wake check. Scan alone caught 12 before USB. All 429 tracked profiles passed. The 80 new traces repeated with identical commit timings. Six earlier polls varied by one instruction. Formatting, 476 standard tests, 294 tracking tests and host and ARM tracking Clippy passed. Keep the fallback experimental.

All five paired, 76 staggered and 12 configuration [ARM scenarios](spis-timing.md#focus-input-processing) passed twice with identical counts. QEMU uses IRQ 6 for the second socket. The largest staggered wait was 5,701 guest instructions while scanning at `770d7db`. These 93 scenarios exercise the standalone bridge. Treat counts as diagnostics. The traced 130.6 µs spacing is conditional. No measured hardware margin exists.

## Journal and release comparisons through de37bb6

Both ARM builds passed the [interruption suites](focus-storage.md#two-interrupted-saves-on-arm) with the redundant marker, including edits during cold repair. [Raw startup](focus-storage.md#opening-raw-buffers-on-arm) used 16,960 stack bytes. The private export passed 4,903 repeat cuts. [Released EEPROM timing](focus-storage.md#released-eeprom-timing) matched 256 schedules twice. The workspace passed 665 standard and 379 tracking tests, private checks, Clippy and both image checks. The expanded [stock yield replay](focus-storage.md#stock-yield-during-eeprom-updates) passed 2,048 schedules. [Metadata deadlines](focus-storage.md#ble-metadata-deadlines) matched 128 stock schedules, 11 deferred tests and Clippy. [Cooperative waits](focus-storage.md#cooperative-metadata-waits) passed 21 core and 20 USB tests and Clippy. [Peer saves](focus-storage.md#peer-record-saves) passed 820 stock calls, seven BLE tests, 21 core and 21 USB journal tests and Clippy. [Delayed metadata](focus-storage.md#channel-changes-before-metadata-expiry) matched 480 stock schedules. [Cached names](focus-storage.md#shorter-cached-device-names) matched 1,089 stock cases and eight BLE tests. [Interrupted metadata](focus-storage.md#interrupted-channel-and-record-saves) passed 560 restarts. Latest checks passed 672 standard and 382 tracking tests, private replays, Clippy, stock QEMU twice and both images. [Macro prefix uploads](focus-storage.md#macro-prefix-uploads) passed 2,303 stock and Rust cases and Clippy. [Custom keymaps](focus-storage.md#custom-keymap-prefix-uploads) passed 800 stock and Rust cases and Clippy. [Role conversion](focus-storage.md#keymap-role-conversion) matched 32 tables in QEMU. [Live replacements](focus-storage.md#live-role-replacements) matched 160 edits. [Cold role readback](focus-storage.md#cold-role-readback) matched 192 rebuilds. [Coupled edits](focus-storage.md#interrupted-role-publication) passed 280 cuts. Latest suite passed 675 standard and 383 tracking tests, Clippy, private checks, both images and QEMU twice. [Combo uploads](focus-storage.md#combo-uploads) matched 289 lengths and 22 timer edits. Checks passed 676 standard and 383 tracking tests, Clippy, private checks, both images and stock QEMU twice. [Combo startup](focus-storage.md#combo-startup) passed 4,096 stock cases. [Auto Shift and Caps Word](focus-storage.md#auto-shift-and-caps-word) matched 1,558 edits and 1,024 paired starts. Latest suite passed 677 standard and 383 tracking tests, both images, private checks, Clippy and QEMU twice. [Colour replay](focus-storage.md#colour-prefixes-and-half-payloads) passed 906 uploads and 35,648 captured packets. Next reduce the [combo upload delay](focus-timing.md#combo-upload-normalisation).

## Restore interruption and integrity checks

The [RAM journal](focus-storage.md#two-interrupted-saves-on-arm) passed both builds and 4,903 private repeat cuts. Keep the [writer comparison](focus-storage.md#identical-uploads-and-temporary-writes) and buffer complete lines across [stalls](focus-storage.md#cdc-packet-boundary-pauses). Use [full retries](focus-storage.md#restart-after-acknowledgement) after an interrupted restore. The [offline checker](focus-storage.md#resume-risk-in-an-export) compares suffix retries and split timings. [TEMPLATE=1](focus-storage.md#public-template-in-qemu-and-embassy) adds the pinned public fixture. The release guest covers all 43 settings plus [numeric lighting modes](lighting-stock.md#numeric-mode-narrowing). Checks passed 741 standard tests, 413 tracking tests, private checks, both release verifiers, Clippy and the offline native flake check. [Mode selection during saves](focus-storage.md#mode-changes-during-queued-saves) preserved both peak delays and all keyboard reports. [Mode recovery](focus-storage.md#volatile-modes-during-arm-repair) passed 6,060 cases per build. [Public template startup](focus-storage.md#restored-template-on-both-halves) passed lighting and thumb actions on both socket assignments. [Partial template checks](focus-storage.md#bindings-in-partial-templates) reproduced prior actions on both halves. Nested macro and Superkey checks passed. Combo checks passed with both press orders. [Shortened playback](focus-storage.md#playback-after-shortening-a-macro-table) exposed stale keys in the release. Offline export and template replay now warn on absent targets. The stock capacity and termination checks passed. [Interrupted macro replacement](focus-storage.md#macro-replacement-during-blocked-saves) passed 280 cases. [Early macro installation](focus-storage.md#macro-installation-before-acknowledgement) passed 572 cases including physical overlap. [Layer restoration](focus-storage.md#layer-restoration-while-cdc-is-stalled) passed 20 cases. [OneShot and held trigger tests](focus-storage.md#oneshots-and-held-triggers-during-replacement) passed. [Mixed HID recovery](focus-storage.md#other-hid-outputs-during-replacement) and [rearming](focus-timing.md#macro-cancellation-and-early-installation) passed. [Mixed binding checks](focus-storage.md#mixed-macro-bindings-during-restore) passed 1,400 cuts. [Suffix retry checks](focus-storage.md#completed-suffix-retries) reproduced 396 mixed results. [Superkey checks](focus-storage.md#superkey-actions-after-a-suffix-retry) reproduced stale left thumb gestures. [Full replay after failed resumes](focus-storage.md#full-replay-after-a-failed-resume) repaired all 1,496 mismatches. [Live readback](focus-storage.md#live-readback-during-a-stalled-save) matched even after timeout in 280 cases. [Payload damage](focus-storage.md#damage-after-verification) can survive repair. [Independent digest checks](focus-storage.md#independent-integrity-records) passed in RAM. [Retirement checks](focus-storage.md#retirement-with-a-missing-staged-reference) passed 255 incomplete references and all 30 replay tests. [Marker loss](focus-storage.md#losing-the-publication-marker) can still roll back. [Either word comparison](focus-storage.md#accepting-either-published-word) rejected the stale identical copy shortcut. [Cache checks](focus-storage.md#cached-restore-retries) reproduced 17 public failures. [Serial timeout tests](bazecor-focus.md#serial-callbacks-after-a-timeout) passed 86 runs. [Overlapping reads](bazecor-focus.md#overlapping-replies) can mask a changed scalar. [Export comparison](focus-storage.md#comparing-independent-exports) passed including a private self comparison. Timing encodings subsequently passed both modelled stock starts.
